//! What events say: the typed bodies, their names and size limits.

use serde::{Deserialize, Serialize};

use crate::event::{EVENT_SCHEMA_V, EventContent};
use crate::hlc::Hlc;
use crate::ids::{BlobHash, DeviceId, EventId, GroupId, RoleId, UserId};
use crate::invite::Pass;
use crate::keys::{DOMAIN_OWNER, DeviceCert, Signature, UserKey, verify_sig};
use crate::rights::RoleCard;
use crate::stories::{Cover, MAX_STORY_SIGNS, StoryCard, Taken};
use crate::timeline::MAX_DEVICES;

pub const MAX_TEXT_BYTES: usize = 16 * 1024;
/// Names of groups, channels and people.
pub const MAX_NAME_BYTES: usize = 128;
pub const MAX_FILE_NAME_BYTES: usize = 255;
pub const MAX_MIME_BYTES: usize = 128;
pub const MAX_EMOJI_BYTES: usize = 32;
/// Signs and not bytes, so that it is the same for every alphabet.
pub const MAX_STATUS_SIGNS: usize = 40;
pub const MAX_ROLE_SIGNS: usize = 32;
pub const MAX_MENTIONS: usize = 50;
pub const MAX_ATTACHMENTS: usize = 10;
/// Invites closed by one event. Whoever has more to close writes several.
pub const MAX_CLOSINGS: usize = 128;
/// Avatars are sent whole and kept by everyone, so they have to be small.
pub const MAX_AVATAR_BYTES: usize = 256 * 1024;

/// Names of the event types, in the order of the [`Body`] variants.
pub const KINDS: [&str; 37] = [
    "group.create",
    "device.add",
    "device.revoke",
    "member.add",
    "member.remove",
    "member.role",
    "member.suspend",
    "invite.create",
    "invite.seen",
    "invite.close",
    "channel.create",
    "channel.rename",
    "channel.delete",
    "message.create",
    "message.edit",
    "message.delete",
    "reaction.add",
    "reaction.remove",
    "profile.update",
    "file.block",
    "profile.look",
    "role.create",
    "role.edit",
    "role.delete",
    "member.seen",
    "channel.look",
    "profile.device",
    "story.create",
    "story.edit",
    "story.delete",
    "photo.add",
    "photo.edit",
    "photo.delete",
    "story.cover",
    "group.rename",
    "message.pin",
    "message.unpin",
];

/// Random bytes in front of the fields. When a text is erased, its hash stays,
/// and without them a short text could be found by trying.
pub const SALT_BYTES: usize = 16;

/// A body the way it goes into an event.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Sealed {
    pub kind: &'static str,
    /// What an edit, a deletion or a reaction is about. It is not a part of
    /// `bytes`, because it has to stay when they are erased.
    pub target: Option<EventId>,
    pub bytes: Vec<u8>,
}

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
    /// One that the group has made for itself. If it is deleted or unknown, that is
    /// as good as `Member`.
    Own(RoleId),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ChannelKind {
    Text,
    Voice,
    /// The album of the group. Only the one that was created first counts.
    Stories,
}

/// Why a new member is let in.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Admission {
    ByAdmin,
    Invite(Pass),
}

/// A file that comes with a message.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Attachment {
    pub hash: BlobHash,
    pub name: String,
    pub size: u64,
    pub mime: String,
    /// A small picture, made by the sender.
    pub preview: Option<BlobHash>,
    /// Width and height of a picture or a video, so that the messages around
    /// it do not jump when it loads.
    pub pixels: Option<(u32, u32)>,
}

/// Invites, and the `member.add` that has let someone in with each of them, or
/// `None` if nobody has come in.
pub type Closings = Vec<(EventId, Option<EventId>)>;

/// What an admin knew about a person when they decided about them. Whatever is
/// not here comes after the decision, even if its time says otherwise.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Seen {
    /// The last event of every device.
    pub devices: Vec<(DeviceId, u64)>,
}

