//! Voice rooms: what the window has to know about them, and what opens the
//! microphone.

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aravan_core::room::VoiceSettings;
use aravan_core::sound::{Stage, strength};
use aravan_core::{Core, CoreError};
use aravan_protocol::{ChannelId, DeviceId};
use aravan_ui::link::{Devices, Seat, Shows, Sound, SoundChange, TalkKey, Trial, Update, Voice};
use aravan_ui::words;
use aravan_words::explain;
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep, sleep_until, timeout};

use super::{Air, Worker, next, sounds};
use crate::fingers::{self, ESCAPE, Fingers};
use crate::taste::replace;

/// The rings around the faces need no more.
const LOOK_AT_LOUDNESS: Duration = Duration::from_millis(50);
/// Nobody notices that the microphone has opened so much later.
const LOOK_AT_KEYS: Duration = Duration::from_millis(15);
/// Whoever has not answered by now has forgotten about the question.
const WAIT_FOR_A_KEY: Duration = Duration::from_secs(10);
const KEY_FILE: &str = "talk-key";
/// So many steps between silence and a scream are told apart.
const STEPS: f32 = 50.0;

pub struct Booth {
    muted: bool,
    deaf: bool,
    /// What the window knows already.
    told: Option<Voice>,
    loud: Vec<(DeviceId, u8)>,
    level: Option<u8>,
    trial: Trial,
    looked: Instant,
    /// Going in and out and the like, one after another.
    works: VecDeque<Work>,
    /// The first of them. It must not wait for us: it may hold a door that we
    /// want to go through.
    at_work: JoinSet<Result<(), CoreError>>,
    fingers: Arc<dyn Fingers>,
    key: Option<u8>,
    folder: PathBuf,
    grip: Arc<Grip>,
    /// Looks at the key to talk.
    watch: JoinSet<()>,
    /// Waits for the person to press the key they want.
    choice: JoinSet<Option<u8>>,
    /// Looks for microphones and speakers.
    search: JoinSet<()>,
}

/// Opening a device may take a second, and the messages must not wait for it.
type Work = Pin<Box<dyn Future<Output = Result<(), CoreError>> + Send>>;

pub enum Rumour {
    Loudness,
    /// Or why it did not.
    Worked(Result<(), String>),
    /// `None` if the person has changed their mind.
    Key(Option<u8>),
}

/// What holds the microphone open.
#[derive(Default)]
struct Grip(Mutex<Held>);

#[derive(Default)]
struct Held {
    key: bool,
    button: bool,
}

impl Grip {
    fn change(&self, core: &Core, change: impl FnOnce(&mut Held)) {
        let mut held = self.0.lock().unwrap();
        change(&mut held);
        // Under the lock, or the last word could belong to the wrong one.
        core.hold_to_talk(held.key || held.button);
    }
}

impl Booth {
    pub fn new(folder: &Path, fingers: Arc<dyn Fingers>) -> Booth {
        Booth {
            muted: false,
            deaf: false,
            told: None,
            loud: vec![],
            level: None,
            trial: Trial::Off,
            looked: Instant::now(),
            works: VecDeque::new(),
            at_work: JoinSet::new(),
            fingers,
            key: read_key(folder),
            folder: folder.into(),
            grip: Arc::default(),
            watch: JoinSet::new(),
            choice: JoinSet::new(),
            search: JoinSet::new(),
        }
    }

    /// A new window knows nothing, and nobody holds its button. Whoever does not
    /// see the trial must not have the microphone open.
    pub fn change_window(&mut self, core: Option<Arc<Core>>) {
        if let Some(core) = core {
            self.grip.change(&core, |held| held.button = false);
            self.close_the_trial(core);
        }
        self.forget_what_was_told();
        self.choice = JoinSet::new();
    }

    fn forget_what_was_told(&mut self) {
        (self.told, self.loud) = (None, vec![]);
        (self.level, self.trial) = (None, Trial::Off);
    }

    fn is_in_a_room(&self) -> bool {
        let told = self.told.as_ref();
        told.is_some_and(|voice| voice.own().is_some())
    }

