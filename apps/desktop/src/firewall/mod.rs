//! The first time a program listens to the network, Windows asks whether it
//! may. Who presses "Cancel" gets a rule that forbids it, and never hears of it
//! again.

#[cfg(windows)]
mod defender;
#[cfg(any(windows, test))]
mod rules;

#[cfg(windows)]
pub use defender::Defender as System;

/// What came of asking for permission.
#[cfg_attr(not(windows), allow(dead_code))] // others have nothing to refuse
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Passed {
    Yes,
    /// The person does not want it.
    Refused,
    Failed,
}

/// Both may take a while.
pub trait Firewall: Send + Sync {
    /// It does not let friends write to us first.
    fn is_shut(&self) -> bool;

    /// Asks the person, and takes away what was forbidden to this program.
    fn pass(&self) -> Passed;
}

/// Other systems forbid nothing, or do it in ways we do not know.
#[cfg(not(windows))]
pub struct System;

#[cfg(not(windows))]
impl Firewall for System {
    fn is_shut(&self) -> bool {
        false
    }

    fn pass(&self) -> Passed {
        Passed::Yes
    }
}
