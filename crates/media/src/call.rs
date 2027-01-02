//! A call as one computer sees it: devices on one side, frames on the other.
//!
//! The speakers ask for the next tick, and everything that friends have said
//! is decoded and mixed right there: a queue in between would only make the
//! voices late. The microphone has a thread of its own, because the voice is
//! cleaned with the help of what the speakers play.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, sync_channel};
use std::sync::{Arc, Mutex};

use crate::board::{Board, Sample};
use crate::sound::{Choice, Line, Sound, Trouble};
use crate::voice::{Frame, Listener, Mixer, SILENCE, Settings, Speaker, Tick, loudness};
use crate::{QUEUE, lock};

/// `Who` tells the friends apart.
pub struct Call<Who> {
    // The first field is dropped first: after that nobody calls us.
    _devices: Box<dyn Send + Sync>,
    ears: Arc<Mutex<Ears<Who>>>,
    mouth: Arc<Mouth>,
    board: Arc<Mutex<Board>>,
}

/// What the thread of the microphone has to know.
struct Mouth {
    settings: Mutex<Settings>,
    microphone: Mutex<Microphone>,
    /// Bits of an `f32`, and so is the next one.
    loudness: AtomicU32,
    level: AtomicU32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Microphone {
    Open,
    /// Closes after so many ticks.
    Closing(u32),
    Closed,
}

/// People let the key go a little before the word ends.
const LAST_WORD: u32 = 20;

enum Sounded {
    Here,
    /// Played by our speakers, so the microphone may hear it too.
    Played,
}

impl<Who: Eq + Hash + Clone + Send + 'static> Call<Who> {
    /// `out` gets the frames for the friends, on a thread of its own. The
    /// microphone stays closed until [`Call::open_microphone`]: the person may be
    /// muted, and the devices do not wait to be told.
    pub fn start(
        sound: &dyn Sound,
        choice: Choice,
        settings: Settings,
        out: impl FnMut(Frame) + Send + 'static,
        trouble: impl Fn(Trouble) + Send + Sync + 'static,
    ) -> Call<Who> {
        let ears = Arc::new(Mutex::new(Ears::default()));
        let mouth = Arc::new(Mouth {
            settings: Mutex::new(settings),
            microphone: Mutex::new(Microphone::Closed),
            loudness: AtomicU32::new(0),
            level: AtomicU32::new(0),
        });
        let board = Arc::new(Mutex::new(Board::default()));
        let (from_microphone, ticks) = sync_channel(QUEUE);
        let from_speakers = from_microphone.clone();
        let (listening, speaking) = (ears.clone(), mouth.clone());
        let (playing, heard_here) = (board.clone(), board.clone());
        // Ends when the devices are closed and with them the channel.
        std::thread::spawn(move || speak(&speaking, &heard_here, &ticks, out));
        let line = Line {
            heard: Box::new(move |tick| {
                let _ = from_microphone.try_send((Sounded::Here, *tick));
            }),
            next: Box::new(move || {
                let mut tick = lock(&listening).next();
                // The person hears their own soundboard too, and the echo
                // cleaner is told about it along with everything else.
                for (tick, own) in tick.iter_mut().zip(*lock(&playing).last()) {
                    *tick = (*tick + own).clamp(-1.0, 1.0);
                }
                let _ = from_speakers.try_send((Sounded::Played, tick));
                tick
            }),
            trouble: Box::new(trouble),
        };
        Call {
            _devices: sound.open(choice, line),
            ears,
            mouth,
            board,
        }
    }

    /// Plays a short sound of ours into the call, from the beginning. The
    /// friends hear it, and so does the person. It goes out even while the
    /// microphone is closed: pressing the button is saying something.
    pub fn play(&self, sound: Arc<Sample>) {
        lock(&self.board).play(sound);
    }

    /// Cuts short whatever the soundboard is playing.
    pub fn stop_playing(&self) {
        lock(&self.board).stop();
    }

    pub fn is_playing(&self) -> bool {
        lock(&self.board).is_playing()
    }

    /// A friend has said something. Another `take` means that the numbers of
    /// frames begin anew.
    pub fn take(&self, who: &Who, take: u32, frame: &Frame) {
        lock(&self.ears).take(who, take, frame);
    }

    /// The friend has left.
    pub fn forget(&self, who: &Who) {
        lock(&self.ears).friends.remove(who);
    }

    /// 1 is as loud as they speak.
    pub fn set_volume(&self, who: &Who, volume: f32) {
        lock(&self.ears).volumes.insert(who.clone(), volume);
    }

