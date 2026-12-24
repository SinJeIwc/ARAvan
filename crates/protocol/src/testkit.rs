//! People for tests: they emit signed events the way the application does.

use crate::body::{Admission, Body};
use crate::event::{EventContent, SignedEvent, VerifiedEvent};
use crate::hlc::{Hlc, HlcClock};
use crate::ids::{ChannelId, GroupId};
use crate::keys::{DeviceKey, UserKey};

/// One person on one device.
pub struct Actor {
    pub user: UserKey,
    pub device: DeviceKey,
    /// Number of the last emitted event.
    pub seq: u64,
    pub clock: HlcClock,
}

impl Actor {
    pub fn new(user_seed: u8, device_seed: u8) -> Actor {
        Actor {
            user: UserKey::from_seed([user_seed; 32]),
            device: DeviceKey::from_seed([device_seed; 32]),
            seq: 0,
            clock: HlcClock::new(),
        }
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
        self.seq += 1;
        let content = EventContent::new(
            group,
            self.user.id(),
            self.device.id(),
            self.seq,
            hlc,
            channel,
            &body,
        )
        .expect("test bodies are within the limits");
        self.sign(&content)
    }

    pub fn sign(&self, content: &EventContent) -> VerifiedEvent {
        SignedEvent::sign(content, &self.device)
            .and_then(|event| event.verify())
            .expect("test events are valid")
    }

    pub fn create_group(&mut self, now_ms: u64) -> (GroupId, VerifiedEvent) {
        let nonce = [self.user.seed()[0]; 16];
        let group = GroupId::derive(self.user.id(), nonce);
        let body = Body::GroupCreate {
            nonce,
            name: "test".into(),
            cert: self.user.certify(group, self.device.id()),
        };
        (group, self.emit(group, None, body, now_ms))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ChannelKind;

    #[test]
    fn actor_emits_increasing_seq_and_valid_signatures() {
        let mut anya = Actor::new(1, 1);
        let (group, created) = anya.create_group(1_000);
        let body = Body::ChannelCreate {
            name: "общий".into(),
            kind: ChannelKind::Text,
        };
        let event = anya.emit(group, None, body.clone(), 1_000);
        assert_eq!((created.content.seq, event.content.seq), (1, 2));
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
