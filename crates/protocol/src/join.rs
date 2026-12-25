//! How a device that is not in the group yet asks to be let in.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::ids::{DeviceId, GroupId};
use crate::invite::{InviteError, MAX_INVITE_PEERS, Pass, from_link, to_link};
use crate::keys::DeviceCert;
use crate::sync::SyncError;
use crate::version::ProtocolVersion;

pub const MAX_JOIN_MSG_BYTES: usize = 4096;

const LINK_PREFIX: &str = "aravan://device/";

/// Tells a new device of a member where the group is. There is no secret in
/// it: the way in is the certificate made with the key of the member.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct DeviceLink {
    pub group: GroupId,
    pub peers: Vec<DeviceId>,
}

/// `version` comes first in every protocol version, like in `Hello`.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[allow(
    clippy::large_enum_variant,
    reason = "one request per connection, never kept"
)]
pub enum JoinRequest {
    /// A new person with an invite.
    Invite {
        version: ProtocolVersion,
        now_ms: u64,
        pass: Pass,
        cert: DeviceCert,
    },
    /// A new device of a member.
    Device {
        version: ProtocolVersion,
        now_ms: u64,
        cert: DeviceCert,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum JoinReply {
    /// Synchronization follows on the same stream, beginning with `Hello`.
    Welcome { now_ms: u64 },
    Refused {
        reason: JoinRefusal,
        version: ProtocolVersion,
        now_ms: u64,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, thiserror::Error)]
pub enum JoinRefusal {
    #[error("the protocol versions are not compatible")]
    Incompatible,
    #[error("the link is for another group")]
    WrongGroup,
    #[error("the device certificate is not valid")]
    BadCertificate,
    #[error("the invite is not valid")]
    BadInvite,
    #[error("the invite has expired")]
    InviteExpired,
    #[error("the invite is already used")]
    InviteUsed,
    #[error("not a member of the group")]
    NotMember,
    #[error("the invite was revoked")]
    InviteRevoked,
}

impl DeviceLink {
    pub fn to_link(&self) -> String {
        to_link(LINK_PREFIX, self)
    }

    pub fn from_link(link: &str) -> Result<DeviceLink, InviteError> {
        let link: DeviceLink = from_link(LINK_PREFIX, link)?;
        if link.peers.len() > MAX_INVITE_PEERS {
            return Err(InviteError::TooManyPeers);
        }
        Ok(link)
    }
}

impl JoinRequest {
    pub fn encode(&self) -> Vec<u8> {
        encode(self)
    }

    pub fn decode(bytes: &[u8]) -> Result<JoinRequest, SyncError> {
        decode(bytes)
    }
}

impl JoinReply {
    pub fn encode(&self) -> Vec<u8> {
        encode(self)
    }

    pub fn decode(bytes: &[u8]) -> Result<JoinReply, SyncError> {
        decode(bytes)
    }
}

fn encode(msg: &impl Serialize) -> Vec<u8> {
    postcard::to_stdvec(msg).expect("a join message always encodes")
}

fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, SyncError> {
    if bytes.len() > MAX_JOIN_MSG_BYTES {
        return Err(SyncError::TooLarge);
    }
    postcard::from_bytes(bytes).map_err(|_| SyncError::Malformed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DeviceKey, Hlc, PROTOCOL_VERSION, Ticket, UserId, UserKey};

    fn cert() -> DeviceCert {
        let device = DeviceKey::from_seed([2; 32]).id();
        UserKey::from_seed([1; 32]).certify(GroupId([9; 32]), device)
    }

    fn ticket() -> Ticket {
        let (admin, device) = (UserId([3; 32]), DeviceKey::from_seed([4; 32]));
        let peers = (0..8).map(|i| DeviceKey::from_seed([i; 32]).id()).collect();
        Ticket::new(
            admin,
            &device,
            GroupId([9; 32]),
            Hlc::default(),
            peers,
            [5; 32],
        )
        .unwrap()
    }

    fn requests() -> [JoinRequest; 2] {
        let (version, now_ms) = (PROTOCOL_VERSION, u64::MAX);
        [
            JoinRequest::Invite {
                version,
                now_ms,
                pass: ticket().pass(cert().user),
                cert: cert(),
            },
            JoinRequest::Device {
                version,
                now_ms,
                cert: cert(),
            },
        ]
    }

    #[test]
    fn join_messages_round_trip() {
        for request in requests() {
            let bytes = request.encode();
            assert!(bytes.len() <= MAX_JOIN_MSG_BYTES);
            assert_eq!(JoinRequest::decode(&bytes).unwrap(), request);
        }
        let now_ms = 1_800_000_000_000;
        let mut replies = vec![JoinReply::Welcome { now_ms }];
        for reason in [
            JoinRefusal::Incompatible,
            JoinRefusal::WrongGroup,
            JoinRefusal::BadCertificate,
            JoinRefusal::BadInvite,
            JoinRefusal::InviteExpired,
            JoinRefusal::InviteUsed,
            JoinRefusal::NotMember,
        ] {
            let version = PROTOCOL_VERSION;
            replies.push(JoinReply::Refused {
                reason,
                version,
                now_ms,
            });
        }
        for reply in replies {
            assert_eq!(JoinReply::decode(&reply.encode()).unwrap(), reply);
        }
    }

    #[test]
    fn oversized_join_message_is_rejected() {
        let big = vec![0; MAX_JOIN_MSG_BYTES + 1];
        assert_eq!(JoinRequest::decode(&big).unwrap_err(), SyncError::TooLarge);
        assert_eq!(JoinReply::decode(&big).unwrap_err(), SyncError::TooLarge);
    }

    #[test]
    fn garbage_join_bytes_do_not_panic() {
        for len in 0..300 {
            for byte in [0, 1, 0xCD] {
                let _ = JoinRequest::decode(&vec![byte; len]);
                let _ = JoinReply::decode(&vec![byte; len]);
            }
        }
    }

    #[test]
    fn device_link_round_trips_and_differs_from_invite() {
        let link = DeviceLink {
            group: GroupId([9; 32]),
            peers: ticket().invite.invite.peers,
        };
        let text = link.to_link();
        assert!(text.starts_with("aravan://device/"));
        assert_eq!(DeviceLink::from_link(&format!(" {text}\n")).unwrap(), link);
        assert_eq!(Ticket::from_link(&text), Err(InviteError::Malformed));
        assert_eq!(
            DeviceLink::from_link(&ticket().to_link()),
            Err(InviteError::Malformed)
        );
        let crowded = DeviceLink {
            peers: vec![DeviceId([1; 32]); MAX_INVITE_PEERS + 1],
            ..link
        };
        assert_eq!(
            DeviceLink::from_link(&crowded.to_link()),
            Err(InviteError::TooManyPeers)
        );
    }
}
