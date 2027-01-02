//! The window: what people see. It knows nothing about the network or the
//! disk, and talks to the rest of the program through [`link`].
#![forbid(unsafe_code)]

mod badge;
mod board;
mod controls;
mod crop;
mod faces;
mod files;
mod group;
mod guise;
mod hint;
pub mod link;
pub mod look;
pub mod motion;
mod news;
mod options;
mod paper;
mod pictures;
mod room;
mod rows;
pub mod scene;
mod secret;
mod stories;
mod strip;
mod welcome;
mod window;
pub mod words;

pub use strip::{Dress, STRIP_TITLE, Strip, strip_options};
pub use window::{AppWindow, window_options};
