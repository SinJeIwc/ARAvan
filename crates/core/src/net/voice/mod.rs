//! The voice room that we are in. Everyone in it sends their voice to
//! everyone else, over the connections that are there for the history.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use aravan_media::call::Call;
use aravan_media::note::Recorder;
use aravan_media::sound::{Choice, Sound};
use aravan_media::trial::Trial;
use aravan_media::voice::Frame;
use aravan_protocol::{ChannelId, DeviceId, Presence, Seat, UserId, Voice, VoiceFrame};
use iroh::endpoint::Connection;

use crate::CoreEvent;
use crate::identity::{IdentityError, random};
use crate::journal::Journal;
use crate::net::blocking;
use crate::net::hub::Hub;
use crate::room::VoiceSettings;

mod trial;

/// Whoever stops in the middle of a word goes on soon.
const STILL_TYPING: Duration = Duration::from_secs(5);

pub(crate) struct Voices {
    pub sound: Arc<dyn Sound>,
    state: Mutex<State>,
    /// Held while going in or out, and while a screen is being shown or
    /// hidden: it takes the devices some time.
    pub(super) door: tokio::sync::Mutex<()>,
    /// Until when we are writing a message.
    typing: Mutex<Option<Instant>>,
}

#[derive(Default)]
struct State {
    room: Option<Room>,
    /// Never together with a room.
    trial: Option<Trial>,
    /// The devices of the trial.
    tried: Choice,
    /// A note that is already said and waits to be sent or thrown away. The
    /// microphone is closed by then: the person only has to decide.
    said: Option<(Vec<u8>, Duration)>,
    /// A voice note being spoken right now. There is at most one, and never
    /// one while we sit in a room: the microphone is already taken there.
    note: Option<Recorder>,
    /// These two stay when the person goes to another room.
    muted: bool,
    deaf: bool,
    volumes: HashMap<UserId, f32>,
}

struct Room {
    channel: ChannelId,
    take: u32,
    call: Call<Heard>,
    settings: VoiceSettings,
    /// The key to talk is held down.
    held: bool,
    /// See [`Seat::since_ms`].
    since_ms: u64,
}

/// Why we cannot stay in the room.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Loss {
    /// It is deleted, or we are suspended.
    Closed,
    /// Our person has sat down at another computer.
    TakenOver,
}

/// Whom we hear.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Heard {
    Voice(DeviceId),
    /// What the computer plays whose screen we watch.
    Screen(DeviceId),
}

impl Voices {
    pub fn new(sound: Arc<dyn Sound>) -> Voices {
        Voices {
            sound,
            state: Mutex::default(),
            door: tokio::sync::Mutex::default(),
            typing: Mutex::default(),
        }
    }

    pub fn room(&self) -> Option<ChannelId> {
        let state = self.state.lock().unwrap();
        state.room.as_ref().map(|room| room.channel)
    }

    /// Nothing more comes from there.
    pub fn forget(&self, whom: &Heard) {
        if let Some(room) = &self.state.lock().unwrap().room {
            room.call.forget(whom);
        }
    }

    pub fn set_volume(&self, whom: &Heard, volume: f32) {
        if let Some(room) = &self.state.lock().unwrap().room {
            room.call.set_volume(whom, volume);
        }
    }

    pub fn hold_to_talk(&self, held: bool) {
        let mut state = self.state.lock().unwrap();
        if let Some(room) = &mut state.room {
            room.held = held;
        }
        state.set_microphone();
    }

    /// Ourselves, then everyone we have heard.
    pub fn loudness(&self, own: DeviceId) -> Vec<(DeviceId, f32)> {
        let state = self.state.lock().unwrap();
        let Some(room) = &state.room else {
            return vec![];
        };
        let mut loudness = vec![(own, room.call.loudness())];
        let voices = room.call.loudness_of().into_iter();
        loudness.extend(voices.filter_map(|(whom, loud)| match whom {
            Heard::Voice(device) => Some((device, loud)),
            Heard::Screen(_) => None,
        }));
        loudness
    }
}

impl State {
    fn set_microphone(&self) {
        let Some(room) = &self.room else { return };
        if self.muted || self.deaf {
            room.call.close_microphone();
        } else if room.settings.hold_to_talk && !room.held {
            room.call.release_microphone();
        } else {
            room.call.open_microphone();
        }
    }
}

