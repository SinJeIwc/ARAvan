//! How two peers find out what the other one lacks and exchange events.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::event::SignedEvent;
use crate::ids::{DeviceId, GroupId, UserId};
use crate::version::ProtocolVersion;

pub const MAX_SYNC_MSG_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_EVENTS_PER_BATCH: usize = 512;
/// Limit on the ranges in `Want` and on the devices in `Have`, so everything
/// missing always fits in one `Want`.
pub const MAX_WANT_RANGES: usize = 1024;
pub const MAX_APP_BYTES: usize = 64;

/// More than the message number and the event count take.
const EVENTS_HEADER_BYTES: usize = 16;

/// The last event we have from every device.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct VersionVector(BTreeMap<(UserId, DeviceId), u64>);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Advance {
    Applied,
    Duplicate,
    /// Events before this one are missing. The vector has not changed.
    Gap {
        expected: u64,
    },
}

/// Events of one device, both ends included.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SeqRange {
    pub author: UserId,
    pub device: DeviceId,
    pub from: u64,
    pub to: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
pub enum SyncError {
    #[error("the message is over its size limit")]
    TooLarge,
    #[error("the message lists too many items")]
    TooMany,
    #[error("the message cannot be decoded")]
    Malformed,
}

/// `Hello` and `Incompatible` keep their numbers and begin with the version in
/// every protocol version: peers must be able to tell that they differ.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum SyncMsg {
    Hello {
        version: ProtocolVersion,
        group: GroupId,
        /// Version of the application, to show who has an old one.
        app: String,
        /// The sender's wall clock, to notice that one of the clocks is wrong.
        now_ms: u64,
    },
    Incompatible {
        version: ProtocolVersion,
    },
    Have(VersionVector),
    Want(Vec<SeqRange>),
    /// The signatures are not checked yet: see [`SignedEvent::verify`].
    Events(Vec<SignedEvent>),
}

impl VersionVector {
    /// 0 if there are no events from this device.
    pub fn get(&self, author: &UserId, device: &DeviceId) -> u64 {
        self.0.get(&(*author, *device)).copied().unwrap_or(0)
    }

    /// Records an event, if it is the next one from its device.
    pub fn advance(&mut self, author: UserId, device: DeviceId, seq: u64) -> Advance {
        let have = self.get(&author, &device);
        if seq <= have {
            return Advance::Duplicate;
        }
        if seq != have + 1 {
            return Advance::Gap { expected: have + 1 };
        }
        self.0.insert((author, device), seq);
        Advance::Applied
    }

    /// What they have and we do not.
    pub fn missing_from(&self, theirs: &VersionVector) -> Vec<SeqRange> {
        let missing = theirs.0.iter().filter_map(|(&(author, device), &to)| {
            let have = self.get(&author, &device);
            (to > have).then(|| SeqRange {
                author,
                device,
                from: have + 1,
                to,
            })
        });
        missing.collect()
    }
}

impl SyncMsg {
    pub fn encode(&self) -> Result<Vec<u8>, SyncError> {
        self.check()?;
        let bytes = postcard::to_stdvec(self).expect("a sync message always encodes");
        if bytes.len() > MAX_SYNC_MSG_BYTES {
            return Err(SyncError::TooLarge);
        }
        Ok(bytes)
    }

    pub fn decode(bytes: &[u8]) -> Result<SyncMsg, SyncError> {
        if bytes.len() > MAX_SYNC_MSG_BYTES {
            return Err(SyncError::TooLarge);
        }
        let msg: SyncMsg = postcard::from_bytes(bytes).map_err(|_| SyncError::Malformed)?;
        msg.check()?;
        Ok(msg)
    }

    /// Splits events, in their order, into messages within the limits.
    pub fn event_batches(events: Vec<SignedEvent>) -> Vec<SyncMsg> {
        let mut batches = vec![];
        let (mut batch, mut size) = (vec![], EVENTS_HEADER_BYTES);
        for event in events {
            let event_size = event.to_bytes().len();
            let full =
                batch.len() == MAX_EVENTS_PER_BATCH || size + event_size > MAX_SYNC_MSG_BYTES;
            if full && !batch.is_empty() {
                batches.push(SyncMsg::Events(std::mem::take(&mut batch)));
                size = EVENTS_HEADER_BYTES;
            }
            size += event_size;
            batch.push(event);
        }
        if !batch.is_empty() {
            batches.push(SyncMsg::Events(batch));
        }
        batches
    }

