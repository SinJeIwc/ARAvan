//! What events say: the typed bodies, their names and size limits.

use serde::{Deserialize, Serialize};

use crate::event::EVENT_SCHEMA_V;
use crate::ids::{BlobHash, DeviceId, EventId, UserId};
use crate::invite::SignedInvite;
use crate::keys::DeviceCert;

pub const MAX_TEXT_BYTES: usize = 16 * 1024;
/// Names of groups, channels and people.
pub const MAX_NAME_BYTES: usize = 128;
pub const MAX_FILE_NAME_BYTES: usize = 255;
pub const MAX_MIME_BYTES: usize = 128;
pub const MAX_EMOJI_BYTES: usize = 32;
pub const MAX_MENTIONS: usize = 50;
pub const MAX_ATTACHMENTS: usize = 10;

/// Names of the event types, in the order of the [`Body`] variants.
pub const KINDS: [&str; 18] = [
    "group.create",
    "device.add",
    "device.revoke",
    "member.add",
    "member.remove",
    "member.role",
    "member.suspend",
    "channel.create",
    "channel.rename",
    "channel.delete",
    "message.create",
    "message.edit",
    "message.delete",
    "reaction.add",
    "reaction.remove",
    "profile.update",
    "file.announce",
    "file.block",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
pub enum BodyError {
    #[error("the event body cannot be decoded")]
    Malformed,
    #[error("`{0}` is over its size limit")]
    Limit(&'static str),
    #[error("an event of an unknown type cannot be created")]
    NotEncodable,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Role {
    Member,
    Admin,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ChannelKind {
    Text,
    Voice,
}

/// Why a new member is let in.
#[allow(
    clippy::large_enum_variant,
    reason = "bodies are decoded one at a time, never kept in bulk"
)]
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Admission {
    ByAdmin,
    Invite {
        invite: SignedInvite,
        secret: [u8; 32],
    },
}

/// Variants go in the order of [`KINDS`]; the fields are the wire format.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Body {
    GroupCreate {
        nonce: [u8; 16],
        name: String,
        cert: DeviceCert,
    },
    DeviceAdd {
        cert: DeviceCert,
    },
    /// Events of the device after `last_valid_seq` do not count.
    DeviceRevoke {
        device: DeviceId,
        last_valid_seq: u64,
    },
    MemberAdd {
        user: UserId,
        via: Admission,
    },
    MemberRemove {
        user: UserId,
    },
    MemberRole {
        user: UserId,
        role: Role,
    },
    MemberSuspend {
        user: UserId,
        suspended: bool,
    },
    ChannelCreate {
        name: String,
        kind: ChannelKind,
    },
    ChannelRename {
        name: String,
    },
    ChannelDelete,
    MessageCreate {
        text: String,
        reply_to: Option<EventId>,
        mentions: Vec<UserId>,
        /// `file.announce` events.
        attachments: Vec<EventId>,
    },
    MessageEdit {
        target: EventId,
        text: String,
    },
    MessageDelete {
        target: EventId,
    },
    ReactionAdd {
        target: EventId,
        emoji: String,
    },
    ReactionRemove {
        target: EventId,
        emoji: String,
    },
    ProfileUpdate {
        name: String,
        avatar: Option<BlobHash>,
    },
    FileAnnounce {
        hash: BlobHash,
        name: String,
        size: u64,
        mime: String,
        preview: Option<BlobHash>,
    },
    FileBlock {
        hash: BlobHash,
    },
    /// Made by a newer version. Stored and passed on, but not shown.
    Unknown,
}

impl Body {
    /// The name of the type and the encoded fields.
    pub fn encode(&self) -> Result<(&'static str, Vec<u8>), BodyError> {
        self.check_limits()?;
        self.encode_unchecked()
    }

    fn encode_unchecked(&self) -> Result<(&'static str, Vec<u8>), BodyError> {
        let mut bytes = postcard::to_stdvec(self).expect("a body always encodes");
        // postcard puts the variant number first. The name replaces it.
        let kind = KINDS
            .get(usize::from(bytes.remove(0)))
            .ok_or(BodyError::NotEncodable)?;
        Ok((kind, bytes))
    }

    /// A type or schema version unknown to us is [`Body::Unknown`], not an error.
    pub fn decode(kind: &str, v: u16, bytes: &[u8]) -> Result<Body, BodyError> {
        let variant = KINDS.iter().position(|k| *k == kind);
        let (Some(variant), EVENT_SCHEMA_V) = (variant, v) else {
            return Ok(Body::Unknown);
        };
        let body: Body = postcard::from_bytes(&[&[variant as u8], bytes].concat())
            .map_err(|_| BodyError::Malformed)?;
        body.check_limits()?;
        Ok(body)
    }

    /// Whether the event changes who is in the group and what they may do.
    pub fn is_control(&self) -> bool {
        matches!(
            self,
            Body::GroupCreate { .. }
                | Body::DeviceAdd { .. }
                | Body::DeviceRevoke { .. }
                | Body::MemberAdd { .. }
                | Body::MemberRemove { .. }
                | Body::MemberRole { .. }
                | Body::MemberSuspend { .. }
        )
    }

    fn check_limits(&self) -> Result<(), BodyError> {
        match self {
            Body::GroupCreate { name, .. }
            | Body::ChannelCreate { name, .. }
            | Body::ChannelRename { name }
            | Body::ProfileUpdate { name, .. } => limit("name", name.len(), MAX_NAME_BYTES),
            Body::MessageCreate {
                text,
                mentions,
                attachments,
                ..
            } => {
                limit("text", text.len(), MAX_TEXT_BYTES)?;
                limit("mentions", mentions.len(), MAX_MENTIONS)?;
                limit("attachments", attachments.len(), MAX_ATTACHMENTS)
            }
            Body::MessageEdit { text, .. } => limit("text", text.len(), MAX_TEXT_BYTES),
            Body::ReactionAdd { emoji, .. } | Body::ReactionRemove { emoji, .. } => {
                limit("emoji", emoji.len(), MAX_EMOJI_BYTES)
            }
            Body::FileAnnounce { name, mime, .. } => {
                limit("name", name.len(), MAX_FILE_NAME_BYTES)?;
                limit("mime", mime.len(), MAX_MIME_BYTES)
            }
            Body::DeviceAdd { .. }
            | Body::DeviceRevoke { .. }
            | Body::MemberAdd { .. }
            | Body::MemberRemove { .. }
            | Body::MemberRole { .. }
            | Body::MemberSuspend { .. }
            | Body::ChannelDelete
            | Body::MessageDelete { .. }
            | Body::FileBlock { .. }
            | Body::Unknown => Ok(()),
        }
    }
}

/// Tells a control event apart even if its body cannot be decoded.
pub(crate) fn is_control_kind(kind: &str) -> bool {
    KINDS[..7].contains(&kind)
}

fn limit(field: &'static str, len: usize, max: usize) -> Result<(), BodyError> {
    if len > max {
        return Err(BodyError::Limit(field));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DeviceKey, EventId, GroupId, Hlc, Ticket, UserKey};

    /// One filled body of every kind, in the order of [`KINDS`].
    fn sample_bodies() -> Vec<Body> {
        let user = UserKey::from_seed([1; 32]);
        let device = DeviceKey::from_seed([2; 32]).id();
        let group = GroupId([9; 32]);
        let cert = user.certify(group, device);
        let ticket = Ticket::new(&user, group, Hlc { ms: 1, c: 2 }, vec![device], [5; 32]).unwrap();
        let (target, hash) = (EventId([3; 32]), BlobHash([4; 32]));
        vec![
            Body::GroupCreate {
                nonce: [7; 16],
                name: "Друзья".into(),
                cert: cert.clone(),
            },
            Body::DeviceAdd { cert },
            Body::DeviceRevoke {
                device,
                last_valid_seq: 300,
            },
            Body::MemberAdd {
                user: user.id(),
                via: Admission::Invite {
                    invite: ticket.invite,
                    secret: ticket.secret,
                },
            },
            Body::MemberRemove { user: user.id() },
            Body::MemberRole {
                user: user.id(),
                role: Role::Admin,
            },
            Body::MemberSuspend {
                user: user.id(),
                suspended: true,
            },
            Body::ChannelCreate {
                name: "игры".into(),
                kind: ChannelKind::Voice,
            },
            Body::ChannelRename {
                name: "кино".into(),
            },
            Body::ChannelDelete,
            Body::MessageCreate {
                text: "привет 👋".into(),
                reply_to: Some(target),
                mentions: vec![user.id()],
                attachments: vec![target],
            },
            Body::MessageEdit {
                target,
                text: "пока".into(),
            },
            Body::MessageDelete { target },
            Body::ReactionAdd {
                target,
                emoji: "🔥".into(),
            },
            Body::ReactionRemove {
                target,
                emoji: "🔥".into(),
            },
            Body::ProfileUpdate {
                name: "Аня".into(),
                avatar: Some(hash),
            },
            Body::FileAnnounce {
                hash,
                name: "кот.png".into(),
                size: 1 << 40,
                mime: "image/png".into(),
                preview: None,
            },
            Body::FileBlock { hash },
        ]
    }

    #[test]
    fn every_kind_round_trips() {
        let mut kinds = vec![];
        for body in sample_bodies() {
            let (kind, bytes) = body.encode().unwrap();
            assert_eq!(Body::decode(kind, EVENT_SCHEMA_V, &bytes).unwrap(), body);
            kinds.push(kind);
        }
        assert_eq!(kinds, KINDS);
    }

    #[test]
    fn kind_names_match_spec() {
        assert_eq!(
            KINDS,
            [
                "group.create",
                "device.add",
                "device.revoke",
                "member.add",
                "member.remove",
                "member.role",
                "member.suspend",
                "channel.create",
                "channel.rename",
                "channel.delete",
                "message.create",
                "message.edit",
                "message.delete",
                "reaction.add",
                "reaction.remove",
                "profile.update",
                "file.announce",
                "file.block"
            ]
        );
    }

    #[test]
    fn body_bytes_hold_only_the_fields() {
        let hash = BlobHash([4; 32]);
        let (kind, bytes) = Body::FileBlock { hash }.encode().unwrap();
        assert_eq!((kind, bytes), ("file.block", vec![4; 32]));
        assert_eq!(
            Body::ChannelDelete.encode().unwrap(),
            ("channel.delete", vec![])
        );
    }

    #[test]
    fn unknown_kind_or_newer_schema_is_unknown() {
        assert_eq!(
            Body::decode("poll.create", EVENT_SCHEMA_V, &[1, 2]).unwrap(),
            Body::Unknown
        );
        let (kind, bytes) = sample_bodies()[10].encode().unwrap();
        assert_eq!(
            Body::decode(kind, EVENT_SCHEMA_V + 1, &bytes).unwrap(),
            Body::Unknown
        );
        assert_eq!(Body::Unknown.encode().unwrap_err(), BodyError::NotEncodable);
    }

    #[test]
    fn truncated_body_is_malformed() {
        for body in sample_bodies() {
            let (kind, bytes) = body.encode().unwrap();
            if let Some((_, short)) = bytes.split_last() {
                assert_eq!(
                    Body::decode(kind, EVENT_SCHEMA_V, short).unwrap_err(),
                    BodyError::Malformed,
                    "{kind}"
                );
            }
        }
    }

    /// Bodies with one field exactly at its limit and the same field one over.
    fn at_and_over() -> Vec<(&'static str, Body, Body)> {
        let (target, hash) = (EventId([3; 32]), BlobHash([4; 32]));
        let cert = UserKey::from_seed([1; 32])
            .certify(GroupId([9; 32]), DeviceKey::from_seed([2; 32]).id());
        let pair = |field, limit: usize, make: &dyn Fn(usize) -> Body| {
            (field, make(limit), make(limit + 1))
        };
        let message = |text: usize, mentions: usize, attachments: usize| Body::MessageCreate {
            text: "a".repeat(text),
            reply_to: None,
            mentions: vec![UserId([1; 32]); mentions],
            attachments: vec![target; attachments],
        };
        let file = |name: usize, mime: usize| Body::FileAnnounce {
            hash,
            name: "a".repeat(name),
            size: 1,
            mime: "a".repeat(mime),
            preview: None,
        };
        vec![
            pair("name", MAX_NAME_BYTES, &|n| Body::GroupCreate {
                nonce: [0; 16],
                name: "a".repeat(n),
                cert: cert.clone(),
            }),
            pair("name", MAX_NAME_BYTES, &|n| Body::ChannelCreate {
                name: "a".repeat(n),
                kind: ChannelKind::Text,
            }),
            pair("name", MAX_NAME_BYTES, &|n| Body::ChannelRename {
                name: "a".repeat(n),
            }),
            pair("name", MAX_NAME_BYTES, &|n| Body::ProfileUpdate {
                name: "a".repeat(n),
                avatar: None,
            }),
            pair("text", MAX_TEXT_BYTES, &|n| message(n, 0, 0)),
            pair("mentions", MAX_MENTIONS, &|n| message(0, n, 0)),
            pair("attachments", MAX_ATTACHMENTS, &|n| message(0, 0, n)),
            pair("text", MAX_TEXT_BYTES, &|n| Body::MessageEdit {
                target,
                text: "a".repeat(n),
            }),
            pair("emoji", MAX_EMOJI_BYTES, &|n| Body::ReactionAdd {
                target,
                emoji: "a".repeat(n),
            }),
            pair("emoji", MAX_EMOJI_BYTES, &|n| Body::ReactionRemove {
                target,
                emoji: "a".repeat(n),
            }),
            pair("name", MAX_FILE_NAME_BYTES, &|n| file(n, 0)),
            pair("mime", MAX_MIME_BYTES, &|n| file(0, n)),
        ]
    }

    #[test]
    fn limits_are_enforced_when_encoding() {
        for (field, at, over) in at_and_over() {
            assert!(at.encode().is_ok(), "{at:?}");
            assert_eq!(over.encode().unwrap_err(), BodyError::Limit(field));
        }
        let file = Body::FileAnnounce {
            hash: BlobHash([0; 32]),
            name: "я".repeat(200),
            size: 1,
            mime: "x/y".into(),
            preview: None,
        };
        assert_eq!(file.encode().unwrap_err(), BodyError::Limit("name"));
    }

    #[test]
    fn limits_are_enforced_when_decoding() {
        for (field, at, over) in at_and_over() {
            let (kind, bytes) = at.encode_unchecked().unwrap();
            assert_eq!(Body::decode(kind, EVENT_SCHEMA_V, &bytes).unwrap(), at);
            let (kind, bytes) = over.encode_unchecked().unwrap();
            assert_eq!(
                Body::decode(kind, EVENT_SCHEMA_V, &bytes).unwrap_err(),
                BodyError::Limit(field)
            );
        }
    }

    #[test]
    fn control_kinds_are_flagged() {
        for body in sample_bodies() {
            let (kind, _) = body.encode().unwrap();
            let control = ["group.", "device.", "member."]
                .iter()
                .any(|p| kind.starts_with(p));
            assert_eq!(body.is_control(), control, "{kind}");
            assert_eq!(is_control_kind(kind), control, "{kind}");
        }
        assert!(!Body::Unknown.is_control());
    }
}
