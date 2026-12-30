//! The signed envelope every event travels and is stored in.

use serde::{Deserialize, Serialize};

use crate::body::{Body, BodyError, Sealed, is_erasable};
use crate::hlc::Hlc;
use crate::ids::{BodyHash, ChannelId, DeviceId, EventId, GroupId, UserId};
use crate::keys::{DOMAIN_EVENT, DeviceKey, Signature, verify_sig};

pub const EVENT_SCHEMA_V: u16 = 1;
/// Limit on the encoded [`EventContent`].
pub const MAX_CONTENT_BYTES: usize = 4 * 1024;
pub const MAX_BODY_BYTES: usize = 64 * 1024;
pub const MAX_KIND_BYTES: usize = 64;

/// The order of events, the same for every peer.
pub type OrderKey = (Hlc, EventId);

#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
pub enum EventError {
    #[error("the event is larger than the protocol allows")]
    TooLarge,
    #[error("the signature does not match")]
    BadSignature,
    #[error("the event cannot be decoded")]
    Malformed,
    #[error("the event names another device than the one that signed it")]
    DeviceMismatch,
    #[error("the body is not the one that was signed")]
    BodyMismatch,
    #[error("the body is missing, but events of this type are never erased")]
    BodyMissing,
    #[error("the event type name is longer than {MAX_KIND_BYTES} bytes")]
    KindTooLong,
}

/// What the author signs. The body is only named by its hash: a deleted text can
/// be erased, and the signature and the log still hold.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct EventContent {
    pub v: u16,
    pub group: GroupId,
    pub author: UserId,
    pub device: DeviceId,
    /// Number of this event in the log its device keeps for this group, from 1.
    pub seq: u64,
    /// The event before it in that log. Shows when a number is used twice.
    pub prev: Option<EventId>,
    pub hlc: Hlc,
    pub channel: Option<ChannelId>,
    /// See [`Sealed::target`].
    pub target: Option<EventId>,
    pub kind: String,
    pub body: BodyHash,
}

/// The last event of a log.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Head {
    pub seq: u64,
    pub id: EventId,
    pub hlc: Hlc,
}

/// What goes over the network and into storage. Untrusted until [`verify`].
///
/// [`verify`]: SignedEvent::verify
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SignedEvent {
    pub device: DeviceId,
    pub sig: Signature,
    /// Encoded [`EventContent`], kept byte for byte: the id is its hash.
    pub content: Vec<u8>,
    /// [`Sealed::bytes`], or `None` if they were erased.
    pub body: Option<Vec<u8>>,
}

/// An event whose signature and envelope are valid. Whether its author may
/// do this is decided later, against the state of the group.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct VerifiedEvent {
    pub id: EventId,
    pub content: EventContent,
    pub raw: SignedEvent,
}

impl EventContent {
    /// `last` is the last event of this device in the group, if there is one.
    pub fn new(
        group: GroupId,
        author: UserId,
        device: DeviceId,
        last: Option<Head>,
        hlc: Hlc,
        channel: Option<ChannelId>,
        body: &Sealed,
    ) -> EventContent {
        EventContent {
            v: EVENT_SCHEMA_V,
            group,
            author,
            device,
            seq: last.map_or(0, |head| head.seq) + 1,
            prev: last.map(|head| head.id),
            hlc,
            channel,
            target: body.target,
            kind: body.kind.into(),
            body: BodyHash::of(&body.bytes),
        }
    }

    fn check(&self) -> Result<(), EventError> {
        if self.kind.len() > MAX_KIND_BYTES {
            return Err(EventError::KindTooLong);
        }
        if self.seq == 0 || (self.seq == 1) != self.prev.is_none() {
            return Err(EventError::Malformed);
        }
        Ok(())
    }
}

