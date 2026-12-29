//! Identifiers. All of them are 32 bytes: a public key or a BLAKE3 hash.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::hlc::Hlc;

macro_rules! id32 {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        pub struct $name(pub [u8; 32]);

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), short_hex(&self.0))
            }
        }
    };
}

id32!(
    /// A group of friends.
    GroupId
);
id32!(
    /// A person: the public key of their [`crate::UserKey`].
    UserId
);
id32!(
    /// One device of a person: the public key of its [`crate::DeviceKey`],
    /// which is also its iroh endpoint key.
    DeviceId
);
id32!(
    /// BLAKE3 of the signed event content.
    EventId
);
id32!(
    /// BLAKE3 of an encoded event body.
    BodyHash
);
id32!(
    /// BLAKE3 of a file.
    BlobHash
);

/// A channel is named by the event that created it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ChannelId(pub EventId);

impl fmt::Debug for ChannelId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ChannelId({})", short_hex(&self.0.0))
    }
}

/// A role is named by the event that created it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RoleId(pub EventId);

impl fmt::Debug for RoleId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RoleId({})", short_hex(&self.0.0))
    }
}

impl BlobHash {
    pub fn of(bytes: &[u8]) -> BlobHash {
        BlobHash(*blake3::hash(bytes).as_bytes())
    }
}

impl BodyHash {
    pub fn of(bytes: &[u8]) -> BodyHash {
        BodyHash(*blake3::hash(bytes).as_bytes())
    }
}

impl GroupId {
    /// Binds the group to its founding event. Otherwise whoever gets the key
    /// of the creator could found it again at an earlier time and erase it.
    pub fn derive(creator: UserId, device: DeviceId, founded: Hlc, nonce: [u8; 16]) -> GroupId {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"aravan/group/v1\0");
        hasher.update(&creator.0);
        hasher.update(&device.0);
        hasher.update(&founded.ms.to_le_bytes());
        hasher.update(&founded.c.to_le_bytes());
        hasher.update(&nonce);
        GroupId(*hasher.finalize().as_bytes())
    }
}

/// The first 8 hex characters: enough for logs.
fn short_hex(bytes: &[u8; 32]) -> String {
    bytes[..4].iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_id_depends_on_everything_that_founds_the_group() {
        let (a, b) = (UserId([1; 32]), UserId([2; 32]));
        let (d, e) = (DeviceId([3; 32]), DeviceId([4; 32]));
        let at = |ms, c| Hlc { ms, c };
        let id = GroupId::derive(a, d, at(5, 0), [0; 16]);
        assert_eq!(id, GroupId::derive(a, d, at(5, 0), [0; 16]));
        for other in [
            GroupId::derive(b, d, at(5, 0), [0; 16]),
            GroupId::derive(a, e, at(5, 0), [0; 16]),
            GroupId::derive(a, d, at(4, 0), [0; 16]),
            GroupId::derive(a, d, at(5, 1), [0; 16]),
            GroupId::derive(a, d, at(5, 0), [1; 16]),
        ] {
            assert_ne!(id, other);
        }
    }

    #[test]
    fn debug_prints_first_8_hex_chars() {
        let mut bytes = [0xFF; 32];
        bytes[..4].copy_from_slice(&[0x01, 0x23, 0xAB, 0xCD]);
        assert_eq!(format!("{:?}", UserId(bytes)), "UserId(0123abcd)");
        assert_eq!(
            format!("{:?}", ChannelId(EventId(bytes))),
            "ChannelId(0123abcd)"
        );
    }
}
