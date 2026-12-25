//! One-time invites and the `aravan://join/` link that carries them.

use std::fmt;

use data_encoding::BASE64URL_NOPAD;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::hlc::Hlc;
use crate::ids::{DeviceId, GroupId, InviteId, UserId};
use crate::keys::{self, DOMAIN_INVITE, DOMAIN_PASS, DeviceKey, InviteKey, Signature};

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

/// An admin's permission for one person to join.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Invite {
    pub group: GroupId,
    pub admin: UserId,
    /// The device of the admin that signs the invite.
    pub device: DeviceId,
    pub issued: Hlc,
    pub expires_ms: u64,
    /// The other half of the secret in the link. Everyone sees the invite once
    /// it is used, but only those who have the link can use it.
    pub key: [u8; 32],
    /// Devices to connect to. Of several members: the admin may be offline.
    pub peers: Vec<DeviceId>,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SignedInvite {
    pub invite: Invite,
    pub sig: Signature,
}

/// Lets one person in. Made from the link by the one who comes in, so whoever
/// opens the door does not learn the secret and cannot let in someone else.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Pass {
    pub invite: SignedInvite,
    pub proof: Signature,
}

/// What the link holds.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ticket {
    pub invite: SignedInvite,
    pub secret: [u8; 32],
}

impl SignedInvite {
    /// Whether the device named in the invite signed it. Whether it belongs to
    /// an admin is decided against the state of the group.
    pub fn verify_sig(&self) -> bool {
        keys::verify_sig(
            &self.invite.device.0,
            DOMAIN_INVITE,
            &encode(&self.invite),
            &self.sig,
        )
    }

    /// Names the invite when it is used or revoked.
    pub fn id(&self) -> InviteId {
        InviteId(*blake3::hash(&encode(&self.invite)).as_bytes())
    }
}

impl Pass {
    /// Whether the invite is signed and was meant to be used for this person.
    pub fn is_for(&self, user: UserId) -> bool {
        let msg = pass_message(self.invite.id(), user);
        self.invite.verify_sig()
            && keys::verify_sig(&self.invite.invite.key, DOMAIN_PASS, &msg, &self.proof)
    }
}

impl Ticket {
    /// `secret` must be random: whoever knows it can join.
    pub fn new(
        admin: UserId,
        device: &DeviceKey,
        group: GroupId,
        issued: Hlc,
        peers: Vec<DeviceId>,
        secret: [u8; 32],
    ) -> Result<Ticket, InviteError> {
        if peers.len() > MAX_INVITE_PEERS {
            return Err(InviteError::TooManyPeers);
        }
        let invite = Invite {
            group,
            admin,
            device: device.id(),
            issued,
            expires_ms: issued.ms.saturating_add(INVITE_TTL_MS),
            key: InviteKey::from_seed(&secret).public(),
            peers,
        };
        let sig = device.sign(DOMAIN_INVITE, &encode(&invite));
        Ok(Ticket {
            invite: SignedInvite { invite, sig },
            secret,
        })
    }

    /// Uses the invite for this person.
    pub fn pass(&self, user: UserId) -> Pass {
        let invite = self.invite.clone();
        let msg = pass_message(invite.id(), user);
        Pass {
            invite,
            proof: InviteKey::from_seed(&self.secret).sign(DOMAIN_PASS, &msg),
        }
    }

    pub fn to_link(&self) -> String {
        to_link(LINK_PREFIX, self)
    }

    pub fn from_link(link: &str) -> Result<Ticket, InviteError> {
        let ticket: Ticket = from_link(LINK_PREFIX, link)?;
        if ticket.invite.invite.peers.len() > MAX_INVITE_PEERS {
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

fn pass_message(invite: InviteId, user: UserId) -> Vec<u8> {
    [invite.0, user.0].concat()
}

fn encode(invite: &Invite) -> Vec<u8> {
    postcard::to_stdvec(invite).expect("an invite always encodes")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DeviceKey;

    fn ticket() -> Ticket {
        Ticket::new(
            UserId([1; 32]),
            &DeviceKey::from_seed([1; 32]),
            GroupId([9; 32]),
            Hlc { ms: 1_000, c: 0 },
            vec![DeviceKey::from_seed([2; 32]).id()],
            [5; 32],
        )
        .unwrap()
    }

    fn peers(count: u8) -> Vec<DeviceId> {
        (0..count)
            .map(|i| DeviceKey::from_seed([i; 32]).id())
            .collect()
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
    fn invite_expires_after_7_days() {
        assert_eq!(ticket().invite.invite.expires_ms, 1_000 + 604_800_000);
    }

    #[test]
    fn forged_invite_fails_signature() {
        let mut t = ticket();
        assert!(t.invite.verify_sig());
        t.invite.invite.group = GroupId([0; 32]);
        assert!(!t.invite.verify_sig());
    }

    #[test]
    fn invite_id_depends_on_the_secret() {
        let other = Ticket::new(
            UserId([1; 32]),
            &DeviceKey::from_seed([1; 32]),
            GroupId([9; 32]),
            Hlc { ms: 1_000, c: 0 },
            peers(1),
            [6; 32],
        );
        assert_eq!(ticket().invite.id(), ticket().invite.id());
        assert_ne!(ticket().invite.id(), other.unwrap().invite.id());
    }

    #[test]
    fn pass_is_only_for_the_one_who_has_the_link() {
        let (guest, friend) = (UserId([3; 32]), UserId([4; 32]));
        let mut t = ticket();
        let pass = t.pass(guest);
        assert!(pass.is_for(guest));
        assert!(!pass.is_for(friend));
        let mut forged = pass.clone();
        forged.invite.invite.expires_ms += 1;
        assert!(!forged.is_for(guest));
        t.secret = [6; 32];
        assert!(!t.pass(guest).is_for(guest));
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
        let new = |count| {
            Ticket::new(
                UserId([1; 32]),
                &DeviceKey::from_seed([1; 32]),
                GroupId([9; 32]),
                Hlc::default(),
                peers(count),
                [5; 32],
            )
        };
        assert!(new(8).is_ok());
        assert_eq!(new(9).unwrap_err(), InviteError::TooManyPeers);
    }

    #[test]
    fn link_with_too_many_peers_is_rejected() {
        let mut t = ticket();
        t.invite.invite.peers = peers(9);
        assert_eq!(
            Ticket::from_link(&t.to_link()).unwrap_err(),
            InviteError::TooManyPeers
        );
    }
}
