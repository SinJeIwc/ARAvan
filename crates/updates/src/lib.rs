//! What a release is, whether it is really ours, and how it takes the place of
//! the program that is running.
#![forbid(unsafe_code)]

pub mod home;
pub mod keys;
mod release;
mod shelf;
#[cfg(feature = "net")]
mod shop;

pub use home::Home;
pub use release::{MOST_BYTES, Part, Refusal, Release, SEALED, seal, target, unseal};
pub use shelf::{Ready, Shelf};
#[cfg(feature = "net")]
pub use shop::{Found, Shop, Trouble, page};