    /// Plays nothing.
    pub fn set_deaf(&self, deaf: bool) {
        lock(&self.ears).set_deaf(deaf);
    }

    pub fn open_microphone(&self) {
        *lock(&self.mouth.microphone) = Microphone::Open;
    }

    pub fn close_microphone(&self) {
        *lock(&self.mouth.microphone) = Microphone::Closed;
    }

    /// Like closing it, but the last word is heard to its end.
    pub fn release_microphone(&self) {
        let mut microphone = lock(&self.mouth.microphone);
        if *microphone == Microphone::Open {
            *microphone = Microphone::Closing(LAST_WORD);
        }
    }

    pub fn change(&self, settings: Settings) {
        *lock(&self.mouth.settings) = settings;
    }

    /// How loud we are for the others, from 0 to 1.
    pub fn loudness(&self) -> f32 {
        f32::from_bits(self.mouth.loudness.load(Relaxed))
    }

    /// How strong the voice is, also when it is below the threshold and nobody
    /// hears it. Nothing while the microphone is closed.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.mouth.level.load(Relaxed))
    }

    /// How loud everyone is whom we have heard here.
    pub fn loudness_of(&self) -> Vec<(Who, f32)> {
        let ears = lock(&self.ears);
        let friends = ears.friends.iter();
        friends
            .map(|(who, friend)| (who.clone(), friend.loudness))
            .collect()
    }
}

fn speak(
    mouth: &Mouth,
    board: &Mutex<Board>,
    ticks: &Receiver<(Sounded, Tick)>,
    mut out: impl FnMut(Frame),
) {
    let mut speaker = Speaker::new(lock(&mouth.settings).clone());
    for (sounded, tick) in ticks {
        if let Sounded::Played = sounded {
            speaker.played(&tick);
            continue;
        }
        let settings = lock(&mouth.settings).clone();
        if settings != *speaker.settings() {
            speaker.change(settings);
        }
        // The microphone is the clock of the soundboard: a tick of the one is
        // a tick of the other.
        speaker.play_along(lock(board).tick());
        let is_open = lock(&mouth.microphone).is_open_for_a_tick();
        let frame = match is_open {
            true => speaker.say(&tick),
            false => speaker.say_nothing(&tick),
        };
        let loud = loudness(speaker.said());
        mouth.loudness.store(loud.to_bits(), Relaxed);
        mouth.level.store(speaker.level().to_bits(), Relaxed);
        if let Some(frame) = frame {
            out(frame);
        }
    }
}

impl Microphone {
    fn is_open_for_a_tick(&mut self) -> bool {
        match self {
            Microphone::Open => true,
            Microphone::Closing(0) | Microphone::Closed => {
                *self = Microphone::Closed;
                false
            }
            Microphone::Closing(ticks) => {
                *ticks -= 1;
                true
            }
        }
    }
}

struct Ears<Who> {
    friends: HashMap<Who, Friend>,
    /// Of those who are not here too.
    volumes: HashMap<Who, f32>,
    mixer: Mixer,
    deaf: bool,
}

struct Friend {
    take: u32,
    listener: Listener,
    loudness: f32,
}

impl<Who> Default for Ears<Who> {
    fn default() -> Ears<Who> {
        Ears {
            friends: HashMap::new(),
            volumes: HashMap::new(),
            mixer: Mixer::default(),
            deaf: false,
        }
    }
}

impl<Who: Eq + Hash + Clone> Ears<Who> {
    fn take(&mut self, who: &Who, take: u32, frame: &Frame) {
        if self.deaf {
            return;
        }
        let new = || Friend {
            take,
            listener: Listener::new(),
            loudness: 0.0,
        };
        let friend = self.friends.entry(who.clone()).or_insert_with(new);
        if friend.take != take {
            *friend = new();
        }
        friend.listener.take(frame);
    }

    fn set_deaf(&mut self, deaf: bool) {
        self.deaf = deaf;
        // What they said before is old by the time we listen again.
        self.friends.clear();
    }

    fn next(&mut self) -> Tick {
        let mut sum = SILENCE;
        for (who, friend) in &mut self.friends {
            let heard = friend.listener.hear();
            friend.loudness = loudness(&heard);
            let volume = self.volumes.get(who).copied().unwrap_or(1.0);
            sum.iter_mut()
                .zip(heard)
                .for_each(|(sum, own)| *sum += own * volume);
        }
        self.mixer.finish(&mut sum);
        sum
    }
}
