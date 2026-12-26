//! Voice rooms: what the window has to know about them, and what opens the
//! microphone.

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aravan_core::room::VoiceSettings;
use aravan_core::{Core, CoreError};
use aravan_protocol::{ChannelId, DeviceId};
use aravan_ui::link::{Devices, Seat, Shows, Sound, TalkKey, Update, Voice};
use aravan_ui::words;
use aravan_words::explain;
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep, sleep_until};

use super::Worker;
use crate::fingers::{self, ESCAPE, Fingers};
use crate::taste::replace;

/// The rings around the faces need no more.
const LOOK_AT_LOUDNESS: Duration = Duration::from_millis(50);
/// Nobody notices that the microphone has opened so much later.
const LOOK_AT_KEYS: Duration = Duration::from_millis(15);
const KEY_FILE: &str = "talk-key";
/// So many steps between silence and a scream are told apart.
const STEPS: f32 = 50.0;

pub struct Booth {
    muted: bool,
    deaf: bool,
    /// What the window knows already.
    told: Option<Voice>,
    loud: Vec<(DeviceId, u8)>,
    looked: Instant,
    /// Going in and out and the like, one after another.
    works: VecDeque<Work>,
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
    Worked(Result<(), CoreError>),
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
            looked: Instant::now(),
            works: VecDeque::new(),
            fingers,
            key: read_key(folder),
            folder: folder.into(),
            grip: Arc::default(),
            watch: JoinSet::new(),
            choice: JoinSet::new(),
            search: JoinSet::new(),
        }
    }

    /// A new window knows nothing, and nobody holds its button.
    pub fn change_window(&mut self, core: Option<&Core>) {
        self.told = None;
        self.loud = vec![];
        self.choice.abort_all();
        if let Some(core) = core {
            self.grip.change(core, |held| held.button = false);
        }
    }

    /// Comes back when there is something to do, and maybe never.
    pub async fn rumour(&mut self) -> Rumour {
        let told = self.told.as_ref();
        let is_in_a_room = told.is_some_and(|voice| voice.own().is_some());
        tokio::select! {
            done = work(&mut self.works) => Rumour::Worked(done),
            Some(Ok(key)) = self.choice.join_next() => Rumour::Key(key),
            () = sleep_until(self.looked + LOOK_AT_LOUDNESS), if is_in_a_room => Rumour::Loudness,
        }
    }

    /// Does this after everything that was asked for before.
    pub fn later(&mut self, work: impl Future<Output = Result<(), CoreError>> + Send + 'static) {
        self.works.push_back(Box::pin(work));
    }

    /// Lets the core go.
    pub async fn finish(&mut self) {
        self.works.clear();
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
        self.choice.abort_all();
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
        self.choice.spawn(async move {
            loop {
                sleep(LOOK_AT_KEYS).await;
                let now = down();
                if let Some(key) = now.difference(&before).next() {
                    return (!now.contains(&ESCAPE)).then_some(*key);
                }
                before = now;
            }
        });
    }
}

/// May be dropped halfway and called again.
async fn work(works: &mut VecDeque<Work>) -> Result<(), CoreError> {
    let Some(work) = works.front_mut() else {
        return std::future::pending().await;
    };
    let done = work.await;
    works.pop_front();
    done
}

impl Worker {
    pub async fn tell_voice(&mut self, core: &Core) -> Result<(), CoreError> {
        if self.window.is_none() {
            return Ok(());
        }
        let voice = Voice {
            device: core.node().device(),
            muted: self.booth.muted,
            deaf: self.booth.deaf,
            seats: seats(core).await?,
        };
        if self.booth.told.as_ref() != Some(&voice) {
            self.tell(Update::Voice(voice.clone()));
            self.booth.told = Some(voice);
        }
        self.tell_loudness(core);
        Ok(())
    }

    pub async fn hush(&mut self, core: &Core, muted: bool, deaf: bool) -> Result<(), CoreError> {
        (self.booth.muted, self.booth.deaf) = (muted, deaf);
        core.set_muted(muted);
        core.set_deaf(deaf);
        self.tell_voice(core).await
    }

    pub fn tell_loudness(&mut self, core: &Core) {
        self.booth.looked = Instant::now();
        let loudness = core.loudness().into_iter();
        let loud: Vec<_> = loudness
            .map(|(device, loud)| (device, (voice(loud) * STEPS).round() as u8))
            .collect();
        if loud != self.booth.loud {
            let told = loud.iter();
            let told = told.map(|(device, step)| (*device, f32::from(*step) / STEPS));
            self.tell(Update::Loud(told.collect()));
            self.booth.loud = loud;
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

    pub fn change_sound(&mut self, core: Arc<Core>, sound: Sound) {
        let settings = settings(sound);
        self.booth
            .later(async move { core.set_voice_settings(settings).await });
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
            Rumour::Loudness => return self.tell_loudness(&core),
            Rumour::Worked(Ok(())) => self.look_around(&core).await,
            Rumour::Worked(Err(e)) => {
                let text = explain(&e);
                return self.tell(Update::Failed { draft: None, text });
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
        self.tell_sound(core).await?;
        self.tell_voice(core).await
    }
}

/// How loud somebody speaks, from 0 to 1. What a microphone hears in an empty
/// room is not a voice.
fn voice(loudness: f32) -> f32 {
    let (nobody, scream) = (0.35, 0.8);
    ((loudness - nobody) / (scream - nobody)).clamp(0.0, 1.0)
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
        microphone: settings.microphone,
        speakers: settings.speakers,
    }
}

fn settings(sound: Sound) -> VoiceSettings {
    VoiceSettings {
        echo: sound.echo,
        noise: sound.noise,
        gain: sound.gain,
        music: sound.music,
        hold_to_talk: sound.hold_to_talk,
        microphone: sound.microphone,
        speakers: sound.speakers,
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
    use super::*;

    #[test]
    fn noise_of_a_room_is_not_a_voice() {
        assert_eq!(voice(0.0), 0.0);
        assert_eq!(voice(0.3), 0.0);
        assert!(voice(0.5) > 0.3 && voice(0.5) < 0.4);
        assert_eq!(voice(1.0), 1.0);
    }
}