impl SignedEvent {
    /// `body` is what the content was made from.
    pub fn sign(
        content: &EventContent,
        body: Vec<u8>,
        key: &DeviceKey,
    ) -> Result<SignedEvent, EventError> {
        if content.device != key.id() {
            return Err(EventError::DeviceMismatch);
        }
        content.check()?;
        let bytes = postcard::to_stdvec(content).expect("event content always encodes");
        if bytes.len() > MAX_CONTENT_BYTES || body.len() > MAX_BODY_BYTES {
            return Err(EventError::TooLarge);
        }
        if BodyHash::of(&body) != content.body {
            return Err(EventError::BodyMismatch);
        }
        Ok(SignedEvent::sign_raw(bytes, body, key))
    }

    /// Signs any bytes, valid or not.
    pub(crate) fn sign_raw(content: Vec<u8>, body: Vec<u8>, key: &DeviceKey) -> SignedEvent {
        let sig = key.sign(DOMAIN_EVENT, &content_id(&content).0);
        SignedEvent {
            device: key.id(),
            sig,
            content,
            body: Some(body),
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        postcard::to_stdvec(self).expect("a signed event always encodes")
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<SignedEvent, EventError> {
        postcard::from_bytes(bytes).map_err(|_| EventError::Malformed)
    }

    /// Decodes an event without checking its signature: only for events that
    /// were verified before, read back from our own storage.
    pub fn trusted(self) -> Result<VerifiedEvent, EventError> {
        let content = postcard::from_bytes(&self.content).map_err(|_| EventError::Malformed)?;
        Ok(VerifiedEvent {
            id: content_id(&self.content),
            content,
            raw: self,
        })
    }

    /// Sizes and the signature are checked before the content is decoded.
    pub fn verify(&self) -> Result<VerifiedEvent, EventError> {
        let body_len = self.body.as_ref().map_or(0, Vec::len);
        if self.content.len() > MAX_CONTENT_BYTES || body_len > MAX_BODY_BYTES {
            return Err(EventError::TooLarge);
        }
        let id = content_id(&self.content);
        if !verify_sig(&self.device.0, DOMAIN_EVENT, &id.0, &self.sig) {
            return Err(EventError::BadSignature);
        }
        let content: EventContent =
            postcard::from_bytes(&self.content).map_err(|_| EventError::Malformed)?;
        if content.device != self.device {
            return Err(EventError::DeviceMismatch);
        }
        content.check()?;
        match &self.body {
            Some(body) if BodyHash::of(body) != content.body => {
                return Err(EventError::BodyMismatch);
            }
            None if !is_erasable(&content.kind) => return Err(EventError::BodyMissing),
            _ => {}
        }
        Ok(VerifiedEvent {
            id,
            content,
            raw: self.clone(),
        })
    }
}

impl VerifiedEvent {
    pub fn order_key(&self) -> OrderKey {
        (self.content.hlc, self.id)
    }

    pub fn head(&self) -> Head {
        Head {
            seq: self.content.seq,
            id: self.id,
            hlc: self.content.hlc,
        }
    }

    /// A text that makes no sense counts as erased. Those who have erased it
    /// cannot know, and everyone has to come to the same conclusion.
    pub fn body(&self) -> Result<Body, BodyError> {
        let EventContent {
            v, kind, target, ..
        } = &self.content;
        let open = |bytes| Body::open(kind, *v, *target, bytes);
        match open(self.raw.body.as_deref()) {
            Err(_) if is_erasable(kind) => open(None),
            body => body,
        }
    }
}

fn content_id(content: &[u8]) -> EventId {
    EventId(*blake3::hash(content).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GroupId, UserKey};

    const BODY: [u8; 3] = [1, 2, 3];

    fn keys() -> (UserKey, DeviceKey) {
        (UserKey::from_seed([1; 32]), DeviceKey::from_seed([2; 32]))
    }

    fn sample(user: &UserKey, dev: &DeviceKey) -> EventContent {
        EventContent {
            v: EVENT_SCHEMA_V,
            group: GroupId([9; 32]),
            author: user.id(),
            device: dev.id(),
            seq: 1,
            prev: None,
            hlc: Hlc { ms: 1, c: 0 },
            channel: None,
            target: None,
            kind: "message.create".into(),
            body: BodyHash::of(&BODY),
        }
    }

    #[test]
    fn signed_event_round_trips_through_bytes() {
        let (user, dev) = keys();
        let c = sample(&user, &dev);
        let s = SignedEvent::sign(&c, BODY.into(), &dev).unwrap();
        let v = SignedEvent::from_bytes(&s.to_bytes())
            .unwrap()
            .verify()
            .unwrap();
        assert_eq!(v.content, c);
        assert_eq!(v.raw, s);
        assert_eq!(s.clone().trusted().unwrap(), v);
        assert_eq!(v.id, EventId(*blake3::hash(&s.content).as_bytes()));
    }

    #[test]
    fn tampered_content_fails_signature() {
        let (user, dev) = keys();
        let mut s = SignedEvent::sign(&sample(&user, &dev), BODY.into(), &dev).unwrap();
        s.content[5] ^= 1;
        assert_eq!(s.verify().unwrap_err(), EventError::BadSignature);
    }

    #[test]
    fn oversized_event_is_rejected_before_signature_check() {
        let small = SignedEvent {
            device: DeviceKey::from_seed([2; 32]).id(),
            sig: Signature::from_bytes(&[0; 64]),
            content: vec![0; MAX_CONTENT_BYTES],
            body: Some(vec![0; MAX_BODY_BYTES]),
        };
        assert_eq!(small.verify().unwrap_err(), EventError::BadSignature);
        let mut content = small.clone();
        content.content.push(0);
        assert_eq!(content.verify().unwrap_err(), EventError::TooLarge);
        let mut body = small;
        body.body.as_mut().unwrap().push(0);
        assert_eq!(body.verify().unwrap_err(), EventError::TooLarge);
    }

    #[test]
    fn sign_refuses_an_oversized_body() {
        let (user, dev) = keys();
        let mut c = sample(&user, &dev);
        for (len, expected) in [
            (MAX_BODY_BYTES, None),
            (MAX_BODY_BYTES + 1, Some(EventError::TooLarge)),
        ] {
            let body = vec![0; len];
            c.body = BodyHash::of(&body);
            assert_eq!(SignedEvent::sign(&c, body, &dev).err(), expected);
        }
    }

    #[test]
    fn other_body_than_the_signed_one_is_refused() {
        let (user, dev) = keys();
        let c = sample(&user, &dev);
        let signed = SignedEvent::sign(&c, vec![1, 2], &dev);
        assert_eq!(signed.unwrap_err(), EventError::BodyMismatch);
        let mut event = SignedEvent::sign(&c, BODY.into(), &dev).unwrap();
        event.body = Some(vec![1, 2]);
        assert_eq!(event.verify().unwrap_err(), EventError::BodyMismatch);
    }

    /// The text is gone, but the event is still the same link of the log.
    #[test]
    fn erased_message_is_still_valid() {
        let (user, dev) = keys();
        for (kind, erasable) in [
            ("message.create", true),
            ("message.edit", true),
            ("poll.create", true),
            ("story.cover", true),
            ("group.rename", true),
            ("message.delete", false),
            ("member.add", false),
            ("invite.close", false),
            ("profile.update", false),
            ("profile.look", false),
        ] {
            let mut c = sample(&user, &dev);
            c.kind = kind.into();
            let whole = SignedEvent::sign(&c, BODY.into(), &dev).unwrap();
            let id = whole.verify().unwrap().id;
            let erased = SignedEvent {
                body: None,
                ..whole
            };
            let expected = if erasable {
                Ok(id)
            } else {
                Err(EventError::BodyMissing)
            };
            assert_eq!(erased.verify().map(|event| event.id), expected, "{kind}");
            let bytes = erased.to_bytes();
            assert_eq!(SignedEvent::from_bytes(&bytes).unwrap(), erased);
        }
    }

    #[test]
    fn signed_garbage_is_malformed() {
        let (_, dev) = keys();
        let s = SignedEvent::sign_raw(vec![0xFF; 20], vec![], &dev);
        assert_eq!(s.verify().unwrap_err(), EventError::Malformed);
    }

    #[test]
    fn content_device_must_match_envelope_device() {
        let (user, dev) = keys();
        let c = sample(&user, &DeviceKey::from_seed([3; 32]));
        assert_eq!(
            SignedEvent::sign(&c, BODY.into(), &dev).unwrap_err(),
            EventError::DeviceMismatch
        );
        let forged = SignedEvent::sign_raw(postcard::to_stdvec(&c).unwrap(), BODY.into(), &dev);
        assert_eq!(forged.verify().unwrap_err(), EventError::DeviceMismatch);
    }

    #[test]
    fn kind_longer_than_64_bytes_is_rejected() {
        let (user, dev) = keys();
        let mut c = sample(&user, &dev);
        c.kind = "k".repeat(MAX_KIND_BYTES);
        assert!(
            SignedEvent::sign(&c, BODY.into(), &dev)
                .unwrap()
                .verify()
                .is_ok()
        );
        c.kind.push('k');
        let s = SignedEvent::sign_raw(postcard::to_stdvec(&c).unwrap(), BODY.into(), &dev);
        assert_eq!(s.verify().unwrap_err(), EventError::KindTooLong);
    }

    #[test]
    fn number_and_link_to_the_previous_event_must_agree() {
        let (user, dev) = keys();
        for (seq, prev, ok) in [
            (1, None, true),
            (2, Some(EventId([1; 32])), true),
            (0, None, false),
            (0, Some(EventId([1; 32])), false),
            (1, Some(EventId([1; 32])), false),
            (2, None, false),
        ] {
            let c = EventContent {
                seq,
                prev,
                ..sample(&user, &dev)
            };
            let raw = SignedEvent::sign_raw(postcard::to_stdvec(&c).unwrap(), BODY.into(), &dev);
            assert_eq!(raw.verify().is_ok(), ok, "{seq} {prev:?}");
            assert_eq!(
                SignedEvent::sign(&c, BODY.into(), &dev).is_ok(),
                ok,
                "{seq} {prev:?}"
            );
        }
    }

    /// A newer version may append fields.
    #[test]
    fn extra_bytes_after_event_content_are_ignored() {
        let (user, dev) = keys();
        let c = sample(&user, &dev);
        let mut bytes = postcard::to_stdvec(&c).unwrap();
        bytes.extend([1, 2, 3]);
        let event = SignedEvent::sign_raw(bytes, BODY.into(), &dev);
        assert_eq!(event.verify().unwrap().content, c);
    }

    #[test]
    fn garbage_bytes_do_not_panic() {
        for len in 0..300 {
            let _ = SignedEvent::from_bytes(&vec![0xAB; len]).and_then(|s| s.verify());
        }
    }

    #[test]
    fn order_key_sorts_by_hlc_then_id() {
        let (user, dev) = keys();
        let event = |channel, ms| {
            let c = EventContent {
                channel: Some(ChannelId(EventId([channel; 32]))),
                hlc: Hlc { ms, c: 0 },
                ..sample(&user, &dev)
            };
            SignedEvent::sign(&c, BODY.into(), &dev)
                .unwrap()
                .verify()
                .unwrap()
        };
        let (e1, e2, e3) = (event(1, 5), event(2, 5), event(3, 6));
        let mut v = [e3.clone(), e2.clone(), e1.clone()];
        v.sort_by_key(|e| e.order_key());
        let (lo, hi) = if e1.id < e2.id {
            (&e1, &e2)
        } else {
            (&e2, &e1)
        };
        assert_eq!([v[0].id, v[1].id, v[2].id], [lo.id, hi.id, e3.id]);
    }
}