/// How a person wants to be seen by the others. The numbers are in docs/protocol;
/// one that a program does not know is as good as zero.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Look {
    /// Around the picture.
    pub frame: u16,
    /// Red, green and blue.
    pub colours: [[u8; 3]; 2],
    /// The colours run over the name.
    pub shines: bool,
    /// What the others see when this person enters a voice room.
    pub entrance: u16,
    pub status: String,
}

/// How a channel looks to everyone. The numbers are in docs/protocol; zero is as
/// usual, and so is one that a program does not know.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct ChannelLook {
    pub icon: u8,
    pub colour: u8,
    /// Outside the window while the channel is open.
    pub place: u8,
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
    /// What this person has written on the device after `last_valid_seq` does not
    /// count.
    DeviceRevoke {
        user: UserId,
        device: DeviceId,
        last_valid_seq: u64,
        /// See [`Body::sign_by_owner`]. An admin revokes the device of someone
        /// else without it.
        owner_sig: Option<Signature>,
    },
    MemberAdd {
        user: UserId,
        via: Admission,
    },
    MemberRemove {
        user: UserId,
        seen: Seen,
        /// Needed to leave: see [`Body::sign_by_owner`].
        owner_sig: Option<Signature>,
    },
    MemberRole {
        user: UserId,
        role: Role,
        seen: Seen,
        /// Needed to stop being an admin oneself.
        owner_sig: Option<Signature>,
    },
    MemberSuspend {
        user: UserId,
        suspended: bool,
        seen: Seen,
    },
    /// Lets one person in. The invite is named by this event.
    InviteCreate {
        /// The other half of the secret in the link. Everyone sees it, but only
        /// those who have the link can use the invite.
        key: [u8; 32],
        expires_ms: u64,
    },
    /// The program of an admin has seen who has come in with these invites, or that
    /// nobody has. From then on they are of no use to anyone else, whatever time is
    /// on the event that lets them in. If admins have seen different things, the
    /// first is right.
    InviteSeen {
        invites: Closings,
    },
    /// An admin decides who comes in with these invites, whatever anyone has seen.
    /// The most senior one is right, and what they have said last.
    InviteClose {
        invites: Closings,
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
        attachments: Vec<Attachment>,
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
    FileBlock {
        hash: BlobHash,
    },
    ProfileLook(Look),
    RoleCreate(RoleCard),
    RoleEdit {
        /// `None` is what everyone may do. It has neither a name nor a colour.
        role: Option<RoleId>,
        card: RoleCard,
    },
    RoleDelete {
        role: RoleId,
    },
    /// What the admin has seen of this person so far. Written after taking a right
    /// away: whatever turns up later was not written before that.
    MemberSeen {
        user: UserId,
        seen: Seen,
    },
    ChannelLook(ChannelLook),
    /// What the person sees in the list of their computers. It is about the one
    /// that writes it.
    ProfileDevice {
        name: String,
    },
    /// An event in the album: a trip or a birthday.
    StoryCreate(StoryCard),
    StoryEdit {
        target: EventId,
        card: StoryCard,
    },
    /// Its photos stay in the album.
    StoryDelete {
        target: EventId,
    },
    /// There is one of these for each photo, so that a batch that was cut short
    /// has lost nothing of what has already gone.
    PhotoAdd {
        /// `None` is the album itself, without any event.
        story: Option<EventId>,
        file: Attachment,
        taken: Taken,
        /// How long a video is.
        seconds: Option<u32>,
    },
    PhotoEdit {
        target: EventId,
        story: Option<EventId>,
        taken: Taken,
    },
    PhotoDelete {
        target: EventId,
    },
    /// The last one counts. `None` gives the usual cover back.
    StoryCover {
        target: EventId,
        cover: Option<Cover>,
    },
    GroupRename {
        name: String,
    },
    /// Holds this message at the top of its channel for everybody. The last
    /// event about a message counts, so pinning it twice changes nothing.
    MessagePin {
        target: EventId,
    },
    /// Whether anything was pinned or not.
    MessageUnpin {
        target: EventId,
    },
    /// The text was deleted and is gone.
    Erased,
    /// Made by a newer version. Stored and passed on, but not shown.
    Unknown,
}

