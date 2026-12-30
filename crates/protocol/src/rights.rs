//! What a role allows.

use serde::{Deserialize, Serialize};

/// Something that not everybody may do. The number is the bit in [`Rights`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Right {
    /// Create and change channels and rooms.
    MakePlaces,
    /// Delete them, and everything written there with them.
    DropPlaces,
    /// Create links and cancel one's own.
    Invite,
    /// Delete what others have written.
    Clean,
    BlockFiles,
    /// Create and change events in the stories.
    MakeStories,
    /// Suspend and remove people and give them roles. Only admins may do that,
    /// so it means nothing in a role.
    Judge,
    /// Call the group something else.
    NameGroup,
}

/// A set of them. Those of a newer version that we do not know stay as they are.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Rights(u32);

impl Rights {
    pub const NONE: Rights = Rights(0);
    pub const ALL: Rights = Rights(u32::MAX);
    /// What everybody could do before there were roles.
    pub const OF_EVERYONE: Rights = Rights::of(&[Right::MakePlaces, Right::MakeStories]);

    pub const fn of(rights: &[Right]) -> Rights {
        let (mut set, mut n) = (0, 0);
        while n < rights.len() {
            set |= 1 << rights[n] as u32;
            n += 1;
        }
        Rights(set)
    }

    pub fn has(self, right: Right) -> bool {
        self.0 & Rights::of(&[right]).0 != 0
    }

    pub fn with(self, right: Right, on: bool) -> Rights {
        let right = Rights::of(&[right]);
        match on {
            true => self.and(right),
            false => self.without(right),
        }
    }

    /// Everything that one or the other allows.
    pub fn and(self, other: Rights) -> Rights {
        Rights(self.0 | other.0)
    }

    pub fn without(self, other: Rights) -> Rights {
        Rights(self.0 & !other.0)
    }
}

/// How a role looks and what it allows.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct RoleCard {
    pub name: String,
    /// The numbers are in docs/protocol; one that a program does not know is as
    /// good as zero.
    pub colour: u8,
    pub rights: Rights,
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERY: [Right; 8] = [
        Right::MakePlaces,
        Right::DropPlaces,
        Right::Invite,
        Right::Clean,
        Right::BlockFiles,
        Right::MakeStories,
        Right::Judge,
        Right::NameGroup,
    ];

    #[test]
    fn every_right_is_on_its_own() {
        for right in EVERY {
            let only = Rights::of(&[right]);
            let others = Rights::ALL.with(right, false);
            for other in EVERY {
                assert_eq!(only.has(other), other == right);
                assert_eq!(others.has(other), other != right);
            }
            assert_eq!(others.with(right, true), Rights::ALL);
            assert_eq!(others.and(only), Rights::ALL);
            assert_eq!(Rights::ALL.without(only), others);
            assert!(!Rights::NONE.has(right));
        }
    }

    /// The program of a friend may be newer and know more of them.
    #[test]
    fn rights_of_a_newer_version_stay() {
        let newer = Rights(1 << 20);
        let changed = newer.with(Right::Clean, true).with(Right::Invite, false);
        assert_eq!(changed, newer.and(Rights::of(&[Right::Clean])));
        let bytes = postcard::to_stdvec(&changed).unwrap();
        assert_eq!(postcard::from_bytes::<Rights>(&bytes).unwrap(), changed);
    }
}
