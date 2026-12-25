//! One-time invites and the `aravan://join/` link that carries them.
//!
//! The invite itself is an event of the history, `invite.create`. So everyone
//! knows when it was made and by whom, and nobody can say so afterwards.

use std::fmt;

use data_encoding::BASE64URL_NOPAD;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::ids::{DeviceId, EventId, GroupId, UserId};
use crate::keys::{self, DOMAIN_PASS, InviteKey, Signature};

/// 7 days.
pub const INVITE_TTL_MS: u64 = 7 * 24 * 60 * 60 * 1000;
pub const MAX_INVITE_PEERS: usize = 8;

const LINK_PREFIX: &str = "aravan://join/";

#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
pub enum InviteError {
    #[error("this is not an ARAvan invite link")]
    Malformed,
    #[error("an invite lists more than {MAX_INVITE_PEERS} devices")]
    TooManyPeers,
}

/// Lets one person in through one device. Made from the link by the one who comes
/// in, so whoever opens the door does not learn the secret and cannot let in
/// someone else. And nobody can say with a copy of it that they have opened the
/// door earlier.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Pass {
    /// The event that has created the invite.
    pub invite: EventId,
    pub proof: Signature,
}

/// What the link holds.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ticket {
    pub group: GroupId,
    pub invite: EventId,
    pub secret: [u8; 32],
    /// Devices to connect to. Of several members: the admin may be offline.
    pub peers: Vec<DeviceId>,
}

/// What goes into `invite.create`. `secret` must be random: whoever knows it can
/// join.
pub fn invite_key(secret: &[u8; 32]) -> [u8; 32] {
    InviteKey::from_seed(secret).public()
}

impl Pass {
    /// Whether it was made for this person and this device of a member by someone
    /// who has the link. `key` is the one from `invite.create`.
    pub fn is_for(&self, user: UserId, door: DeviceId, key: &[u8; 32]) -> bool {
        let msg = pass_message(self.invite, user, door);
        keys::verify_sig(key, DOMAIN_PASS, &msg, &self.proof)
    }
}

impl Ticket {
    pub fn new(
        group: GroupId,
        invite: EventId,
        secret: [u8; 32],
        peers: Vec<DeviceId>,
    ) -> Result<Ticket, InviteError> {
        if peers.len() > MAX_INVITE_PEERS {
            return Err(InviteError::TooManyPeers);
        }
        Ok(Ticket {
            group,
            invite,
            secret,
            peers,
        })
    }

    /// Uses the invite for this person, who asks this device to let them in.
    pub fn pass(&self, user: UserId, door: DeviceId) -> Pass {
        let msg = pass_message(self.invite, user, door);
        Pass {
            invite: self.invite,
            proof: InviteKey::from_seed(&self.secret).sign(DOMAIN_PASS, &msg),
        }
    }

    pub fn to_link(&self) -> String {
        to_link(LINK_PREFIX, self)
    }

    pub fn from_link(link: &str) -> Result<Ticket, InviteError> {
        let ticket: Ticket = from_link(LINK_PREFIX, link)?;
        if ticket.peers.len() > MAX_INVITE_PEERS {
            return Err(InviteError::TooManyPeers);
        }
        Ok(ticket)
    }
}

impl fmt::Debug for Ticket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ticket")
            .field("invite", &self.invite)
            .finish_non_exhaustive()
    }
}

pub(crate) fn to_link(prefix: &str, value: &impl Serialize) -> String {
    let bytes = postcard::to_stdvec(value).expect("a link always encodes");
    format!("{prefix}{}", BASE64URL_NOPAD.encode(&bytes))
}

pub(crate) fn from_link<T: DeserializeOwned>(prefix: &str, link: &str) -> Result<T, InviteError> {
    let data = link.trim().strip_prefix(prefix);
    let bytes = data.and_then(|d| BASE64URL_NOPAD.decode(d.as_bytes()).ok());
    bytes
        .and_then(|b| postcard::from_bytes(&b).ok())
        .ok_or(InviteError::Malformed)
}

fn pass_message(invite: EventId, user: UserId, door: DeviceId) -> Vec<u8> {
    [invite.0, user.0, door.0].concat()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DeviceKey;

    fn peers(count: u8) -> Vec<DeviceId> {
        (0..count)
            .map(|i| DeviceKey::from_seed([i; 32]).id())
            .collect()
    }

    fn ticket() -> Ticket {
        Ticket::new(GroupId([9; 32]), EventId([1; 32]), [5; 32], peers(1)).unwrap()
    }

    #[test]
    fn invite_link_round_trips() {
        let t = ticket();
        let link = t.to_link();
        assert!(link.starts_with("aravan://join/"));
        assert_eq!(Ticket::from_link(&link).unwrap(), t);
    }

    #[test]
    fn spaces_around_a_pasted_link_are_ignored() {
        let t = ticket();
        assert_eq!(
            Ticket::from_link(&format!(" {}\r\n", t.to_link())).unwrap(),
            t
        );
    }

    #[test]
    fn pass_is_only_for_the_one_who_has_the_link() {
        let (guest, friend) = (UserId([3; 32]), UserId([4; 32]));
        let (door, other_door) = (DeviceId([7; 32]), DeviceId([8; 32]));
        let mut t = ticket();
        let key = invite_key(&t.secret);
        let pass = t.pass(guest, door);
        assert!(pass.is_for(guest, door, &key));
        assert!(!pass.is_for(friend, door, &key));
        assert!(!pass.is_for(guest, other_door, &key));
        let mut of_another_invite = pass.clone();
        of_another_invite.invite = EventId([2; 32]);
        assert!(!of_another_invite.is_for(guest, door, &key));
        t.secret = [6; 32];
        assert!(!t.pass(guest, door).is_for(guest, door, &key));
    }

    #[test]
    fn debug_does_not_leak_the_secret() {
        let shown = format!("{:?}", ticket());
        assert!(!shown.contains("5, 5, 5"), "{shown}");
    }

    #[test]
    fn bad_links_are_errors_not_panics() {
        assert!(Ticket::from_link("aravan://join/!!!").is_err());
        assert!(Ticket::from_link("https://example.com").is_err());
        assert!(Ticket::from_link("aravan://join/").is_err());
        let link = ticket().to_link();
        assert!(Ticket::from_link(&link[..link.len() - 8]).is_err());
    }

    #[test]
    fn too_many_peers_is_rejected() {
        let new = |count| Ticket::new(GroupId([9; 32]), EventId([1; 32]), [5; 32], peers(count));
        assert!(new(8).is_ok());
        assert_eq!(new(9).unwrap_err(), InviteError::TooManyPeers);
    }

    #[test]
    fn link_with_too_many_peers_is_rejected() {
        let mut t = ticket();
        t.peers = peers(9);
        assert_eq!(
            Ticket::from_link(&t.to_link()).unwrap_err(),
            InviteError::TooManyPeers
        );
    }
}
