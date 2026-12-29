//! Everything here goes in ticks of 10 ms.

mod gate;
mod listen;
mod mix;
mod speak;

pub use listen::Listener;
pub use mix::Mixer;
pub use speak::{Quality, Settings, Speaker};

/// How often sound is measured, in a second.
pub const RATE: usize = 48_000;

/// Sound of one tick: left and right, one after another. Full volume is 1.
pub type Tick = [f32; TICK * 2];
pub(crate) const TICK: usize = RATE / 100;

pub const SILENCE: Tick = [0.0; TICK * 2];

/// A piece of sound that is small enough to send.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Frame {
    /// They go one after another, so it is clear when one is lost.
    pub number: u32,
    /// When it begins, in samples. Jumps after silence, which is not sent.
    pub at: u32,
    pub sound: Vec<u8>,
}

/// From 0 to 1, as people hear it: every doubling of the loudness is a step
/// of the same size.
pub fn loudness(tick: &Tick) -> f32 {
    let power = tick.iter().map(|sample| sample * sample).sum::<f32>() / tick.len() as f32;
    let decibels = 10.0 * power.max(1e-10).log10();
    ((decibels + QUIET) / QUIET).clamp(0.0, 1.0)
}

/// How strong a voice of this loudness is, from 0 to 1. What a microphone
/// hears in an empty room is not a voice.
pub fn strength(loudness: f32) -> f32 {
    let (nobody, scream) = (0.35, 0.8);
    ((loudness - nobody) / (scream - nobody)).clamp(0.0, 1.0)
}

/// So many decibels below the full volume there is nothing to hear.
const QUIET: f32 = 60.0;