impl Hub {
    /// Opens the microphone for a voice note and starts taking sound at once.
    /// Says whether it began: it does not while we are in a room, because the
    /// call holds the microphone there and some computers refuse to open one
    /// device twice. Somebody sitting in a room can simply speak.
    pub async fn start_a_note(&self, settings: VoiceSettings) -> bool {
        let _door = self.voices.door.lock().await;
        let sound = self.voices.sound.clone();
        let choice = settings.choice();
        {
            let state = self.voices.state.lock().unwrap();
            // A note that is already said is still a note: a new one must
            // not quietly take its place.
            if state.room.is_some() || state.note.is_some() || state.said.is_some() {
                return false;
            }
        }
        // Listening to oneself holds the same microphone, and it is only a
        // probe: a note the person means to send comes first.
        self.close_trial().await;
        let events = self.events.clone();
        let trouble = move |trouble| {
            let _ = events.send(CoreEvent::SoundTrouble(trouble));
        };
        let recorder = blocking(move || Recorder::start(&*sound, choice, trouble)).await;
        let mut state = self.voices.state.lock().unwrap();
        // Going into a room while the microphone was opening wins: that is
        // what the person did last.
        if state.room.is_some() {
            return false;
        }
        state.note = Some(recorder);
        true
    }

    /// How long the note has been going, or `None` if none is.
    pub fn note_so_far(&self) -> Option<Duration> {
        let state = self.voices.state.lock().unwrap();
        state.note.as_ref().map(Recorder::how_long)
    }

    /// Closes the microphone but keeps what was said, and says how long it
    /// is. Sending stays the person's own act, so nothing leaves here.
    ///
    /// `None` when there was no note, or when nothing was said into it; the
    /// note is gone either way.
    pub async fn hold_a_note(&self) -> Option<Duration> {
        let note = self.voices.state.lock().unwrap().note.take()?;
        let long = note.how_long();
        // Closing a device takes its time, and so does the last frame.
        let said = blocking(move || note.finish()).await?;
        self.voices.state.lock().unwrap().said = Some((said, long));
        Some(long)
    }

    /// Closes the microphone and hands back the file. `None` when there was
    /// no note, or when nothing was said into it.
    pub async fn finish_a_note(&self) -> Option<Vec<u8>> {
        if let Some((said, _)) = self.voices.state.lock().unwrap().said.take() {
            return Some(said);
        }
        let note = self.voices.state.lock().unwrap().note.take()?;
        // Closing a device takes its time, and so does the last frame.
        blocking(move || note.finish()).await
    }

    /// How long a note that is already said is, for the name of the file.
    pub fn note_said(&self) -> Option<Duration> {
        let state = self.voices.state.lock().unwrap();
        state.said.as_ref().map(|(_, long)| *long)
    }

    /// Throws away a note without sending it, whether it is still being
    /// spoken or already said.
    pub fn drop_a_note(&self) {
        let mut state = self.voices.state.lock().unwrap();
        state.note = None;
        state.said = None;
    }

    pub async fn enter_room(
        self: &Arc<Hub>,
        channel: ChannelId,
        settings: VoiceSettings,
        volumes: HashMap<UserId, f32>,
    ) -> Result<(), IdentityError> {
        let _door = self.voices.door.lock().await;
        let mut since_ms = self.now_ms();
        for (_, theirs) in self.own_seats().await {
            // Their clock may be ahead of ours.
            since_ms = since_ms.max(theirs.saturating_add(1));
        }
        self.enter(channel, settings, volumes, since_ms).await
    }

    /// Behind the door.
    async fn enter(
        self: &Arc<Hub>,
        channel: ChannelId,
        settings: VoiceSettings,
        volumes: HashMap<UserId, f32>,
        since_ms: u64,
    ) -> Result<(), IdentityError> {
        let take = random_take()?;
        // Another microphone is no reason to stop.
        if self.voices.room() != Some(channel) {
            self.close_show().await;
        }
        // The call is about to take the microphone, and some computers refuse
        // to open one device twice. What was said is kept, not thrown away:
        // the person spoke it, and going into a room is not a way of saying
        // they did not mean it.
        self.hold_a_note().await;
        self.close_room().await;
        let mut mouth = Mouth::new(self, take, move |hub| hub.listeners(channel));
        let (sound, events) = (self.voices.sound.clone(), self.events.clone());
        let (choice, how) = (settings.choice(), settings.sound());
        let out = move |frame| mouth.say(frame);
        let trouble = move |trouble| {
            let _ = events.send(CoreEvent::SoundTrouble(trouble));
        };
        let call = blocking(move || Call::start(&*sound, choice, how, out, trouble)).await;
        {
            let mut state = self.voices.state.lock().unwrap();
            call.set_deaf(state.deaf);
            state.volumes = volumes;
            state.room = Some(Room {
                channel,
                take,
                call,
                settings,
                held: false,
                since_ms,
            });
            state.set_microphone();
        }
        self.shows.set_volumes(&self.voices);
        self.set_volumes().await;
        // The devices take their time, and a lot may have happened.
        if !self.stand_up_if_lost().await {
            self.show_seat();
        }
        Ok(())
    }

