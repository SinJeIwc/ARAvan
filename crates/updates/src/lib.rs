//! What a release is, whether it is really ours, and how it takes the place of
//! the program that is running.
#![forbid(unsafe_code)]

pub mod keys;
mod release;

pub use release::{MOST_BYTES, Part, Refusal, Release, SEALED, seal, target, unseal};
