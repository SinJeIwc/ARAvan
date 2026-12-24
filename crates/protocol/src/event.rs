//! The signed envelope every event travels and is stored in.

use serde::{Deserialize, Serialize};

use crate::body::{Body, BodyError};
use crate::hlc::Hlc;
use crate::ids::{ChannelId, DeviceId, EventId, GroupId, UserId};
use crate::keys::{DOMAIN_EVENT, DeviceKey, Signature, verify_sig};

pub const EVENT_SCHEMA_V: u16 = 1;
/// Limit on the encoded [`EventContent`].
pub const MAX_EVENT_BYTES: usize = 64 * 1024;
pub const MAX_KIND_BYTES: usize = 64;

/// The order of events, the same for every peer.
pub type OrderKey = (Hlc, EventId);

#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
pub enum EventError {
    #[error("the event is larger than {MAX_EVENT_BYTES} bytes")]
    TooLarge,
    #[error("the signature does not match")]
    BadSignature,
    #[error("the event cannot be decoded")]
    Malformed,
    #[error("the event names another device than the one that signed it")]
    DeviceMismatch,
    #[error("the event type name is longer than {MAX_KIND_BYTES} bytes")]
    KindTooLong,
}

/// What the author says. The body stays encoded, so events of a kind unknown
/// to this version can still be stored and passed on.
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
    pub kind: String,
    pub body: Vec<u8>,
}

/// The last event of a log.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Head {
    pub seq: u64,
    pub id: EventId,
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
        body: &Body,
    ) -> Result<EventContent, BodyError> {
        let (kind, body) = body.encode()?;
        Ok(EventContent {
            v: EVENT_SCHEMA_V,
            group,
            author,
            device,
            seq: last.map_or(0, |head| head.seq) + 1,
            prev: last.map(|head| head.id),
            hlc,
            channel,
            kind: kind.into(),
            body,
        })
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
    pub fn sign(content: &EventContent, key: &DeviceKey) -> Result<SignedEvent, EventError> {
        if content.device != key.id() {
            return Err(EventError::DeviceMismatch);
        }
        content.check()?;
        let bytes = postcard::to_stdvec(content).expect("event content always encodes");
        if bytes.len() > MAX_EVENT_BYTES {
            return Err(EventError::TooLarge);
        }
        Ok(SignedEvent::sign_raw(bytes, key))
    }

    /// Signs any bytes, valid or not.
    pub(crate) fn sign_raw(content: Vec<u8>, key: &DeviceKey) -> SignedEvent {
        let sig = key.sign(DOMAIN_EVENT, &content_id(&content).0);
        SignedEvent {
            device: key.id(),
            sig,
            content,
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

    /// Size and signature are checked before the content is decoded.
    pub fn verify(&self) -> Result<VerifiedEvent, EventError> {
        if self.content.len() > MAX_EVENT_BYTES {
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
        }
    }

    pub fn body(&self) -> Result<Body, BodyError> {
        let EventContent { v, kind, body, .. } = &self.content;
        Body::decode(kind, *v, body)
    }
}

fn content_id(content: &[u8]) -> EventId {
    EventId(*blake3::hash(content).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GroupId, UserKey};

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
            kind: "message.create".into(),
            body: vec![1, 2, 3],
        }
    }

    #[test]
    fn signed_event_round_trips_through_bytes() {
        let (user, dev) = keys();
        let c = sample(&user, &dev);
        let s = SignedEvent::sign(&c, &dev).unwrap();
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
        let mut s = SignedEvent::sign(&sample(&user, &dev), &dev).unwrap();
        s.content[5] ^= 1;
        assert_eq!(s.verify().unwrap_err(), EventError::BadSignature);
    }

    #[test]
    fn oversized_content_is_rejected_before_signature_check() {
        let s = SignedEvent {
            device: DeviceKey::from_seed([2; 32]).id(),
            sig: Signature::from_bytes(&[0; 64]),
            content: vec![0; MAX_EVENT_BYTES + 1],
        };
        assert_eq!(s.verify().unwrap_err(), EventError::TooLarge);
    }

    #[test]
    fn sign_refuses_oversized_content() {
        let (user, dev) = keys();
        let mut c = sample(&user, &dev);
        c.body = vec![0; MAX_EVENT_BYTES];
        assert_eq!(
            SignedEvent::sign(&c, &dev).unwrap_err(),
            EventError::TooLarge
        );
    }

    #[test]
    fn signed_garbage_is_malformed() {
        let (_, dev) = keys();
        let s = SignedEvent::sign_raw(vec![0xFF; 20], &dev);
        assert_eq!(s.verify().unwrap_err(), EventError::Malformed);
    }

    #[test]
    fn content_device_must_match_envelope_device() {
        let (user, dev) = keys();
        let c = sample(&user, &DeviceKey::from_seed([3; 32]));
        assert_eq!(
            SignedEvent::sign(&c, &dev).unwrap_err(),
            EventError::DeviceMismatch
        );
        let forged = SignedEvent::sign_raw(postcard::to_stdvec(&c).unwrap(), &dev);
        assert_eq!(forged.verify().unwrap_err(), EventError::DeviceMismatch);
    }

    #[test]
    fn kind_longer_than_64_bytes_is_rejected() {
        let (user, dev) = keys();
        let mut c = sample(&user, &dev);
        c.kind = "k".repeat(MAX_KIND_BYTES);
        assert!(SignedEvent::sign(&c, &dev).unwrap().verify().is_ok());
        c.kind.push('k');
        let s = SignedEvent::sign_raw(postcard::to_stdvec(&c).unwrap(), &dev);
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
            let raw = SignedEvent::sign_raw(postcard::to_stdvec(&c).unwrap(), &dev);
            assert_eq!(raw.verify().is_ok(), ok, "{seq} {prev:?}");
            assert_eq!(SignedEvent::sign(&c, &dev).is_ok(), ok, "{seq} {prev:?}");
        }
    }

    /// A newer version may append fields.
    #[test]
    fn extra_bytes_after_event_content_are_ignored() {
        let (user, dev) = keys();
        let c = sample(&user, &dev);
        let mut bytes = postcard::to_stdvec(&c).unwrap();
        bytes.extend([1, 2, 3]);
        let event = SignedEvent::sign_raw(bytes, &dev);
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
            SignedEvent::sign(&c, &dev).unwrap().verify().unwrap()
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
