//! Identifiers. All of them are 32 bytes: a public key or a BLAKE3 hash.

use std::fmt;

use serde::{Deserialize, Serialize};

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

impl GroupId {
    /// Binds the group to its creator, so nobody else can claim its genesis.
    pub fn derive(creator: UserId, nonce: [u8; 16]) -> GroupId {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"aravan/group/v1\0");
        hasher.update(&creator.0);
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
    use crate::keys::UserKey;

    #[test]
    fn group_id_depends_on_creator_and_nonce() {
        let (a, b) = (
            UserKey::from_seed([1; 32]).id(),
            UserKey::from_seed([2; 32]).id(),
        );
        assert_eq!(GroupId::derive(a, [0; 16]), GroupId::derive(a, [0; 16]));
        assert_ne!(GroupId::derive(a, [0; 16]), GroupId::derive(b, [0; 16]));
        assert_ne!(GroupId::derive(a, [0; 16]), GroupId::derive(a, [1; 16]));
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
