//! Sound for calls. Knows nothing about friends, groups or the network: raw
//! sound goes in, small frames come out, and the other way round.
#![forbid(unsafe_code)]

pub mod call;
pub mod sound;
#[cfg(feature = "devices")]
mod system;
pub mod voice;

#[cfg(feature = "devices")]
pub use system::System;
