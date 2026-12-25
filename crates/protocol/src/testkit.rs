//! People for tests: they emit signed events the way the application does.

use crate::body::{Admission, Attachment, Body, ChannelKind, Role, SALT_BYTES, Seen};
use crate::event::{EventContent, Head, SignedEvent, VerifiedEvent};
use crate::hlc::{Hlc, HlcClock};
use crate::ids::{BlobHash, BodyHash, ChannelId, EventId, GroupId};
use crate::invite::Ticket;
use crate::keys::{DeviceKey, UserKey};

/// One person on one device.
pub struct Actor {
    pub user: UserKey,
    pub device: DeviceKey,
    /// The last emitted event.
    pub head: Option<Head>,
    pub clock: HlcClock,
}

impl Actor {
    pub fn new(user_seed: u8, device_seed: u8) -> Actor {
        Actor {
            user: UserKey::from_seed([user_seed; 32]),
            device: DeviceKey::from_seed([device_seed; 32]),
            head: None,
            clock: HlcClock::new(),
        }
    }

    /// Number of the last emitted event.
    pub fn seq(&self) -> u64 {
        self.head.map_or(0, |head| head.seq)
    }

    /// What an admin puts into a decision about this person after seeing
    /// everything they have written.
    pub fn seen(&self) -> Seen {
        vec![(self.device.id(), self.seq())]
    }

    /// An invite that this person has made on this device.
    pub fn invite(&self, group: GroupId, issued_ms: u64, secret: u8) -> Ticket {
        let issued = Hlc {
            ms: issued_ms,
            c: 0,
        };
        Ticket::new(
            self.user.id(),
            &self.device,
            group,
            issued,
            vec![],
            [secret; 32],
        )
        .expect("no peers")
    }

    pub fn emit(
        &mut self,
        group: GroupId,
        channel: Option<ChannelId>,
        body: Body,
        now_ms: u64,
    ) -> VerifiedEvent {
        let hlc = self.clock.tick(now_ms);
        self.emit_at(group, channel, body, hlc)
    }

    /// Like [`emit`](Actor::emit), but with the exact timestamp.
    pub fn emit_at(
        &mut self,
        group: GroupId,
        channel: Option<ChannelId>,
        body: Body,
        hlc: Hlc,
    ) -> VerifiedEvent {
        let (user, device) = (self.user.id(), self.device.id());
        let salt = [self.seq() as u8; SALT_BYTES];
        let body = body.seal(salt).expect("test bodies are within the limits");
        let content = EventContent::new(group, user, device, self.head, hlc, channel, &body);
        let event = self.sign(content, body.bytes);
        self.head = Some(event.head());
        event
    }

    /// Puts the hash of `body` into the content.
    pub fn sign(&self, mut content: EventContent, body: Vec<u8>) -> VerifiedEvent {
        content.body = BodyHash::of(&body);
        SignedEvent::sign(&content, body, &self.device)
            .and_then(|event| event.verify())
            .expect("test events are valid")
    }

    /// The same event with something changed in it, signed again.
    pub fn alter(
        &self,
        event: &VerifiedEvent,
        change: impl FnOnce(&mut EventContent, &mut Vec<u8>),
    ) -> VerifiedEvent {
        let mut content = event.content.clone();
        let mut body = event.raw.body.clone().expect("a body");
        change(&mut content, &mut body);
        self.sign(content, body)
    }

    pub fn create_group(&mut self, now_ms: u64) -> (GroupId, VerifiedEvent) {
        let nonce = [self.user.seed()[0]; 16];
        let hlc = self.clock.tick(now_ms);
        let group = GroupId::derive(self.user.id(), self.device.id(), hlc, nonce);
        let body = Body::GroupCreate {
            nonce,
            name: "test".into(),
            cert: self.user.certify(group, self.device.id()),
        };
        (group, self.emit_at(group, None, body, hlc))
    }

