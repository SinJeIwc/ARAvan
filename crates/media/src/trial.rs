//! A person listens to themselves before any friend does. What they say is kept
//! only here, and only until they have heard it.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::sound::{Choice, Line, Sound, Trouble};
use crate::voice::{Frame, Listener, SILENCE, Settings, Speaker, TICK, Tick, loudness, strength};
use crate::{QUEUE, lock};

pub struct Trial {
    // The first field is dropped first: after that nobody calls us.
    _devices: Box<dyn Send + Sync>,
    studio: Arc<Studio>,
    began: Instant,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    /// The microphone has not said anything yet: a headset takes a while.
    Waking,
    Speak {
        left: Duration,
    },
    Listen,
    Over {
        /// Friends would hear something.
        heard: bool,
    },
}

struct Studio {
    settings: Mutex<Settings>,
    tape: Mutex<Tape>,
    /// Bits of an `f32`.
    level: AtomicU32,
}

/// In ticks.
const LONGEST: u32 = 500;
/// So much is played before the first word.
const BREATH: u32 = 20;
/// The last frames are heard a little later than they come.
const TAIL: u32 = 30;
/// Without a microphone or speakers it would never end.
const LIMIT: Duration = Duration::from_secs(20);

enum Tape {
    Recording {
        frames: VecDeque<Frame>,
        ticks: u32,
        /// The first tick with a voice in it.
        first: Option<u32>,
    },
    Playing {
        frames: VecDeque<Frame>,
        listener: Box<Listener>,
        tick: u32,
        end: u32,
    },
    Over {
        heard: bool,
    },
}

impl Trial {
    pub fn start(
        sound: &dyn Sound,
        choice: Choice,
        settings: Settings,
        trouble: impl Fn(Trouble) + Send + Sync + 'static,
    ) -> Trial {
        let studio = Arc::new(Studio {
            settings: Mutex::new(settings),
            tape: Mutex::new(Tape::Recording {
                frames: VecDeque::new(),
                ticks: 0,
                first: None,
            }),
            level: AtomicU32::new(0),
        });
        let (from_microphone, ticks) = sync_channel(QUEUE);
        let (recording, playing) = (studio.clone(), studio.clone());
        // Ends when the devices are closed and with them the channel.
        std::thread::spawn(move || recording.record(&ticks));
        let line = Line {
            heard: Box::new(move |tick| {
                let _ = from_microphone.try_send(*tick);
            }),
            next: Box::new(move || playing.next()),
            trouble: Box::new(trouble),
        };
        Trial {
            _devices: sound.open(choice, line),
            studio,
            began: Instant::now(),
        }
    }

    /// What is said from now on sounds like this.
    pub fn change(&self, settings: Settings) {
        *lock(&self.studio.settings) = settings;
    }

    /// The person has said enough.
    pub fn listen(&self) {
        lock(&self.studio.tape).listen();
    }

    pub fn stage(&self) -> Stage {
        let mut tape = lock(&self.studio.tape);
        if self.began.elapsed() > LIMIT {
            tape.finish();
        }
        match &*tape {
            Tape::Recording { ticks: 0, .. } => Stage::Waking,
            Tape::Recording { ticks, .. } => Stage::Speak {
                left: Duration::from_millis(10) * (LONGEST - ticks),
            },
            Tape::Playing { .. } => Stage::Listen,
            Tape::Over { heard } => Stage::Over { heard: *heard },
        }
    }

    /// How strong the voice is right now, also when it is only played.
    pub fn level(&self) -> f32 {
        match self.stage() {
            Stage::Speak { .. } | Stage::Listen => f32::from_bits(self.studio.level.load(Relaxed)),
            Stage::Waking | Stage::Over { .. } => 0.0,
        }
    }
}

impl Studio {
    fn record(&self, ticks: &Receiver<Tick>) {
        let mut speaker = Speaker::new(lock(&self.settings).clone());
        for tick in ticks {
            if !lock(&self.tape).is_recording() {
                continue;
            }
            let settings = lock(&self.settings).clone();
            if settings != *speaker.settings() {
                speaker.change(settings);
            }
            let frame = speaker.say(&tick);
            let is_voice = strength(loudness(speaker.said())) > 0.0;
            // The speakers may ask for the next tick, so not while cleaning.
            let mut tape = lock(&self.tape);
            self.show(speaker.level());
            tape.record(frame, is_voice);
        }
    }

    fn next(&self) -> Tick {
        let mut tape = lock(&self.tape);
        if !matches!(*tape, Tape::Playing { .. }) {
            return SILENCE;
        }
        let tick = tape.play();
        self.show(strength(loudness(&tick)));
        tick
    }

    fn show(&self, level: f32) {
        self.level.store(level.to_bits(), Relaxed);
    }
}

impl Tape {
    fn is_recording(&self) -> bool {
        matches!(self, Tape::Recording { .. })
    }

    fn record(&mut self, frame: Option<Frame>, is_voice: bool) {
        let Tape::Recording {
            frames,
            ticks,
            first,
        } = self
        else {
            return;
        };
        frames.extend(frame);
        if is_voice {
            first.get_or_insert(*ticks);
        }
        *ticks += 1;
        if *ticks == LONGEST {
            self.listen();
        }
    }

    fn listen(&mut self) {
        let Tape::Recording {
            frames,
            ticks,
            first,
        } = self
        else {
            return;
        };
        *self = match first {
            None => Tape::Over { heard: false },
            Some(first) => Tape::Playing {
                tick: first.saturating_sub(BREATH),
                end: *ticks + TAIL,
                frames: std::mem::take(frames),
                listener: Box::new(Listener::new()),
            },
        };
    }

    fn play(&mut self) -> Tick {
        let Tape::Playing {
            frames,
            listener,
            tick,
            end,
        } = self
        else {
            return SILENCE;
        };
        let begin = *tick * TICK as u32;
        frames.retain(|frame| frame.at >= begin);
        // As they would come from a friend who is near.
        while let Some(frame) = frames.pop_front_if(|frame| frame.at < begin + TICK as u32) {
            listener.take(&frame);
        }
        let heard = listener.hear();
        *tick += 1;
        if tick == end {
            *self = Tape::Over { heard: true };
        }
        heard
    }

    fn finish(&mut self) {
        let heard = match self {
            Tape::Recording { first, .. } => first.is_some(),
            Tape::Playing { .. } => true,
            Tape::Over { .. } => return,
        };
        *self = Tape::Over { heard };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::NoSound;

    #[test]
    fn nobody_waits_for_a_microphone_that_is_not_there() {
        let mut trial = Trial::start(&NoSound, Choice::default(), Settings::default(), |_| {});
        assert_eq!(trial.stage(), Stage::Waking);
        trial.began -= LIMIT * 2;
        assert_eq!(trial.stage(), Stage::Over { heard: false });
    }
}