impl Body {
    /// `salt` has to be random.
    pub fn seal(&self, salt: [u8; SALT_BYTES]) -> Result<Sealed, BodyError> {
        self.check_limits()?;
        self.seal_unchecked(salt)
    }

    fn seal_unchecked(&self, salt: [u8; SALT_BYTES]) -> Result<Sealed, BodyError> {
        let encoded = postcard::to_stdvec(self).expect("a body always encodes");
        // postcard puts the variant number first. The name replaces it.
        let (variant, mut fields) = encoded.split_first().expect("a variant number");
        let kind = *KINDS
            .get(usize::from(*variant))
            .ok_or(BodyError::NotEncodable)?;
        let mut target = None;
        if has_target(kind) {
            let (id, rest) = fields.split_first_chunk().expect("the target comes first");
            (target, fields) = (Some(EventId(*id)), rest);
        }
        let bytes = [&salt[..], fields].concat();
        Ok(Sealed {
            kind,
            target,
            bytes,
        })
    }

    /// `bytes` is `None` if the body was erased. A type or schema version
    /// unknown to us is [`Body::Unknown`], not an error.
    pub fn open(
        kind: &str,
        v: u16,
        target: Option<EventId>,
        bytes: Option<&[u8]>,
    ) -> Result<Body, BodyError> {
        let variant = KINDS.iter().position(|k| *k == kind);
        let (Some(variant), EVENT_SCHEMA_V) = (variant, v) else {
            return Ok(Body::Unknown);
        };
        if target.is_some() != has_target(kind) {
            return Err(BodyError::Malformed);
        }
        let Some(bytes) = bytes else {
            return Ok(Body::Erased);
        };
        let fields = bytes.get(SALT_BYTES..).ok_or(BodyError::Malformed)?;
        let target = target.map(|id| id.0);
        let target = target.as_ref().map_or(&[][..], |id| &id[..]);
        let body: Body = postcard::from_bytes(&[&[variant as u8], target, fields].concat())
            .map_err(|_| BodyError::Malformed)?;
        body.check_limits()?;
        Ok(body)
    }

    /// Signs a decision about oneself with the key of the person. A thief who has
    /// a computer of theirs does not have that key. The signature covers the
    /// whole decision and holds only for one device at one moment, so nobody can
    /// use it again in another event.
    pub fn sign_by_owner(
        mut self,
        owner: &UserKey,
        group: GroupId,
        device: DeviceId,
        at: Hlc,
    ) -> Body {
        let msg = self.owner_message(group, owner.id(), device, at);
        if let Some(sig) = self.owner_sig() {
            *sig = Some(owner.sign(DOMAIN_OWNER, &msg));
        }
        self
    }

    pub fn is_signed_by_owner(&self, content: &EventContent) -> bool {
        let EventContent {
            group,
            author,
            device,
            hlc,
            ..
        } = *content;
        let msg = self.owner_message(group, author, device, hlc);
        let sig = self.clone().owner_sig().and_then(|sig| *sig);
        sig.is_some_and(|sig| verify_sig(&author.0, DOMAIN_OWNER, &msg, &sig))
    }

    fn owner_sig(&mut self) -> Option<&mut Option<Signature>> {
        match self {
            Body::DeviceRevoke { owner_sig, .. }
            | Body::MemberRemove { owner_sig, .. }
            | Body::MemberRole { owner_sig, .. } => Some(owner_sig),
            _ => None,
        }
    }