    fn is_trying(&self) -> bool {
        !matches!(self.trial, Trial::Off | Trial::Unheard)
    }

    fn close_the_trial(&mut self, core: Arc<Core>) {
        if self.is_trying() {
            self.later(async move {
                core.end_trial().await;
                Ok(())
            });
        }
    }

    /// Comes back when there is something to do, and maybe never.
    pub async fn rumour(&mut self) -> Rumour {
        let is_open = self.is_in_a_room() || self.is_trying();
        tokio::select! {
            Some(done) = self.at_work.join_next() => {
                self.begin();
                Rumour::Worked(match done {
                    Ok(done) => done.map_err(|e| explain(&e)),
                    Err(_) => Err(words::room::BROKEN.into()),
                })
            }
            key = next(&mut self.choice) => Rumour::Key(key),
            () = sleep_until(self.looked + LOOK_AT_LOUDNESS), if is_open => Rumour::Loudness,
        }
    }

    /// Does this after everything that was asked for before.
    pub fn later(&mut self, work: impl Future<Output = Result<(), CoreError>> + Send + 'static) {
        self.works.push_back(Box::pin(work));
        if self.at_work.is_empty() {
            self.begin();
        }
    }

    fn begin(&mut self) {
        if let Some(work) = self.works.pop_front() {
            self.at_work.spawn(work);
        }
    }

    fn is_busy(&self) -> bool {
        !self.at_work.is_empty()
    }

    /// A new core knows nothing about it.
    pub fn hush(&self, core: &Core) {
        core.set_muted(self.muted);
        core.set_deaf(self.deaf);
    }

    /// Lets the core go, and the room with it.
    pub async fn finish(&mut self) {
        self.forget_what_was_told();
        self.grip = Arc::default();
        self.works.clear();
        self.at_work.shutdown().await;
        self.watch.shutdown().await;
        self.choice.shutdown().await;
        self.search.shutdown().await;
    }

    fn talk_key(&self) -> TalkKey {
        if !self.fingers.can_look() {
            return TalkKey::Impossible;
        }
        if !self.choice.is_empty() {
            return TalkKey::Waiting;
        }
        match self.key.and_then(fingers::name) {
            Some(name) => TalkKey::Named(name),
            None => TalkKey::Unset,
        }
    }

    /// Looks at the keys only if there is a reason to.
    async fn watch_the_key(&mut self, core: &Arc<Core>, by_key: bool) {
        self.watch.shutdown().await;
        self.grip.change(core, |held| held.key = false);
        let Some(key) = self.key.filter(|_| by_key && self.fingers.can_look()) else {
            return;
        };
        let (core, grip, fingers) = (core.clone(), self.grip.clone(), self.fingers.clone());
        self.watch.spawn(async move {
            let mut was_down = false;
            // It is empty outside of a room.
            while !core.loudness().is_empty() {
                let is_down = fingers.is_down(key);
                if is_down != was_down {
                    grip.change(&core, |held| held.key = is_down);
                    was_down = is_down;
                }
                sleep(LOOK_AT_KEYS).await;
            }
        });
    }

    fn wait_for_a_key(&mut self) {
        self.choice = JoinSet::new();
        if !self.fingers.can_look() {
            return;
        }
        let fingers = self.fingers.clone();
        let down = move || {
            let keys = fingers::choosable().chain([ESCAPE]);
            let down = keys.filter(|key| fingers.is_down(*key));
            down.collect::<HashSet<_>>()
        };
        // The person may be quick, so we look before the window tells them.
        let mut before = down();
        let answer = async move {
            loop {
                sleep(LOOK_AT_KEYS).await;
                let now = down();
                if let Some(key) = now.difference(&before).next() {
                    return (!now.contains(&ESCAPE)).then_some(*key);
                }
                before = now;
            }
        };
        self.choice.spawn(async move {
            let answer = timeout(WAIT_FOR_A_KEY, answer).await;
            answer.ok().flatten()
        });
    }
}

