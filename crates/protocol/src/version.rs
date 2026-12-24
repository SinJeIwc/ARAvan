//! Protocol version and compatibility between peers.
//!
//! Peers are compatible when their major versions match. A minor bump only
//! adds things old peers can safely ignore.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub struct ProtocolVersion {
    pub major: u16,
    pub minor: u16,
}

/// The version this build speaks.
pub const PROTOCOL_VERSION: ProtocolVersion = ProtocolVersion { major: 1, minor: 0 };

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Compat {
    Compatible,
    /// The peer runs an older major version and must update.
    PeerOutdated,
    /// The peer runs a newer major version; we must update.
    WeAreOutdated,
}

/// Compatibility is decided by the major version only.
pub fn compat(ours: ProtocolVersion, theirs: ProtocolVersion) -> Compat {
    use std::cmp::Ordering::*;
    match theirs.major.cmp(&ours.major) {
        Equal => Compat::Compatible,
        Less => Compat::PeerOutdated,
        Greater => Compat::WeAreOutdated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn v(major: u16, minor: u16) -> ProtocolVersion {
        ProtocolVersion { major, minor }
    }

    #[test]
    fn same_major_is_compatible() {
        assert_eq!(compat(v(1, 0), v(1, 7)), Compat::Compatible);
    }
    #[test]
    fn older_peer_major_is_outdated() {
        assert_eq!(compat(v(2, 0), v(1, 9)), Compat::PeerOutdated);
    }
    #[test]
    fn newer_peer_major_means_we_are_outdated() {
        assert_eq!(compat(v(1, 0), v(2, 0)), Compat::WeAreOutdated);
    }
}
