//! Devices that are moved by hand.
#![allow(dead_code, reason = "not every test needs all of it")]

use std::sync::{Arc, Mutex};

use aravan_media::sound::{Choice, Devices, Line, Sound, Trouble};
use aravan_media::voice::Tick;

/// Does nothing until the test asks for it.
#[derive(Clone, Default)]
pub struct Bench(Arc<Mutex<Option<Line>>>);

struct Closes(Bench);

impl Drop for Closes {
    fn drop(&mut self) {
        *self.0.0.lock().unwrap() = None;
    }
}

impl Sound for Bench {
    fn devices(&self) -> Devices {
        Devices::default()
    }

    fn open(&self, _: Choice, line: Line) -> Box<dyn Send + Sync> {
        *self.0.lock().unwrap() = Some(line);
        Box::new(Closes(self.clone()))
    }
}

impl Bench {
    pub fn is_open(&self) -> bool {
        self.0.lock().unwrap().is_some()
    }

    /// Like a device that is taken away.
    pub fn trouble(&self, trouble: Trouble) {
        (self.0.lock().unwrap().as_mut().unwrap().trouble)(trouble);
    }

    pub fn hear(&self, tick: &Tick) {
        (self.0.lock().unwrap().as_mut().unwrap().heard)(tick);
    }

    pub fn play(&self) -> Tick {
        (self.0.lock().unwrap().as_mut().unwrap().next)()
    }
}