    pub fn add_device(&mut self, group: GroupId, now_ms: u64) -> VerifiedEvent {
        let cert = self.user.certify(group, self.device.id());
        self.emit(group, None, Body::DeviceAdd { cert }, now_ms)
    }
}

/// Anya (1, 1) creates a group at 1000 ms and adds Borya (2, 2) at 2000 ms;
/// Borya registers his device at 3000 ms.
pub fn two_member_group() -> (GroupId, Actor, Actor, Vec<VerifiedEvent>) {
    let (mut anya, mut borya) = (Actor::new(1, 1), Actor::new(2, 2));
    let (group, created) = anya.create_group(1_000);
    let add = Body::MemberAdd {
        user: borya.user.id(),
        via: Admission::ByAdmin,
    };
    let added = anya.emit(group, None, add, 2_000);
    let device = borya.add_device(group, 3_000);
    (group, anya, borya, vec![created, added, device])
}

/// One filled body of every kind, in the order of [`KINDS`](crate::KINDS).
pub fn sample_bodies() -> Vec<Body> {
    let user = UserKey::from_seed([1; 32]);
    let key = DeviceKey::from_seed([2; 32]);
    let device = key.id();
    let group = GroupId([9; 32]);
    let seen = vec![(device, 300)];
    let cert = user.certify(group, device);
    let issued = Hlc { ms: 1, c: 2 };
    let ticket =
        Ticket::new(user.id(), &key, group, issued, vec![device], [5; 32]).expect("one peer");
    let invite_id = ticket.invite.id();
    let (target, hash) = (EventId([3; 32]), BlobHash([4; 32]));
    let emoji = String::from("🔥");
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
            owner_sig: Some(user.sign_revocation(group, device, 300)),
        },
        Body::MemberAdd {
            user: user.id(),
            via: Admission::Invite(ticket.pass(user.id())),
        },
        Body::MemberRemove {
            user: user.id(),
            seen: seen.clone(),
        },
        Body::MemberRole {
            user: user.id(),
            role: Role::Member,
            seen: seen.clone(),
        },
        Body::MemberSuspend {
            user: user.id(),
            suspended: true,
            seen,
        },
        Body::InviteRevoke { invite: invite_id },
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
            attachments: vec![Attachment {
                hash,
                name: "кот.png".into(),
                size: 1 << 40,
                mime: "image/png".into(),
                preview: Some(BlobHash([6; 32])),
                pixels: Some((1920, 1080)),
            }],
        },
        Body::MessageEdit {
            target,
            text: "пока".into(),
        },
        Body::MessageDelete { target },
        Body::ReactionAdd {
            target,
            emoji: emoji.clone(),
        },
        Body::ReactionRemove { target, emoji },
        Body::ProfileUpdate {
            name: "Аня".into(),
            avatar: Some(hash),
        },
        Body::FileBlock { hash },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actor_emits_a_chained_log_with_valid_signatures() {
        let mut anya = Actor::new(1, 1);
        let (group, created) = anya.create_group(1_000);
        let body = Body::ChannelCreate {
            name: "общий".into(),
            kind: ChannelKind::Text,
        };
        let event = anya.emit(group, None, body.clone(), 1_000);
        assert_eq!((created.content.seq, created.content.prev), (1, None));
        assert_eq!(
            (event.content.seq, event.content.prev),
            (2, Some(created.id))
        );
        assert_eq!(anya.seq(), 2);
        assert!(created.order_key() < event.order_key());
        assert_eq!(event.raw.verify().unwrap(), event);
        assert_eq!(event.body().unwrap(), body);
    }

    #[test]
    fn emit_at_uses_the_exact_time() {
        let mut anya = Actor::new(1, 1);
        let hlc = Hlc { ms: 5, c: 7 };
        let event = anya.emit_at(GroupId([9; 32]), None, Body::ChannelDelete, hlc);
        assert_eq!((event.content.hlc, event.content.seq), (hlc, 1));
    }
}
