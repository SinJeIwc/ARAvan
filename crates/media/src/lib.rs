//! Sound and screens for calls. Knows nothing about friends, groups or the
//! network: raw sound and pictures go in, small frames come out, and the other
//! way round.
#![forbid(unsafe_code)]

pub mod call;
pub mod note;
#[cfg(all(windows, feature = "devices"))]
mod overhear;
pub mod screen;
pub mod sound;
pub mod speech;
#[cfg(feature = "devices")]
mod system;
pub mod trial;
pub mod voice;

use std::sync::{Mutex, MutexGuard};

#[cfg(feature = "devices")]
pub use system::System;

/// Half a second of ticks from both devices. If the computer cannot keep up,
/// there is no use in more.
const QUEUE: usize = 100;

/// A friend with a broken voice must not silence everyone else, so a panic
/// in between changes nothing.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}