    pub async fn leave_room(&self) {
        let _door = self.voices.door.lock().await;
        self.stand_up().await;
    }

    /// Behind the door.
    async fn stand_up(&self) {
        self.close_show().await;
        self.close_room().await;
        self.show_seat();
    }

    async fn close_room(&self) {
        self.close_trial().await;
        let room = self.voices.state.lock().unwrap().room.take();
        // Waits for the devices.
        blocking(move || drop(room)).await;
    }

    /// Called whenever there may be a reason to go.
    pub async fn leave_lost_room(&self) {
        if self.loss().await.is_none() {
            return;
        }
        let _door = self.voices.door.lock().await;
        // By now we may be in another one.
        self.stand_up_if_lost().await;
    }

    /// Behind the door.
    async fn stand_up_if_lost(&self) -> bool {
        let loss = self.loss().await;
        if loss.is_some() {
            self.stand_up().await;
        }
        if loss == Some(Loss::TakenOver) {
            self.emit(CoreEvent::RoomTakenOver);
        }
        loss.is_some()
    }

    async fn loss(&self) -> Option<Loss> {
        let (channel, since_ms) = {
            let state = self.voices.state.lock().unwrap();
            let room = state.room.as_ref()?;
            (room.channel, room.since_ms)
        };
        let me = self.identity.device.id();
        let may_stay = move |journal: &mut Journal| {
            Ok(!journal.suspended_devices().contains(&me) && journal.has_room(&channel)?)
        };
        if let Ok(false) = self.try_journal(may_stay).await {
            return Some(Loss::Closed);
        }
        let mut others = self.own_seats().await.into_iter();
        let is_later = |(device, theirs)| (theirs, device) > (since_ms, me);
        others.any(is_later).then_some(Loss::TakenOver)
    }

    /// Where else our person sits, and since when.
    async fn own_seats(&self) -> Vec<(DeviceId, u64)> {
        let (own, me) = (self.identity.device.id(), self.identity.user());
        let mut seats = self.seats();
        seats.retain(|(device, _)| *device != own);
        if seats.is_empty() {
            return vec![];
        }
        let ours = move |journal: &mut Journal| -> Vec<_> {
            let seats = seats.into_iter();
            let ours = seats.filter(|(device, _)| journal.owner(device) == Some(me));
            ours.map(|(device, seat)| (device, seat.since_ms)).collect()
        };
        self.desk.run(ours).await.unwrap_or_default()
    }

    pub fn set_muted(&self, muted: bool) {
        let mut state = self.voices.state.lock().unwrap();
        state.muted = muted;
        state.set_microphone();
        drop(state);
        self.show_seat();
    }

    pub fn set_deaf(&self, deaf: bool) {
        let mut state = self.voices.state.lock().unwrap();
        state.deaf = deaf;
        state.set_microphone();
        if let Some(room) = &state.room {
            room.call.set_deaf(deaf);
        }
        drop(state);
        self.show_seat();
    }

    pub async fn change_voice(
        self: &Arc<Hub>,
        settings: VoiceSettings,
    ) -> Result<(), IdentityError> {
        // Whoever is just leaving must not come back with another microphone.
        let _door = self.voices.door.lock().await;
        self.change_trial(&settings).await;
        let again = {
            let mut state = self.voices.state.lock().unwrap();
            let volumes = state.volumes.clone();
            let Some(room) = &mut state.room else {
                return Ok(());
            };
            let is_same = room.settings.choice() == settings.choice();
            room.call.change(settings.sound());
            room.settings = settings.clone();
            let again = (!is_same).then_some((room.channel, volumes, room.since_ms));
            state.set_microphone();
            again
        };
        if let Some((channel, volumes, since_ms)) = again {
            self.enter(channel, settings, volumes, since_ms).await?;
        }
        Ok(())
    }

    pub async fn change_volume(&self, user: UserId, volume: f32) {
        self.voices
            .state
            .lock()
            .unwrap()
            .volumes
            .insert(user, volume);
        self.set_volumes().await;
    }