impl Worker {
    pub async fn tell_voice(&mut self, core: &Core) -> Result<(), CoreError> {
        let voice = Voice {
            device: core.node().device(),
            muted: self.booth.muted,
            deaf: self.booth.deaf,
            seats: seats(core).await?,
        };
        let own = voice.own();
        self.told_outside(Air {
            in_a_room: own.is_some(),
            shows: own.is_some_and(|own| own.shows.is_some()),
        });
        if self.window.is_none() {
            return Ok(());
        }
        if self.booth.told.as_ref() != Some(&voice) {
            self.tell(Update::Voice(voice.clone()));
            self.booth.told = Some(voice);
        }
        self.tell_loudness(core);
        Ok(())
    }

    pub async fn hush(&mut self, core: &Core, muted: bool, deaf: bool) -> Result<(), CoreError> {
        (self.booth.muted, self.booth.deaf) = (muted, deaf);
        self.booth.hush(core);
        self.tell_voice(core).await
    }

    pub fn tell_loudness(&mut self, core: &Core) {
        self.booth.looked = Instant::now();
        let loudness = core.loudness().into_iter();
        let loud: Vec<_> = loudness
            .map(|(device, loud)| (device, step(strength(loud))))
            .collect();
        if loud != self.booth.loud {
            let told = loud.iter();
            let told = told.map(|(device, step)| (*device, f32::from(*step) / STEPS));
            self.tell(Update::Loud(told.collect()));
            self.booth.loud = loud;
        }
        let level = core.level().map(step);
        if level != self.booth.level {
            self.tell(Update::Level(level.map(|step| f32::from(step) / STEPS)));
            self.booth.level = level;
        }
    }

    pub fn begin_trial(&mut self, core: Arc<Core>) {
        self.set_trial(Trial::Waking);
        self.booth.later(async move { core.begin_trial().await });
    }

    pub fn listen_to_trial(&mut self, core: &Arc<Core>) {
        core.listen_to_trial();
        self.tell_trial(core);
    }

    pub fn end_trial(&mut self, core: Arc<Core>) {
        self.booth.close_the_trial(core);
        self.set_trial(Trial::Off);
    }

    fn tell_trial(&mut self, core: &Arc<Core>) {
        // One is just being opened or closed, and the core may still tell about
        // the one before.
        if self.booth.is_busy() {
            return;
        }
        let trial = match core.trial() {
            // It stays before the eyes until the person does something.
            None if self.booth.trial == Trial::Unheard && !self.booth.is_in_a_room() => return,
            None => Trial::Off,
            Some(Stage::Waking) => Trial::Waking,
            Some(Stage::Speak { left }) => Trial::Speak(left.as_secs_f32().ceil() as u8),
            Some(Stage::Listen) => Trial::Listen,
            Some(Stage::Over { heard }) => {
                self.booth.close_the_trial(core.clone());
                match heard {
                    true => Trial::Off,
                    false => Trial::Unheard,
                }
            }
        };
        self.set_trial(trial);
    }

    fn set_trial(&mut self, trial: Trial) {
        if trial != self.booth.trial {
            self.tell(Update::Trial(trial));
            self.booth.trial = trial;
        }
    }

    pub fn enter_the_room(&mut self, core: Arc<Core>, room: ChannelId) {
        self.booth.later(async move { core.join_room(room).await });
    }

    pub fn leave_the_room(&mut self, core: Arc<Core>) {
        self.booth.later(async move {
            core.leave_room().await;
            Ok(())
        });
    }

    pub fn change_sound(&mut self, core: Arc<Core>, change: SoundChange) {
        self.booth.later(async move {
            // Whatever was chosen a moment ago is already there.
            let mut chosen = sound(core.voice_settings().await?);
            chosen.change(change);
            core.set_voice_settings(settings(chosen)).await
        });
    }

    fn told_outside(&self, air: Air) {
        self.air.send_if_modified(|told| {
            let is_news = *told != air;
            *told = air;
            is_news
        });
    }

    pub async fn tell_sound(&mut self, core: &Core) -> Result<(), CoreError> {
        let chosen = sound(core.voice_settings().await?);
        let key = self.booth.talk_key();
        self.tell(Update::Sound { chosen, key });
        Ok(())
    }