    fn owner_message(&self, group: GroupId, user: UserId, device: DeviceId, at: Hlc) -> Vec<u8> {
        let mut unsigned = self.clone();
        if let Some(sig) = unsigned.owner_sig() {
            *sig = None;
        }
        let mut msg = [group.0, user.0, device.0].concat();
        msg.extend(at.ms.to_le_bytes());
        msg.extend(at.c.to_le_bytes());
        msg.extend(postcard::to_stdvec(&unsigned).expect("a body always encodes"));
        msg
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
                | Body::InviteCreate { .. }
                | Body::InviteSeen { .. }
                | Body::InviteClose { .. }
                | Body::RoleCreate(_)
                | Body::RoleEdit { .. }
                | Body::RoleDelete { .. }
                | Body::MemberSeen { .. }
        )
    }

    fn check_limits(&self) -> Result<(), BodyError> {
        match self {
            Body::GroupCreate { name, .. }
            | Body::GroupRename { name }
            | Body::ChannelCreate { name, .. }
            | Body::ChannelRename { name }
            | Body::ProfileDevice { name }
            | Body::ProfileUpdate { name, .. } => limit("name", name.len(), MAX_NAME_BYTES),
            Body::MessageCreate {
                text,
                mentions,
                attachments,
                ..
            } => {
                limit("text", text.len(), MAX_TEXT_BYTES)?;
                limit("mentions", mentions.len(), MAX_MENTIONS)?;
                limit("attachments", attachments.len(), MAX_ATTACHMENTS)?;
                attachments.iter().try_for_each(check_file)
            }
            Body::StoryCreate(card) | Body::StoryEdit { card, .. } => {
                limit("name", card.name.chars().count(), MAX_STORY_SIGNS)?;
                real("day", card.has_real_day())
            }
            Body::PhotoAdd { file, taken, .. } => {
                check_file(file)?;
                real("taken", taken.is_real())
            }
            Body::PhotoEdit { taken, .. } => real("taken", taken.is_real()),
            Body::MessageEdit { text, .. } => limit("text", text.len(), MAX_TEXT_BYTES),
            Body::ReactionAdd { emoji, .. } | Body::ReactionRemove { emoji, .. } => {
                limit("emoji", emoji.len(), MAX_EMOJI_BYTES)
            }
            Body::ProfileLook(look) => {
                limit("status", look.status.chars().count(), MAX_STATUS_SIGNS)
            }
            Body::RoleCreate(card) | Body::RoleEdit { card, .. } => {
                limit("name", card.name.chars().count(), MAX_ROLE_SIGNS)
            }
            Body::MemberRemove { seen, .. }
            | Body::MemberRole { seen, .. }
            | Body::MemberSeen { seen, .. }
            | Body::MemberSuspend { seen, .. } => limit("devices", seen.devices.len(), MAX_DEVICES),
            Body::InviteSeen { invites } | Body::InviteClose { invites } => {
                limit("invites", invites.len(), MAX_CLOSINGS)
            }
            Body::DeviceAdd { .. }
            | Body::DeviceRevoke { .. }
            | Body::MemberAdd { .. }
            | Body::InviteCreate { .. }
            | Body::ChannelDelete
            | Body::ChannelLook(_)
            | Body::MessageDelete { .. }
            | Body::MessagePin { .. }
            | Body::MessageUnpin { .. }
            | Body::StoryDelete { .. }
            | Body::StoryCover { .. }
            | Body::PhotoDelete { .. }
            | Body::FileBlock { .. }
            | Body::RoleDelete { .. }
            | Body::Erased
            | Body::Unknown => Ok(()),
        }
    }
}

/// Tells a control event apart even if its body cannot be decoded.
pub fn is_control_kind(kind: &str) -> bool {
    KINDS[..10].contains(&kind) || KINDS[21..25].contains(&kind)
}

fn has_target(kind: &str) -> bool {
    matches!(
        kind,
        "message.edit"
            | "message.delete"
            | "message.pin"
            | "message.unpin"
            | "reaction.add"
            | "reaction.remove"
            | "story.edit"
            | "story.delete"
            | "photo.edit"
            | "photo.delete"
            | "story.cover"
    )
}

/// Whether an event may lose its body. Without the others nobody could tell
/// who is in the group or what was deleted.
pub fn is_erasable(kind: &str) -> bool {
    // An older program lets a kind that it does not know pass without a body.
    // If we did not, the logs with such an event could not be taken from it.
    let is_newer = matches!(
        kind,
        "story.cover" | "group.rename" | "message.pin" | "message.unpin"
    ) || !KINDS.contains(&kind);
    matches!(kind, "message.create" | "message.edit" | "photo.add") || is_newer
}