    /// Volumes belong to people, and we hear their devices. Those who are deaf
    /// now will talk later.
    pub async fn set_volumes(&self) {
        let Some(channel) = self.voices.room() else {
            return;
        };
        let mut seats = self.seats();
        seats.retain(|(_, seat)| seat.channel == channel);
        let owners = move |journal: &mut Journal| -> Vec<_> {
            let owned = |device: DeviceId| Some((device, journal.owner(&device)?));
            let devices = seats.into_iter().map(|(device, _)| device);
            devices.filter_map(owned).collect()
        };
        let owners = self.desk.run(owners).await.unwrap_or_default();
        let state = self.voices.state.lock().unwrap();
        for (device, user) in owners {
            if let (Some(room), Some(volume)) = (&state.room, state.volumes.get(&user)) {
                room.call.set_volume(&Heard::Voice(device), *volume);
            }
        }
    }

    /// Tells everyone where we are.
    pub(super) fn show_seat(&self) {
        // Looks at it inside, or two at the same time could end with the
        // older one.
        self.show(|presence| {
            let state = self.voices.state.lock().unwrap();
            presence.room = state.room.as_ref().map(|room| Seat {
                channel: room.channel,
                take: room.take,
                muted: state.muted || state.deaf,
                deaf: state.deaf,
                screen: self.shows.screen(),
                since_ms: room.since_ms,
            });
        });
        self.moved();
    }

    fn show(&self, change: impl FnOnce(&mut Presence)) {
        let is_changed = self.presence.send_if_modified(|presence| {
            let before = presence.clone();
            change(presence);
            *presence != before
        });
        if is_changed {
            self.emit(CoreEvent::Presence);
        }
    }

    pub fn typing(self: &Arc<Hub>, channel: ChannelId) {
        let until = Instant::now() + STILL_TYPING;
        let is_watched = self.voices.typing.lock().unwrap().replace(until).is_some();
        self.show(|presence| presence.typing = Some(channel));
        if is_watched {
            return;
        }
        let hub = Arc::downgrade(self);
        tokio::spawn(async move {
            loop {
                let Some(hub) = hub.upgrade() else { return };
                let until = *hub.voices.typing.lock().unwrap();
                match until {
                    Some(until) if until > Instant::now() => {
                        drop(hub);
                        tokio::time::sleep_until(until.into()).await;
                    }
                    _ => return hub.stop_typing(),
                }
            }
        });
    }

    pub fn stop_typing(&self) {
        *self.voices.typing.lock().unwrap() = None;
        self.show(|presence| presence.typing = None);
    }

    /// Someone has said something. Only those are heard who are in the same
    /// room by their own words, and only since they have come in.
    fn hear(&self, device: DeviceId, voice: Voice) {
        let Some(seat) = self.seat(&device) else {
            return;
        };
        let whom = match voice.take {
            take if take == seat.take => Heard::Voice(device),
            take if self.shows.watches(&device, take) => Heard::Screen(device),
            _ => return,
        };
        let state = self.voices.state.lock().unwrap();
        let Some(room) = &state.room else { return };
        if seat.channel != room.channel {
            return;
        }
        // From the oldest to the newest.
        for VoiceFrame { number, at, sound } in voice.frames.into_iter().rev() {
            let frame = Frame { number, at, sound };
            room.call.take(&whom, voice.take, &frame);
        }
    }
}

/// Runs beside every conversation.
pub(super) async fn listen(hub: Arc<Hub>, device: DeviceId, connection: Connection) {
    while let Ok(bytes) = connection.read_datagram().await {
        // The network could have lost it as well.
        if let Some(voice) = Voice::decode(&bytes) {
            hub.hear(device, voice);
        }
    }
}

/// Tells the frames of one microphone from those of another.
pub(crate) fn random_take() -> Result<u32, IdentityError> {
    let [a, b, c, d, ..] = random()?;
    Ok(u32::from_le_bytes([a, b, c, d]))
}

/// Sends what we say, or what our computer plays.
pub(super) struct Mouth {
    hub: Weak<Hub>,
    listeners: Listeners,
    take: u32,
    /// The newest one is the first.
    recent: VecDeque<VoiceFrame>,
    losses: HashMap<DeviceId, Losses>,
}

type Listeners = Box<dyn Fn(&Hub) -> Vec<(DeviceId, Connection)> + Send>;

/// Each of them makes the voice larger by its whole size.
const MAX_REPEATS: usize = 2;

impl Mouth {
    pub fn new(
        hub: &Arc<Hub>,
        take: u32,
        listeners: impl Fn(&Hub) -> Vec<(DeviceId, Connection)> + Send + 'static,
    ) -> Mouth {
        Mouth {
            hub: Arc::downgrade(hub),
            listeners: Box::new(listeners),
            take,
            recent: VecDeque::new(),
            losses: HashMap::new(),
        }
    }

