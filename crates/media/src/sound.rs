//! Where sound comes from and where it goes.

use crate::voice::Tick;

/// The devices of a computer. Tests have their own, and a computer without
/// any has [`NoSound`].
pub trait Sound: Send + Sync {
    /// What the person can choose from.
    fn devices(&self) -> Devices;

    /// Goes on until the result is dropped. If a device is missing, `trouble`
    /// hears about it, and the other one works.
    fn open(&self, choice: Choice, line: Line) -> Box<dyn Send + Sync>;

    /// Everything that the computer plays, except for ourselves: friends must
    /// not hear their own voices. Goes on until the result is dropped. `None`
    /// if this computer cannot do that.
    fn overhear(&self, _heard: Box<dyn FnMut(&Tick) + Send>) -> Option<Box<dyn Send + Sync>> {
        None
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Devices {
    pub microphones: Vec<String>,
    pub speakers: Vec<String>,
}

/// `None` is the device that the system uses, also if it becomes another one.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Choice {
    pub microphone: Option<String>,
    pub speakers: Option<String>,
}

/// Called by the devices, 100 times in a second each.
pub struct Line {
    /// The microphone has heard this.
    pub heard: Box<dyn FnMut(&Tick) + Send>,
    /// What the speakers have to play next.
    pub next: Box<dyn FnMut() -> Tick + Send>,
    pub trouble: Box<dyn Fn(Trouble) + Send + Sync>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Trouble {
    Microphone(String),
    Speakers(String),
}

pub struct NoSound;

impl Sound for NoSound {
    fn devices(&self) -> Devices {
        Devices::default()
    }

    fn open(&self, _: Choice, _: Line) -> Box<dyn Send + Sync> {
        Box::new(())
    }
}