    pub async fn tell_volumes(&mut self, core: &Core) -> Result<(), CoreError> {
        self.tell(Update::Volumes(core.volumes().await?));
        Ok(())
    }

    /// The system takes its time.
    pub fn look_for_devices(&mut self, core: Arc<Core>) {
        let Some(answer) = self.asker() else { return };
        self.booth.search.abort_all();
        self.booth.search.spawn(async move {
            let found = core.sound_devices().await;
            let _ = answer.send(Update::Devices(Devices {
                microphones: found.microphones,
                speakers: found.speakers,
            }));
        });
    }

    /// What the person may play into the room. The folder is theirs, so we
    /// look again every time they ask rather than remember what was there.
    pub fn tell_sounds(&mut self) {
        let Some(answer) = self.asker() else { return };
        let names = sounds::look(&self.config.data_dir);
        let _ = answer.send(Update::Sounds(names.into_iter().map(Into::into).collect()));
    }

    /// A short file, read on the press. Keeping them all in memory would cost
    /// more than reading one does.
    pub fn play_a_sound(&mut self, core: &Core, name: &str) {
        if let Some(sound) = sounds::read(&self.config.data_dir, name) {
            core.play_sound(sound);
        }
    }

    pub fn hold_the_button(&mut self, core: &Core, is_held: bool) {
        self.booth.grip.change(core, |held| held.button = is_held);
    }

    pub async fn choose_the_key(&mut self, core: &Core, wants: bool) -> Result<(), CoreError> {
        match wants {
            true => self.booth.wait_for_a_key(),
            false => self.booth.choice.shutdown().await,
        }
        self.tell_sound(core).await
    }

    pub async fn hear_rumour(&mut self, rumour: Rumour) {
        let Some(core) = self.core() else { return };
        let told = match rumour {
            Rumour::Loudness => {
                self.tell_loudness(&core);
                return self.tell_trial(&core);
            }
            Rumour::Worked(Ok(())) => self.look_around(&core).await,
            Rumour::Worked(Err(text)) => {
                self.tell(Update::Failed { draft: None, text });
                self.look_around(&core).await
            }
            Rumour::Key(key) => self.take_the_key(&core, key).await,
        };
        if let Err(e) = told {
            self.tell(Update::Trouble(explain(&e)));
        }
    }

    async fn take_the_key(&mut self, core: &Arc<Core>, key: Option<u8>) -> Result<(), CoreError> {
        if let Some(key) = key {
            self.booth.key = Some(key);
            let file = self.booth.folder.join(KEY_FILE);
            if replace(&file, key.to_string().as_bytes()).is_err() {
                self.tell(Update::Trouble(words::sound::KEY_NOT_KEPT.into()));
            }
        }
        self.look_around(core).await
    }

    /// The room, the key or the settings may be other ones now.
    async fn look_around(&mut self, core: &Arc<Core>) -> Result<(), CoreError> {
        let settings = core.voice_settings().await?;
        self.booth.watch_the_key(core, settings.hold_to_talk).await;
        // Until the last choice is made, the window knows better what it is.
        if !self.booth.is_busy() {
            self.tell_sound(core).await?;
        }
        self.tell_voice(core).await?;
        self.tell_trial(core);
        Ok(())
    }
}

fn step(strength: f32) -> u8 {
    (strength * STEPS).round() as u8
}

/// Anything unclear means that no key has been chosen.
fn read_key(folder: &Path) -> Option<u8> {
    let key = std::fs::read_to_string(folder.join(KEY_FILE)).ok()?;
    let key: u8 = key.trim().parse().ok()?;
    fingers::choosable().find(|known| *known == key)
}

fn sound(settings: VoiceSettings) -> Sound {
    Sound {
        echo: settings.echo,
        noise: settings.noise,
        gain: settings.gain,
        music: settings.music,
        hold_to_talk: settings.hold_to_talk,
        volume: settings.volume,
        threshold: settings.threshold,
        microphone: settings.microphone,
        speakers: settings.speakers,
        fps: settings.fps,
    }
}