    pub fn say(&mut self, frame: Frame) {
        let Some(hub) = self.hub.upgrade() else {
            return;
        };
        let Frame { number, at, sound } = frame;
        self.recent.truncate(MAX_REPEATS);
        self.recent.push_front(VoiceFrame { number, at, sound });
        for (device, connection) in (self.listeners)(&hub) {
            let losses = self.losses.entry(device).or_default();
            losses.look_at(&connection);
            let Some(limit) = connection.max_datagram_size() else {
                continue;
            };
            let frames = 1 + losses.repeats();
            if let Some(packet) = pack(self.take, &self.recent, frames, limit) {
                let _ = connection.send_datagram(packet.into());
            }
        }
    }
}

/// So many of the newest frames as fit. `None` if not even one does.
fn pack(take: u32, recent: &VecDeque<VoiceFrame>, frames: usize, limit: usize) -> Option<Vec<u8>> {
    let frames = (1..=frames.min(recent.len())).rev();
    let packets = frames.map(|count| {
        let frames = recent.iter().take(count).cloned().collect();
        Voice { take, frames }.encode()
    });
    packets.into_iter().find(|packet| packet.len() <= limit)
}

/// How much of what we send to a friend gets lost.
#[derive(Default)]
struct Losses {
    looked: Option<Instant>,
    sent: u64,
    lost: u64,
    share: f32,
}

impl Losses {
    fn look_at(&mut self, connection: &Connection) {
        const PAUSE: Duration = Duration::from_secs(1);
        if self.looked.is_some_and(|looked| looked.elapsed() < PAUSE) {
            return;
        }
        self.looked = Some(Instant::now());
        let paths = connection.paths();
        if let Some(path) = paths.iter().find(|path| path.is_selected()) {
            let stats = path.stats();
            self.count(stats.sent_packets, stats.lost_packets);
        }
    }

    /// Both are since the beginning.
    fn count(&mut self, sent: u64, lost: u64) {
        let now_sent = sent.saturating_sub(self.sent);
        let now_lost = lost.saturating_sub(self.lost);
        (self.sent, self.lost) = (sent, lost);
        if now_sent == 0 {
            return;
        }
        let share = now_lost as f32 / now_sent as f32;
        // A bad network is believed at once, a good one after a while.
        self.share = share.max(self.share * 0.8 + share * 0.2);
    }

    fn repeats(&self) -> usize {
        match self.share {
            share if share > 0.1 => MAX_REPEATS,
            share if share > 0.01 => 1,
            _ => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(number: u32, len: usize) -> VoiceFrame {
        VoiceFrame {
            number,
            at: number * 960,
            sound: vec![1; len],
        }
    }

    fn numbers(packet: Option<Vec<u8>>) -> Option<Vec<u32>> {
        let voice = Voice::decode(&packet?).unwrap();
        Some(voice.frames.iter().map(|frame| frame.number).collect())
    }

    #[test]
    fn frames_are_repeated_while_they_fit() {
        let recent = VecDeque::from([frame(9, 300), frame(8, 300), frame(7, 300)]);
        for (frames, limit, expected) in [
            (1, 1_200, Some(vec![9])),
            (2, 1_200, Some(vec![9, 8])),
            (3, 1_200, Some(vec![9, 8, 7])),
            (3, 900, Some(vec![9, 8])),
            (3, 400, Some(vec![9])),
            (3, 200, None),
        ] {
            assert_eq!(numbers(pack(1, &recent, frames, limit)), expected);
        }
        let first = VecDeque::from([frame(1, 300)]);
        assert_eq!(numbers(pack(1, &first, 3, 1_200)), Some(vec![1]));
    }

    #[test]
    fn frames_are_repeated_only_when_many_are_lost() {
        let mut losses = Losses::default();
        losses.count(1_000, 5);
        assert_eq!(losses.repeats(), 0);
        losses.count(1_100, 10);
        assert_eq!(losses.repeats(), 1);
        losses.count(1_200, 40);
        assert_eq!(losses.repeats(), 2);
        // Nothing was sent.
        losses.count(1_200, 40);
        assert_eq!(losses.repeats(), 2);
        // The connection went another way, where the counting begins anew.
        losses.count(100, 0);
        assert_eq!(losses.repeats(), 2);
        let calm = (2..40).find(|n| {
            losses.count(100 * n, 0);
            losses.repeats() == 0
        });
        assert!((10..25).contains(&calm.unwrap()), "{calm:?}");
    }
}