    fn check(&self) -> Result<(), SyncError> {
        let too_many = match self {
            SyncMsg::Hello { app, .. } if app.len() > MAX_APP_BYTES => {
                return Err(SyncError::TooLarge);
            }
            SyncMsg::Hello { .. } | SyncMsg::Incompatible { .. } => false,
            SyncMsg::Have(vector) => vector.0.len() > MAX_WANT_RANGES,
            SyncMsg::Want(ranges) => {
                if ranges.iter().any(|r| r.from == 0 || r.from > r.to) {
                    return Err(SyncError::Malformed);
                }
                ranges.len() > MAX_WANT_RANGES
            }
            SyncMsg::Events(events) => events.len() > MAX_EVENTS_PER_BATCH,
        };
        if too_many {
            return Err(SyncError::TooMany);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::Actor;
    use crate::{Body, PROTOCOL_VERSION};

    fn vv(entries: &[((UserId, DeviceId), u64)]) -> VersionVector {
        VersionVector(entries.iter().copied().collect())
    }

    fn small_event() -> SignedEvent {
        Actor::new(1, 1).create_group(1_000).1.raw
    }

    fn event_with_body(size: usize) -> SignedEvent {
        let mut actor = Actor::new(1, 1);
        let mut content = actor
            .emit(GroupId([9; 32]), None, Body::ChannelDelete, 1_000)
            .content;
        content.kind = "poll.create".into();
        content.body = vec![1; size];
        actor.sign(&content).raw
    }

    fn hello(app: &str) -> SyncMsg {
        SyncMsg::Hello {
            version: PROTOCOL_VERSION,
            group: GroupId([9; 32]),
            app: app.into(),
            now_ms: 1_800_000_000_000,
        }
    }

    fn range(from: u64, to: u64) -> SeqRange {
        SeqRange {
            author: UserId([1; 32]),
            device: DeviceId([2; 32]),
            from,
            to,
        }
    }

    fn vector_of(count: u16) -> VersionVector {
        let entry = |i: u16| {
            let mut device = [0; 32];
            device[..2].copy_from_slice(&i.to_be_bytes());
            ((UserId([1; 32]), DeviceId(device)), 1)
        };
        VersionVector((0..count).map(entry).collect())
    }

    #[test]
    fn advance_detects_duplicate_and_gap() {
        let (a, d) = (UserId([1; 32]), DeviceId([2; 32]));
        let mut vv = VersionVector::default();
        assert_eq!(vv.advance(a, d, 1), Advance::Applied);
        assert_eq!(vv.advance(a, d, 1), Advance::Duplicate);
        assert_eq!(vv.advance(a, d, 3), Advance::Gap { expected: 2 });
        assert_eq!(vv.get(&a, &d), 1);
        assert_eq!(vv.advance(a, d, 2), Advance::Applied);
        assert_eq!(vv.get(&a, &d), 2);
    }

    #[test]
    fn first_event_has_number_1() {
        let (a, d) = (UserId([1; 32]), DeviceId([2; 32]));
        let mut vv = VersionVector::default();
        assert_eq!(vv.advance(a, d, 0), Advance::Duplicate);
        assert_eq!(vv.advance(a, d, 2), Advance::Gap { expected: 1 });
        assert_eq!(vv, VersionVector::default());
    }

    #[test]
    fn advance_does_not_overflow() {
        let (a, d) = (UserId([1; 32]), DeviceId([2; 32]));
        let mut vv = vv(&[((a, d), u64::MAX)]);
        assert_eq!(vv.advance(a, d, u64::MAX), Advance::Duplicate);
    }

    #[test]
    fn missing_lists_ranges_peer_has_that_we_lack() {
        let (a, d) = (UserId([1; 32]), DeviceId([2; 32]));
        let (b, e) = (UserId([3; 32]), DeviceId([4; 32]));
        let ours = vv(&[((a, d), 3)]);
        let theirs = vv(&[((a, d), 7), ((b, e), 2)]);
        assert_eq!(
            ours.missing_from(&theirs),
            vec![
                SeqRange {
                    author: a,
                    device: d,
                    from: 4,
                    to: 7
                },
                SeqRange {
                    author: b,
                    device: e,
                    from: 1,
                    to: 2
                },
            ]
        );
        assert!(theirs.missing_from(&ours).is_empty());
        assert!(ours.missing_from(&ours).is_empty());
    }

    #[test]
    fn sync_messages_round_trip() {
        for msg in [
            hello("0.1.0"),
            SyncMsg::Have(vector_of(3)),
            SyncMsg::Want(vec![range(4, 7)]),
            SyncMsg::Events(vec![small_event()]),
            SyncMsg::Incompatible {
                version: PROTOCOL_VERSION,
            },
        ] {
            let bytes = msg.encode().unwrap();
            assert_eq!(SyncMsg::decode(&bytes).unwrap(), msg);
        }
    }

    /// A newer major version may add fields to `Hello`, and we still have to
    /// read its version to say who needs an update.
    #[test]
    fn hello_starts_the_same_in_every_version() {
        let mut bytes = hello("0.1.0").encode().unwrap();
        assert_eq!(bytes[..3], [0, 1, 0]);
        bytes[1] = 2;
        bytes.extend([1, 2, 3]);
        let SyncMsg::Hello { version, .. } = SyncMsg::decode(&bytes).unwrap() else {
            panic!("not a Hello");
        };
        assert_eq!(version.major, 2);
    }

    /// Every pair: a message exactly at a limit, the same message one over it.
    #[test]
    fn limits_are_enforced_in_both_directions() {
        let event = small_event();
        for (at, over, error) in [
            (
                hello(&"a".repeat(MAX_APP_BYTES)),
                hello(&"a".repeat(MAX_APP_BYTES + 1)),
                SyncError::TooLarge,
            ),
            (
                SyncMsg::Have(vector_of(MAX_WANT_RANGES as u16)),
                SyncMsg::Have(vector_of(MAX_WANT_RANGES as u16 + 1)),
                SyncError::TooMany,
            ),
            (
                SyncMsg::Want(vec![range(1, 1); MAX_WANT_RANGES]),
                SyncMsg::Want(vec![range(1, 1); MAX_WANT_RANGES + 1]),
                SyncError::TooMany,
            ),
            (
                SyncMsg::Events(vec![event.clone(); MAX_EVENTS_PER_BATCH]),
                SyncMsg::Events(vec![event; MAX_EVENTS_PER_BATCH + 1]),
                SyncError::TooMany,
            ),
        ] {
            assert_eq!(SyncMsg::decode(&at.encode().unwrap()).unwrap(), at);
            assert_eq!(over.encode().unwrap_err(), error);
            let bytes = postcard::to_stdvec(&over).unwrap();
            assert_eq!(SyncMsg::decode(&bytes).unwrap_err(), error);
        }
    }

    #[test]
    fn impossible_ranges_are_malformed() {
        for bad in [range(0, 5), range(6, 5)] {
            let bytes = postcard::to_stdvec(&SyncMsg::Want(vec![bad])).unwrap();
            assert_eq!(SyncMsg::decode(&bytes).unwrap_err(), SyncError::Malformed);
        }
    }

    #[test]
    fn oversized_message_is_rejected_before_parsing() {
        assert_eq!(
            SyncMsg::decode(&vec![0; MAX_SYNC_MSG_BYTES + 1]).unwrap_err(),
            SyncError::TooLarge
        );
        let events = SyncMsg::Events(vec![event_with_body(60 * 1024); 100]);
        assert_eq!(events.encode().unwrap_err(), SyncError::TooLarge);
    }

    #[test]
    fn garbage_sync_bytes_do_not_panic() {
        for len in 0..300 {
            let _ = SyncMsg::decode(&vec![0xCD; len]);
            let _ = SyncMsg::decode(&vec![3; len]);
        }
    }

    #[test]
    fn event_batches_respect_both_limits() {
        let events_in = |batches: &[SyncMsg]| -> Vec<SignedEvent> {
            let mut all = vec![];
            for batch in batches {
                assert!(batch.encode().unwrap().len() <= MAX_SYNC_MSG_BYTES);
                let SyncMsg::Events(events) = batch else {
                    panic!("not Events");
                };
                all.extend(events.iter().cloned());
            }
            all
        };
        let small = vec![small_event(); 1000];
        let batches = SyncMsg::event_batches(small.clone());
        assert_eq!(batches.len(), 2);
        assert!(events_in(&batches) == small);

        let big = vec![event_with_body(60 * 1024); 100];
        let batches = SyncMsg::event_batches(big.clone());
        assert_eq!(batches.len(), 2);
        assert!(events_in(&batches) == big);

        assert!(SyncMsg::event_batches(vec![]).is_empty());
    }
}