fn settings(sound: Sound) -> VoiceSettings {
    VoiceSettings {
        echo: sound.echo,
        noise: sound.noise,
        gain: sound.gain,
        music: sound.music,
        hold_to_talk: sound.hold_to_talk,
        volume: sound.volume,
        threshold: sound.threshold,
        microphone: sound.microphone,
        speakers: sound.speakers,
        fps: sound.fps,
    }
}

async fn seats(core: &Core) -> Result<Vec<Seat>, CoreError> {
    let seated = core.rooms().await?.into_iter();
    let seats = seated.map(|seated| Seat {
        room: seated.channel,
        user: seated.user,
        device: seated.device,
        muted: seated.muted,
        deaf: seated.deaf,
        shows: seated.screen.map(|screen| Shows {
            sound: screen.sound,
        }),
    });
    Ok(seats.collect())
}

#[cfg(test)]
mod tests {
    use tokio::sync::oneshot;

    use super::*;

    /// Presses nothing.
    struct Calm;

    impl Fingers for Calm {
        fn can_look(&self) -> bool {
            true
        }

        fn is_down(&self, _: u8) -> bool {
            false
        }

        fn idle(&self) -> Option<Duration> {
            None
        }
    }

    fn booth() -> Booth {
        Booth::new(Path::new("nowhere"), Arc::new(Calm))
    }

    async fn worked(booth: &mut Booth) -> Result<(), String> {
        match booth.rumour().await {
            Rumour::Worked(done) => done,
            _ => panic!("nobody was asked for anything else"),
        }
    }

    #[tokio::test]
    async fn work_goes_on_while_we_do_something_else() {
        let (mut booth, (tell, told)) = (booth(), oneshot::channel());
        booth.later(async {
            tell.send(()).unwrap();
            Ok(())
        });
        let told = timeout(Duration::from_secs(10), told).await;
        assert!(told.is_ok(), "it waits for us, and we may wait for it");
        assert!(worked(&mut booth).await.is_ok());
    }

    #[tokio::test]
    async fn broken_work_does_not_stop_the_next_one() {
        let mut booth = booth();
        booth.later(async { panic!("this one is broken on purpose") });
        booth.later(async { Ok(()) });
        assert_eq!(worked(&mut booth).await, Err(words::room::BROKEN.into()));
        assert!(worked(&mut booth).await.is_ok());
        assert!(!booth.is_busy());
    }

    #[tokio::test(start_paused = true)]
    async fn question_about_a_key_ends_by_itself() {
        let (mut booth, start) = (booth(), Instant::now());
        booth.wait_for_a_key();
        assert!(booth.talk_key() == TalkKey::Waiting);
        let rumour = timeout(Duration::from_secs(60), booth.rumour()).await;
        assert!(matches!(rumour, Ok(Rumour::Key(None))), "it still waits");
        assert_eq!(start.elapsed().as_secs(), WAIT_FOR_A_KEY.as_secs());
        assert!(booth.talk_key() == TalkKey::Unset);
    }

    #[tokio::test(start_paused = true)]
    async fn nobody_listens_to_a_room_that_is_gone() {
        let mut booth = booth();
        let (user, device) = (aravan_protocol::UserId([1; 32]), DeviceId([1; 32]));
        booth.told = Some(Voice {
            device,
            muted: false,
            deaf: false,
            seats: vec![Seat {
                room: ChannelId(aravan_protocol::EventId([2; 32])),
                user,
                device,
                muted: false,
                deaf: false,
                shows: None,
            }],
        });
        let rumour = booth.rumour().await;
        assert!(matches!(rumour, Rumour::Loudness));
        booth.finish().await;
        let rumour = timeout(Duration::from_secs(60), booth.rumour()).await;
        assert!(rumour.is_err(), "there is nothing to do");
    }

    #[tokio::test]
    async fn question_does_not_outlive_its_window() {
        let mut booth = booth();
        booth.wait_for_a_key();
        booth.change_window(None);
        assert!(booth.talk_key() == TalkKey::Unset);
    }
}
