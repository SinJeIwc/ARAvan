//! The window: what people see. It knows nothing about the network or the
//! disk, and talks to the rest of the program through [`link`].
#![forbid(unsafe_code)]

mod faces;
mod files;
mod group;
mod guise;
mod hint;
mod household;
pub mod link;
pub mod look;
pub mod motion;
mod naming;
mod news;
mod paper;
mod room;
pub mod scene;
mod secret;
mod tune;
mod welcome;
mod window;
pub mod words;

pub use window::{AppWindow, window_options};