fn check_file(file: &Attachment) -> Result<(), BodyError> {
    limit("name", file.name.len(), MAX_FILE_NAME_BYTES)?;
    limit("mime", file.mime.len(), MAX_MIME_BYTES)
}

fn real(field: &'static str, is_real: bool) -> Result<(), BodyError> {
    is_real.then_some(()).ok_or(BodyError::Limit(field))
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
    use crate::DeviceKey;
    use crate::testkit::{Actor, sample_bodies};

    const SALT: [u8; SALT_BYTES] = [9; SALT_BYTES];

    fn open(sealed: &Sealed) -> Result<Body, BodyError> {
        let Sealed {
            kind,
            target,
            bytes,
        } = sealed;
        Body::open(kind, EVENT_SCHEMA_V, *target, Some(bytes))
    }

    #[test]
    fn every_kind_round_trips() {
        let mut kinds = vec![];
        for body in sample_bodies() {
            let sealed = body.seal(SALT).unwrap();
            assert_eq!(open(&sealed).unwrap(), body);
            assert_eq!(sealed.bytes[..SALT_BYTES], SALT);
            kinds.push(sealed.kind);
        }
        assert_eq!(kinds, KINDS);
    }

    /// Whatever is needed to judge an event has to be there without its body.
    #[test]
    fn target_is_not_in_the_body() {
        for body in sample_bodies() {
            let sealed = body.seal(SALT).unwrap();
            let expected = match body {
                Body::MessageEdit { target, .. }
                | Body::MessageDelete { target }
                | Body::ReactionAdd { target, .. }
                | Body::ReactionRemove { target, .. }
                | Body::StoryEdit { target, .. }
                | Body::StoryDelete { target }
                | Body::PhotoEdit { target, .. }
                | Body::PhotoDelete { target }
                | Body::StoryCover { target, .. }
                | Body::MessagePin { target }
                | Body::MessageUnpin { target } => Some(target),
                _ => None,
            };
            assert_eq!(sealed.target, expected, "{}", sealed.kind);
            let other = match expected {
                Some(_) => None,
                None => Some(EventId([3; 32])),
            };
            let wrong = Body::open(sealed.kind, EVENT_SCHEMA_V, other, Some(&sealed.bytes));
            assert_eq!(wrong.unwrap_err(), BodyError::Malformed, "{}", sealed.kind);
            let erased = Body::open(sealed.kind, EVENT_SCHEMA_V, expected, None);
            assert_eq!(erased.unwrap(), Body::Erased);
        }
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
                "invite.create",
                "invite.seen",
                "invite.close",
                "channel.create",
                "channel.rename",
                "channel.delete",
                "message.create",
                "message.edit",
                "message.delete",
                "reaction.add",
                "reaction.remove",
                "profile.update",
                "file.block",
                "profile.look",
                "role.create",
                "role.edit",
                "role.delete",
                "member.seen",
                "channel.look",
                "profile.device",
                "story.create",
                "story.edit",
                "story.delete",
                "photo.add",
                "photo.edit",
                "photo.delete",
                "story.cover",
                "group.rename",
                "message.pin",
                "message.unpin",
            ]
        );
    }

    #[test]
    fn body_bytes_hold_only_the_salt_and_the_fields() {
        let hash = BlobHash([4; 32]);
        let sealed = Body::FileBlock { hash }.seal(SALT).unwrap();
        assert_eq!(sealed.kind, "file.block");
        assert_eq!(sealed.bytes, [&SALT[..], &hash.0].concat());
        assert_eq!(Body::ChannelDelete.seal(SALT).unwrap().bytes, SALT);
    }

    #[test]
    fn unknown_kind_or_newer_schema_is_unknown() {
        let sealed = sample_bodies()[13].seal(SALT).unwrap();
        for bytes in [Some(&sealed.bytes[..]), None] {
            let kind = Body::open("poll.create", EVENT_SCHEMA_V, None, bytes);
            assert_eq!(kind.unwrap(), Body::Unknown);
            let newer = Body::open(sealed.kind, EVENT_SCHEMA_V + 1, None, bytes);
            assert_eq!(newer.unwrap(), Body::Unknown);
        }
        for body in [Body::Unknown, Body::Erased] {
            assert_eq!(body.seal(SALT).unwrap_err(), BodyError::NotEncodable);
        }
    }

    #[test]
    fn truncated_body_is_malformed() {
        for body in sample_bodies() {
            let mut sealed = body.seal(SALT).unwrap();
            sealed.bytes.pop();
            assert_eq!(open(&sealed).unwrap_err(), BodyError::Malformed, "{body:?}");
        }
    }

    /// Bodies with one field exactly at its limit and the same field one over.
    fn at_and_over() -> Vec<(&'static str, Body, Body)> {
        let target = EventId([3; 32]);
        let cert = UserKey::from_seed([1; 32])
            .certify(GroupId([9; 32]), DeviceKey::from_seed([2; 32]).id());
        let pair = |field, limit: usize, make: &dyn Fn(usize) -> Body| {
            (field, make(limit), make(limit + 1))
        };
        let file = |name: usize, mime: usize| Attachment {
            hash: BlobHash([4; 32]),
            name: "a".repeat(name),
            size: 1,
            mime: "a".repeat(mime),
            preview: None,
            pixels: None,
        };
        let with = |file: Attachment| Body::MessageCreate {
            text: String::new(),
            reply_to: None,
            mentions: vec![],
            attachments: vec![file],
        };
        let seen = |devices| Seen {
            devices: vec![(DeviceId([2; 32]), 1); devices],
        };
        let suspend = |devices| Body::MemberSuspend {
            user: UserId([1; 32]),
            suspended: true,
            seen: seen(devices),
        };
        let role = |signs| RoleCard {
            name: "я".repeat(signs),
            ..RoleCard::default()
        };
        let story = |signs| StoryCard {
            name: "я".repeat(signs),
            ..StoryCard::default()
        };
        let photo = |file, day| Body::PhotoAdd {
            story: None,
            file,
            taken: Taken::Day(day),
            seconds: None,
        };
        let last_day = 2_932_896;
        let message = |text: usize, mentions: usize, attachments: usize| Body::MessageCreate {
            text: "a".repeat(text),
            reply_to: None,
            mentions: vec![UserId([1; 32]); mentions],
            attachments: vec![file(0, 0); attachments],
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
            pair("name", MAX_NAME_BYTES, &|n| Body::GroupRename {
                name: "a".repeat(n),
            }),
            pair("name", MAX_NAME_BYTES, &|n| Body::ProfileDevice {
                name: "a".repeat(n),
            }),
            pair("name", MAX_NAME_BYTES, &|n| Body::ProfileUpdate {
                name: "a".repeat(n),
                avatar: None,
            }),
            // Signs are counted and not bytes: these take two each.
            pair("status", MAX_STATUS_SIGNS, &|n| {
                Body::ProfileLook(Look {
                    status: "я".repeat(n),
                    ..Look::default()
                })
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
            pair("name", MAX_FILE_NAME_BYTES, &|n| with(file(n, 0))),
            pair("mime", MAX_MIME_BYTES, &|n| with(file(0, n))),
            pair("name", MAX_ROLE_SIGNS, &|n| Body::RoleCreate(role(n))),
            pair("name", MAX_ROLE_SIGNS, &|n| Body::RoleEdit {
                role: None,
                card: role(n),
            }),
            pair("devices", MAX_DEVICES, &suspend),
            pair("devices", MAX_DEVICES, &|n| Body::MemberSeen {
                user: UserId([1; 32]),
                seen: seen(n),
            }),
            pair("invites", MAX_CLOSINGS, &|n| Body::InviteSeen {
                invites: vec![(target, Some(target)); n],
            }),
            pair("invites", MAX_CLOSINGS, &|n| Body::InviteClose {
                invites: vec![(target, Some(target)); n],
            }),
            pair("name", MAX_STORY_SIGNS, &|n| Body::StoryCreate(story(n))),
            pair("name", MAX_STORY_SIGNS, &|n| Body::StoryEdit {
                target,
                card: story(n),
            }),
            pair("name", MAX_FILE_NAME_BYTES, &|n| photo(file(n, 0), 0)),
            pair("mime", MAX_MIME_BYTES, &|n| photo(file(0, n), 0)),
            pair("taken", last_day, &|day| photo(file(0, 0), day as i32)),
            pair("taken", last_day, &|day| Body::PhotoEdit {
                target,
                story: None,
                taken: Taken::Moment(day as i64 * 86_400),
            }),
            pair("day", last_day, &|day| {
                Body::StoryCreate(StoryCard {
                    day: Some(day as i32),
                    ..story(1)
                })
            }),
        ]
    }

    #[test]
    fn limits_are_enforced_when_encoding() {
        for (field, at, over) in at_and_over() {
            assert!(at.seal(SALT).is_ok(), "{at:?}");
            assert_eq!(over.seal(SALT).unwrap_err(), BodyError::Limit(field));
        }
        let name = "я".repeat(65);
        let body = Body::ChannelRename { name };
        assert_eq!(body.seal(SALT).unwrap_err(), BodyError::Limit("name"));
    }

    #[test]
    fn limits_are_enforced_when_decoding() {
        for (field, at, over) in at_and_over() {
            assert_eq!(open(&at.seal_unchecked(SALT).unwrap()).unwrap(), at);
            let over = open(&over.seal_unchecked(SALT).unwrap());
            assert_eq!(over.unwrap_err(), BodyError::Limit(field));
        }
    }

    #[test]
    fn debug_of_a_body_does_not_leak_the_invite_secret() {
        let body = sample_bodies().remove(3);
        assert!(matches!(body, Body::MemberAdd { .. }));
        let shown = format!("{body:?}");
        assert!(!shown.contains("5, 5, 5"), "{shown}");
    }

    #[test]
    fn owner_signature_holds_for_one_decision_in_one_event() {
        let owner = UserKey::from_seed([1; 32]);
        let mut content = Actor::new(1, 2)
            .emit(GroupId([9; 32]), None, Body::ChannelDelete, 300)
            .content;
        let EventContent {
            group, device, hlc, ..
        } = content.clone();
        for body in sample_bodies() {
            let is_decision = body.clone().owner_sig().is_some();
            let signed = body.sign_by_owner(&owner, group, device, hlc);
            assert_eq!(signed.is_signed_by_owner(&content), is_decision);
        }
        let leave = |devices| Body::MemberRemove {
            user: owner.id(),
            seen: Seen { devices },
            owner_sig: None,
        };
        let mut signed = leave(vec![]).sign_by_owner(&owner, group, device, hlc);
        assert!(!leave(vec![]).is_signed_by_owner(&content));
        for change in [
            |c: &mut EventContent| c.group = GroupId([0; 32]),
            |c: &mut EventContent| c.author = UserId([3; 32]),
            |c: &mut EventContent| c.device = DeviceId([3; 32]),
            |c: &mut EventContent| c.hlc.ms -= 1,
            |c: &mut EventContent| c.hlc.c += 1,
        ] {
            let mut other = content.clone();
            change(&mut other);
            assert!(!signed.is_signed_by_owner(&other));
        }
        assert!(signed.is_signed_by_owner(&content));
        let sig = *signed.owner_sig().unwrap();
        let mut other = leave(vec![(device, 1)]);
        *other.owner_sig().unwrap() = sig;
        assert!(!other.is_signed_by_owner(&content));
        // Of somebody else.
        content.author = UserKey::from_seed([2; 32]).id();
        assert!(!signed.is_signed_by_owner(&content));
    }

    #[test]
    fn control_kinds_are_flagged() {
        for body in sample_bodies() {
            let kind = body.seal(SALT).unwrap().kind;
            // Its name does not decide who is in the group.
            let control = ["group.create", "device.", "member.", "invite.", "role."]
                .iter()
                .any(|p| kind.starts_with(p));
            assert_eq!(body.is_control(), control, "{kind}");
            assert_eq!(is_control_kind(kind), control, "{kind}");
        }
        assert!(!Body::Unknown.is_control() && !Body::Erased.is_control());
    }
}
