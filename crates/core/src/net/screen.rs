//! Screens in the voice room. Whoever shows one compresses it for every
//! viewer on their own, and only for those who have asked.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aravan_media::screen::{self as media, Capture, Codec, Painted, Painter, Picture, Plan};
use aravan_media::screen::{ScreenError, Screens, Source};
use aravan_media::voice::{Settings, Speaker};
use aravan_protocol::{
    Ask, ChannelId, Codecs, DeviceId, MAX_SHOT_BYTES, MAX_VIEWING_BYTES, Screen, Shot, Viewing,
};
use iroh::endpoint::{RecvStream, SendStream};
use tokio::sync::{Notify, OwnedSemaphorePermit, mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use super::hub::Hub;
use super::voice::{Heard, Mouth, Voices};
use super::{blocking, frame};
use crate::CoreEvent;

/// How long a friend may be gone before we stop to wait for the picture.
const LOST: Duration = Duration::from_secs(30);

/// Shots that the network has not taken yet. The pace keeps it to a few, as
/// long as the viewer says the truth about what they have seen.
const WAITING: usize = 128;

/// Before we ask for the picture again.
const PAUSES: [Duration; 2] = [Duration::from_millis(200), Duration::from_secs(3)];

pub(crate) struct Shows {
    pub screens: Screens,
    own: Mutex<Option<Show>>,
    /// Friends whose screens we watch.
    watched: Mutex<HashMap<DeviceId, Watched>>,
    easels: Mutex<HashMap<DeviceId, Easel>>,
    next: AtomicU64,
}

/// Held while there is a painter for a friend: whoever asks again and again
/// gets one after the other. It outlives the viewer, because a painter needs a
/// while to go away.
type Easel = Arc<tokio::sync::Mutex<()>>;

/// Our own screen.
struct Show {
    screen: Screen,
    channel: ChannelId,
    plan: Plan,
    /// What is on it now.
    pictures: watch::Sender<Option<Picture>>,
    viewers: HashMap<DeviceId, Viewer>,
    capture: Capture,
    _sound: Option<Box<dyn Send + Sync>>,
}

impl Show {
    fn set_watched(&self, is_watched: bool) {
        // Nobody must see what was on the screen before they came.
        self.pictures.send_replace(None);
        self.capture.set_watched(is_watched);
    }
}

struct Viewer {
    ticket: u64,
    picture: Option<Painted>,
    /// The viewer has to go when this is dropped.
    _stay: oneshot::Sender<()>,
}

struct Watched {
    ticket: u64,
    take: u32,
    volume: f32,
}

impl Shows {
    pub fn new(screens: Screens) -> Shows {
        Shows {
            screens,
            own: Mutex::default(),
            watched: Mutex::default(),
            easels: Mutex::default(),
            next: AtomicU64::new(0),
        }
    }

    pub fn screen(&self) -> Option<Screen> {
        let own = self.own.lock().unwrap();
        own.as_ref().map(|show| show.screen)
    }

    pub fn viewers(&self) -> Vec<(DeviceId, Option<Painted>)> {
        let own = self.own.lock().unwrap();
        let viewers = own.iter().flat_map(|show| &show.viewers);
        viewers
            .map(|(device, viewer)| (*device, viewer.picture))
            .collect()
    }

    fn has_viewer(&self, device: &DeviceId) -> bool {
        let own = self.own.lock().unwrap();
        own.as_ref()
            .is_some_and(|show| show.viewers.contains_key(device))
    }

    pub fn watches(&self, device: &DeviceId, take: u32) -> bool {
        let watched = self.watched.lock().unwrap();
        watched
            .get(device)
            .is_some_and(|watched| watched.take == take)
    }

    /// How loud the friends' computers are for us.
    pub fn set_volumes(&self, voices: &Voices) {
        for (device, watched) in &*self.watched.lock().unwrap() {
            voices.set_volume(&Heard::Screen(*device), watched.volume);
        }
    }

    /// Before the hub is gone. The devices must not be closed by one of their
    /// own threads, which would wait for itself.
    pub fn close(&self) {
        let own = self.own.lock().unwrap().take();
        drop(own);
        self.watched.lock().unwrap().clear();
    }

    fn easel(&self, device: DeviceId) -> Easel {
        let mut easels = self.easels.lock().unwrap();
        easels.entry(device).or_default().clone()
    }

    /// Only if they watch with this ticket, or with any.
    fn dismiss(&self, device: &DeviceId, ticket: Option<u64>) -> bool {
        let mut own = self.own.lock().unwrap();
        let Some(show) = own.as_mut() else {
            return false;
        };
        let viewer = show.viewers.get(device);
        if viewer.is_none_or(|viewer| ticket.is_some_and(|ticket| ticket != viewer.ticket)) {
            return false;
        }
        show.viewers.remove(device);
        if show.viewers.is_empty() {
            show.set_watched(false);
        }
        true
    }

    fn note(&self, device: &DeviceId, ticket: u64, picture: Painted) {
        let mut own = self.own.lock().unwrap();
        let viewer = own.as_mut().and_then(|show| show.viewers.get_mut(device));
        if let Some(viewer) = viewer.filter(|viewer| viewer.ticket == ticket) {
            viewer.picture = Some(picture);
        }
    }
}

impl Hub {
    /// `None` if we are not in a room, otherwise whether the sound can be
    /// heard. What was shown before ends.
    pub async fn show_screen(
        self: &Arc<Hub>,
        source: Source,
        plan: Plan,
        with_sound: bool,
        take: u32,
    ) -> Result<Option<bool>, ScreenError> {
        let _door = self.voices.door.lock().await;
        let Some(channel) = self.voices.room() else {
            return Ok(None);
        };
        self.close_show().await;
        let shown = self.open_show(channel, source, plan, with_sound, take);
        let shown = shown.await;
        self.show_seat();
        shown.map(Some)
    }

    async fn open_show(
        self: &Arc<Hub>,
        channel: ChannelId,
        source: Source,
        plan: Plan,
        with_sound: bool,
        take: u32,
    ) -> Result<bool, ScreenError> {
        let pictures = watch::Sender::new(None);
        let out = pictures.clone();
        let out = move |picture| drop(out.send_replace(Some(picture)));
        let (hub, runtime) = (Arc::downgrade(self), tokio::runtime::Handle::current());
        let ended = move || {
            if let Some(hub) = hub.upgrade() {
                runtime.spawn(async move { hub.end_show(take).await });
            }
        };
        let screens = self.shows.screens.clone();
        let capture = move || Capture::start(&screens, &source, plan, out, ended);
        let capture = blocking(capture).await?;
        let sound = match with_sound {
            true => self.overhear(channel, take).await,
            false => None,
        };
        let screen = Screen {
            take,
            sound: sound.is_some(),
        };
        let has_sound = screen.sound;
        *self.shows.own.lock().unwrap() = Some(Show {
            screen,
            channel,
            plan,
            pictures,
            viewers: HashMap::new(),
            capture,
            _sound: sound,
        });
        Ok(has_sound)
    }

    /// What the computer plays goes to the viewers, like a voice.
    async fn overhear(
        self: &Arc<Hub>,
        channel: ChannelId,
        take: u32,
    ) -> Option<Box<dyn Send + Sync>> {
        let viewers = move |hub: &Hub| {
            let mut listeners = hub.listeners(channel);
            listeners.retain(|(device, _)| hub.shows.has_viewer(device));
            listeners
        };
        let mut mouth = Mouth::new(self, take, viewers);
        let mut speaker = Speaker::new(Settings::music());
        let heard = Box::new(move |tick: &_| {
            if let Some(frame) = speaker.say(tick) {
                mouth.say(frame);
            }
        });
        let sound = self.voices.sound.clone();
        blocking(move || sound.overhear(heard)).await
    }

    pub async fn stop_screen(&self) {
        let _door = self.voices.door.lock().await;
        self.close_show().await;
        self.show_seat();
    }

    /// The window has been closed.
    async fn end_show(&self, take: u32) {
        let _door = self.voices.door.lock().await;
        if self
            .shows
            .screen()
            .is_some_and(|screen| screen.take == take)
        {
            self.close_show().await;
            self.show_seat();
            self.emit(CoreEvent::ScreenEnded);
        }
    }

    /// Behind the door.
    pub(super) async fn close_show(&self) {
        let show = self.shows.own.lock().unwrap().take();
        blocking(move || drop(show)).await;
    }

    pub(super) fn dismiss_viewer(&self, device: &DeviceId) {
        if self.shows.dismiss(device, None) {
            self.emit(CoreEvent::Viewers);
        }
    }

    /// Lets a friend watch who is in the room with us. If they watch already,
    /// they begin anew.
    ///
    /// The second one resolves when they have to leave.
    fn admit(
        self: &Arc<Hub>,
        device: DeviceId,
        take: u32,
    ) -> Option<(Ticket, oneshot::Receiver<()>)> {
        let seat = self.seat(&device)?;
        let mut own = self.shows.own.lock().unwrap();
        let show = own.as_mut()?;
        if (seat.channel, take) != (show.channel, show.screen.take) {
            return None;
        }
        let (stay, leave) = oneshot::channel();
        let number = self.shows.next.fetch_add(1, Relaxed);
        if show.viewers.is_empty() {
            show.set_watched(true);
        }
        let easel = self.shows.easel(device);
        let viewer = Viewer {
            ticket: number,
            picture: None,
            _stay: stay,
        };
        show.viewers.insert(device, viewer);
        let ticket = Ticket {
            hub: self.clone(),
            device,
            number,
            easel,
            plan: show.plan,
            pictures: show.pictures.subscribe(),
        };
        drop(own);
        self.emit(CoreEvent::Viewers);
        Some((ticket, leave))
    }
}

/// The right to watch our screen, until it is dropped.
struct Ticket {
    hub: Arc<Hub>,
    device: DeviceId,
    number: u64,
    easel: Easel,
    plan: Plan,
    pictures: watch::Receiver<Option<Picture>>,
}

impl Drop for Ticket {
    fn drop(&mut self) {
        if self.hub.shows.dismiss(&self.device, Some(self.number)) {
            self.hub.emit(CoreEvent::Viewers);
        }
    }
}

/// Shows our screen to a friend who has asked for it. `turn` is given back as
/// soon as it goes on by itself.
pub(super) async fn perform(
    hub: Arc<Hub>,
    device: DeviceId,
    (mut send, mut recv): (SendStream, RecvStream),
    (take, codecs, fps): (u32, Codecs, u16),
    turn: OwnedSemaphorePermit,
) {
    let codecs = known(codecs);
    if codecs.is_empty() {
        return;
    }
    let Some((mut ticket, leave)) = hub.admit(device, take) else {
        return;
    };
    ticket.plan = no_more_than(fps, ticket.plan);
    tokio::select! {
        _ = leave => {}
        _ = play(&mut ticket, codecs, (&mut send, &mut recv), turn) => {}
    }
    // Nobody needs what is still on its way.
    let _ = send.reset(0u32.into());
}

async fn play(
    ticket: &mut Ticket,
    codecs: Vec<Codec>,
    (send, recv): (&mut SendStream, &mut RecvStream),
    turn: OwnedSemaphorePermit,
) -> Option<()> {
    let easel = ticket.easel.clone().lock_owned().await;
    let first = ticket.pictures.wait_for(Option::is_some).await;
    let first = first.ok()?.clone()?;
    let bell = Arc::new(Notify::new());
    let ring = bell.clone();
    let (screens, plan, size) = (ticket.hub.shows.screens.clone(), ticket.plan, first.clone());
    let open = move || {
        let wake = move || ring.notify_one();
        let painter = Painter::new(&screens, &codecs, plan, &size, Instant::now(), wake);
        painter.map(|painter| Aside::new((painter, easel)))
    };
    let mut painter = match blocking(open).await {
        Ok(painter) => painter,
        Err(e) => {
            tracing::warn!("the screen cannot be compressed: {e}");
            return None;
        }
    };
    drop(turn);
    let painter = &mut painter.get().0;

    let (to_viewer, mut shots) = mpsc::channel::<(Vec<u8>, Range<Instant>)>(WAITING);
    let write = async {
        while let Some((shot, time)) = shots.recv().await {
            frame::write_over(send, &shot, time).await.ok()?;
        }
        Some(())
    };
    let (tell, mut said) = mpsc::channel(16);
    let listen = async {
        while let Some(bytes) = frame::read(recv, MAX_VIEWING_BYTES).await.ok()? {
            tell.send(Viewing::decode(&bytes)?).await.ok()?;
        }
        Some(())
    };
    let paint = async {
        painter.show(first, Instant::now())?;
        loop {
            let due = painter.due(Instant::now());
            tokio::select! {
                changed = ticket.pictures.changed() => {
                    let picture = ticket.pictures.borrow_and_update().clone();
                    match (changed, picture) {
                        (Ok(()), Some(picture)) => painter.show(picture, Instant::now())?,
                        (Ok(()), None) => {}
                        (Err(_), _) => return Ok(()),
                    }
                }
                said = said.recv() => match said {
                    Some(Viewing::Seen(count)) => painter.seen(count, Instant::now())?,
                    Some(Viewing::Broken) => painter.repair(Instant::now())?,
                    None => return Ok(()),
                },
                () = bell.notified() => {}
                () = until(due) => painter.work(Instant::now())?,
            }
            while let Some(shot) = painter.next_shot(Instant::now()) {
                let (shot, time) = shot?;
                let media::Shot {
                    is_whole,
                    at,
                    video,
                } = shot;
                let state = painter.state();
                let codec = bit(state.codec);
                let shot = Shot {
                    codec,
                    is_whole,
                    at,
                    video,
                }
                .encode();
                // Its number is counted, so it cannot be left out.
                if to_viewer.try_send((shot, time)).is_err() {
                    tracing::warn!("a viewer does not take what they say they have seen");
                    return Ok(());
                }
                ticket.hub.shows.note(&ticket.device, ticket.number, state);
            }
        }
    };
    tokio::select! {
        _ = write => {}
        _ = listen => {}
        ended = paint => {
            let ended: Result<(), ScreenError> = ended;
            if let Err(e) = ended {
                tracing::warn!("the screen cannot be compressed any more: {e}");
            }
        }
    }
    Some(())
}

/// A friend's screen that we watch, until this is dropped.
pub struct Watching {
    hub: Arc<Hub>,
    device: DeviceId,
    ticket: u64,
    pictures: watch::Receiver<Option<Picture>>,
    fps: watch::Sender<Option<u32>>,
    task: JoinHandle<()>,
}

impl Watching {
    /// Waits for the next picture. Those that nobody has waited for are
    /// skipped. `None` when it is over: the friend has stopped, one of us has
    /// left the room, or the friend has been offline for too long.
    pub async fn picture(&mut self) -> Option<Picture> {
        self.pictures.changed().await.ok()?;
        self.pictures.borrow_and_update().clone()
    }

    /// How loud the friend's computer is, next to the voices. 1 is as it is.
    pub fn set_volume(&self, volume: f32) {
        let volume = crate::room::allowed_volume(volume);
        self.hub.set_screen_volume(self.device, self.ticket, volume);
    }

    /// So many pictures our monitor shows in a second now. The friend begins
    /// anew, and until then the last picture stays.
    pub fn set_fps(&self, fps: Option<u32>) {
        self.fps.send_if_modified(|known| {
            let is_changed = *known != fps;
            *known = fps;
            is_changed
        });
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Hub {
    /// Asks a friend for the picture until it is over. If we watch already,
    /// that one ends.
    pub fn watch(
        self: &Arc<Hub>,
        device: DeviceId,
        take: u32,
        codecs: Vec<Codec>,
        fps: Option<u32>,
    ) -> Watching {
        let ticket = self.shows.next.fetch_add(1, Relaxed);
        let watched = Watched {
            ticket,
            take,
            volume: 1.0,
        };
        self.shows.watched.lock().unwrap().insert(device, watched);
        self.voices.forget(&Heard::Screen(device));
        self.set_screen_volume(device, ticket, 1.0);
        self.moved();
        let (out, pictures) = watch::channel(None);
        let (fps, mut asked) = watch::channel(fps);
        let seat = Seat {
            hub: self.clone(),
            device,
            take,
            ticket,
        };
        let task = tokio::spawn(async move {
            tokio::select! {
                () = seat.until_over() => {}
                () = seat.look_again_and_again(&codecs, &mut asked, &out) => {}
            }
        });
        Watching {
            hub: self.clone(),
            device,
            ticket,
            pictures,
            fps,
            task,
        }
    }

    fn set_screen_volume(&self, device: DeviceId, ticket: u64, volume: f32) {
        let mut watched = self.shows.watched.lock().unwrap();
        let watched = watched.get_mut(&device);
        let Some(watched) = watched.filter(|watched| watched.ticket == ticket) else {
            return;
        };
        watched.volume = volume;
        self.voices.set_volume(&Heard::Screen(device), volume);
    }
}

/// Our seat in front of a friend's screen.
struct Seat {
    hub: Arc<Hub>,
    device: DeviceId,
    take: u32,
    ticket: u64,
}

impl Drop for Seat {
    fn drop(&mut self) {
        let mut watched = self.hub.shows.watched.lock().unwrap();
        // Someone else may sit here now.
        if watched
            .get(&self.device)
            .is_some_and(|watched| watched.ticket == self.ticket)
        {
            watched.remove(&self.device);
            drop(watched);
            self.hub.voices.forget(&Heard::Screen(self.device));
        }
    }
}

impl Seat {
    fn is_ours(&self) -> bool {
        let watched = self.hub.shows.watched.lock().unwrap();
        watched
            .get(&self.device)
            .is_some_and(|watched| watched.ticket == self.ticket)
    }

    async fn until_over(&self) {
        let mut moves = self.hub.moves.subscribe();
        let mut lost_at = None;
        while self.is_ours() {
            let give_up = match self.hub.shows_us(&self.device, self.take) {
                Some(true) => {
                    lost_at = None;
                    None
                }
                Some(false) => return,
                None => Some(*lost_at.get_or_insert_with(Instant::now) + LOST),
            };
            tokio::select! {
                _ = moves.changed() => {}
                () = until(give_up) => return,
            }
        }
    }

    async fn look_again_and_again(
        &self,
        codecs: &[Codec],
        fps: &mut watch::Receiver<Option<u32>>,
        out: &watch::Sender<Option<Picture>>,
    ) {
        let mut moves = self.hub.moves.subscribe();
        let mut pause = PAUSES[0];
        loop {
            moves.borrow_and_update();
            let mut has_seen = false;
            let show = |picture| {
                has_seen = true;
                out.send_replace(Some(picture));
            };
            let asked = *fps.borrow_and_update();
            tokio::select! {
                _ = self.look(codecs, asked, show) => {}
                Ok(()) = fps.changed() => continue,
            }
            pause = match has_seen {
                true => PAUSES[0],
                false => (pause * 2).min(PAUSES[1]),
            };
            // The friend may have come back, or knows only now that we are
            // in the room.
            let sooner = async {
                tokio::time::sleep(PAUSES[0]).await;
                let _ = moves.changed().await;
            };
            let _ = timeout(pause, sooner).await;
        }
    }

    /// Until something goes wrong.
    async fn look(
        &self,
        codecs: &[Codec],
        fps: Option<u32>,
        mut show: impl FnMut(Picture),
    ) -> Option<()> {
        let connection = self.hub.connection(&self.device)?;
        let question = Ask::Screen {
            take: self.take,
            codecs: codecs
                .iter()
                .fold(Codecs::default(), |all, c| all | bit(*c)),
            fps: fps.map_or(0, |fps| fps.min(u16::MAX.into()) as u16),
        };
        let begin = async {
            let (mut send, recv) = connection.open_bi().await.ok()?;
            frame::write(&mut send, &question.encode()).await.ok()?;
            Some((send, recv))
        };
        let patience = self.hub.config.patience;
        let (mut send, mut recv) = timeout(patience, begin).await.ok()??;

        let (tell, mut shots) = mpsc::channel(4);
        let read = async {
            while let Some(bytes) = frame::read(&mut recv, MAX_SHOT_BYTES).await.ok()? {
                tell.send(Shot::decode(&bytes)?).await.ok()?;
            }
            Some(())
        };
        let view = async {
            let first: Shot = shots.recv().await?;
            let codec = *codecs.iter().find(|codec| bit(**codec) == first.codec)?;
            let unpack = |shot: Shot| {
                let is_same = shot.codec == first.codec;
                is_same.then_some(media::Shot {
                    is_whole: shot.is_whole,
                    at: shot.at,
                    video: shot.video,
                })
            };
            let bell = Arc::new(Notify::new());
            let ring = bell.clone();
            let screens = self.hub.shows.screens.clone();
            let open = move || {
                let wake = move || ring.notify_one();
                media::Viewer::new(&screens, codec, wake).map(Aside::new)
            };
            let mut viewer = blocking(open).await.ok()?;
            let viewer = viewer.get();
            let mut waiting = unpack(first.clone());
            loop {
                if let Some(shot) = waiting.take() {
                    // There may be no room for it yet.
                    waiting = viewer.take(shot).err();
                }
                while let Some(seen) = viewer.next_picture() {
                    let say = match seen {
                        Ok(seen) => {
                            show(seen.picture);
                            Viewing::Seen(seen.count)
                        }
                        Err(media::Broken) => Viewing::Broken,
                    };
                    frame::write(&mut send, &say.encode()).await.ok()?;
                }
                tokio::select! {
                    shot = shots.recv(), if waiting.is_none() => waiting = Some(unpack(shot?)?),
                    () = bell.notified() => {}
                }
            }
        };
        tokio::select! {
            ended = read => ended,
            ended = view => ended,
        }
    }
}

/// A monitor with 59.94 pictures in a second calls itself one with 59, and
/// must not miss one of them every second.
fn no_more_than(fps: u16, plan: Plan) -> Plan {
    let fps = u32::from(fps);
    match fps == 0 || plan.fps <= fps + 1 {
        true => plan,
        false => Plan { fps, ..plan },
    }
}

fn bit(codec: Codec) -> Codecs {
    match codec {
        Codec::H264 => Codecs::H264,
        Codec::Vp8 => Codecs::VP8,
    }
}

/// Those that we know too.
fn known(codecs: Codecs) -> Vec<Codec> {
    let all = [Codec::H264, Codec::Vp8].into_iter();
    all.filter(|codec| codecs.has(bit(*codec))).collect()
}

async fn until(time: Option<Instant>) {
    match time {
        Some(time) => tokio::time::sleep_until(time.into()).await,
        None => std::future::pending().await,
    }
}

/// A codec waits for its thread when it is dropped. Nobody else has to.
struct Aside<T: Send + 'static>(Option<T>);

impl<T: Send + 'static> Aside<T> {
    fn new(inner: T) -> Aside<T> {
        Aside(Some(inner))
    }

    fn get(&mut self) -> &mut T {
        self.0.as_mut().expect("it is there until the drop")
    }
}

impl<T: Send + 'static> Drop for Aside<T> {
    fn drop(&mut self) {
        let inner = self.0.take();
        std::thread::spawn(move || drop(inner));
    }
}
