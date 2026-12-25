//! Sound and screens for calls. Knows nothing about friends, groups or the
//! network: raw sound and pictures go in, small frames come out, and the other
//! way round.
#![forbid(unsafe_code)]

pub mod call;
#[cfg(all(windows, feature = "devices"))]
mod overhear;
pub mod screen;
pub mod sound;
#[cfg(feature = "devices")]
mod system;
pub mod voice;

#[cfg(feature = "devices")]
pub use system::System;
