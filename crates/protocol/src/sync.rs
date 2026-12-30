//! How two peers find out what the other one lacks and exchange events.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::event::{Head, OrderKey, SignedEvent, VerifiedEvent};
use crate::ids::{ChannelId, DeviceId, GroupId, UserId};
use crate::version::ProtocolVersion;

pub const MAX_SYNC_MSG_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_EVENTS_PER_BATCH: usize = 512;
/// Limit on the ranges in `Want` and on the devices in one part of `Have`.
pub const MAX_WANT_RANGES: usize = 1024;
/// Limit on the devices in all parts of `Have` together.
pub const MAX_KNOWN_DEVICES: usize = 64 * 1024;
pub const MAX_APP_BYTES: usize = 64;
/// Limit on the channels in one [`Own`].
pub const MAX_READ_MARKS: usize = 1024;

/// More than the message number and the event count take.
const EVENTS_HEADER_BYTES: usize = 16;

/// The last event we have from every device, in one group.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct VersionVector(BTreeMap<(UserId, DeviceId), Head>);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Advance {
    Applied,
    Duplicate,
    /// Events before this one are missing. The vector has not changed.
    Gap {
        expected: u64,
    },
    /// The device has used a number twice, and this event continues another
    /// log than ours. The vector has not changed.
    Fork,
    /// The event says that it is not later than the one before it. No honest
    /// device writes that. The vector has not changed.
    BackInTime,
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
    /// Everything the sender has, in one or several parts. The devices go in
    /// ascending order.
    Have {
        known: VersionVector,
        is_last: bool,
    },
    Want(Vec<SeqRange>),
    /// The signatures are not checked yet: see [`SignedEvent::verify`].
    Events(Vec<SignedEvent>),
    Presence(Presence),
    /// Only between the computers of one person.
    Own(Own),
}

/// What the computers of one person tell each other. Friends never get it.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Own {
    /// The person is sitting at this one now.
    pub is_used: bool,
    /// Only the channels where something has changed.
    pub read: Vec<ReadMark>,
}

/// Up to this place in the channel nothing is new.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ReadMark {
    pub channel: ChannelId,
    pub until: OrderKey,
}

/// What the person is doing at this device right now. Every message tells all
/// of it, and nobody keeps it: when the connection ends, it is over.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Presence {
    /// Where they are writing a message.
    pub typing: Option<ChannelId>,
    pub room: Option<Seat>,
}

/// A place in a voice room.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Seat {
    pub channel: ChannelId,
    /// Another number every time the person comes in.
    pub take: u32,
    /// Cannot be heard.
    pub muted: bool,
    /// Does not hear the others.
    pub deaf: bool,
    pub screen: Option<Screen>,
    /// When the person came in, by the clock of the device. Of two computers
    /// of one person the one with the later seat stays.
    pub since_ms: u64,
}

/// The person shows their screen to whoever asks with [`crate::Ask::Screen`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Screen {
    /// Another number every time they begin to show it. The sound of the
    /// screen comes with it, as [`crate::Voice`].
    pub take: u32,
    /// What the computer plays can be heard too.
    pub sound: bool,
}

impl VersionVector {
    pub fn from_heads(heads: impl IntoIterator<Item = ((UserId, DeviceId), Head)>) -> Self {
        VersionVector(heads.into_iter().collect())
    }

    /// `None` if there are no events from this device.
    pub fn head(&self, author: &UserId, device: &DeviceId) -> Option<Head> {
        self.0.get(&(*author, *device)).copied()
    }

    /// Someone with several devices comes several times.
    pub fn authors(&self) -> impl Iterator<Item = UserId> {
        self.0.keys().map(|(author, _)| *author)
    }

    /// The devices that this person has written from.
    pub fn devices_of(&self, author: &UserId) -> impl Iterator<Item = (DeviceId, Head)> {
        let all = (*author, DeviceId([0; 32]))..=(*author, DeviceId([0xFF; 32]));
        self.0
            .range(all)
            .map(|((_, device), head)| (*device, *head))
    }

    /// Adds the next part of a long `Have`. Fails if the devices are not in
    /// order or if there are too many of them, so it cannot go on for ever.
    pub fn append(&mut self, mut part: VersionVector) -> Result<(), SyncError> {
        let last = self.0.last_key_value();
        let first = part.0.first_key_value();
        if last
            .zip(first)
            .is_some_and(|((last, _), (first, _))| last >= first)
        {
            return Err(SyncError::Malformed);
        }
        if self.0.len() + part.0.len() > MAX_KNOWN_DEVICES {
            return Err(SyncError::TooMany);
        }
        self.0.append(&mut part.0);
        Ok(())
    }

    /// Records an event, if it is the next one from its device.
    pub fn advance(&mut self, event: &VerifiedEvent) -> Advance {
        let key = (event.content.author, event.content.device);
        let ours = self.0.get(&key).copied();
        let (seq, have) = (event.content.seq, ours.map_or(0, |head| head.seq));
        if seq <= have {
            let same = seq < have || ours == Some(event.head());
            return if same {
                Advance::Duplicate
            } else {
                Advance::Fork
            };
        }
        if seq != have + 1 {
            return Advance::Gap { expected: have + 1 };
        }
        if event.content.prev != ours.map(|head| head.id) {
            return Advance::Fork;
        }
        if ours.is_some_and(|head| event.content.hlc <= head.hlc) {
            return Advance::BackInTime;
        }
        self.0.insert(key, event.head());
        Advance::Applied
    }

    /// Drops the devices for which `keep` is false.
    pub fn retain(&mut self, mut keep: impl FnMut(&UserId, &DeviceId) -> bool) {
        self.0.retain(|(user, device), _| keep(user, device));
    }

    /// Remembers that the peer has this event of a device, and so all before it.
    pub fn note(&mut self, event: &VerifiedEvent) {
        let log = (event.content.author, event.content.device);
        let head = self.0.entry(log).or_insert(event.head());
        if head.seq < event.content.seq {
            *head = event.head();
        }
    }

    /// What they have and we do not.
    pub fn missing_from(&self, theirs: &VersionVector) -> Vec<SeqRange> {
        let missing = theirs.0.iter().filter_map(|(&(author, device), theirs)| {
            let have = self.head(&author, &device).map_or(0, |head| head.seq);
            (theirs.seq > have).then(|| SeqRange {
                author,
                device,
                from: have.saturating_add(1),
                to: theirs.seq,
            })
        });
        missing.collect()
    }

    /// Devices whose last event has the same number here and there, but is not
    /// the same event. If the numbers differ, [`Advance::Fork`] tells instead.
    pub fn forks(&self, theirs: &VersionVector) -> Vec<(UserId, DeviceId)> {
        let forked = theirs.0.iter().filter(|(key, theirs)| {
            self.0
                .get(key)
                .is_some_and(|ours| ours.seq == theirs.seq && ours.id != theirs.id)
        });
        forked.map(|(key, _)| *key).collect()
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

    /// At least one message, even if we have nothing.
    pub fn have(ours: &VersionVector) -> Vec<SyncMsg> {
        let heads: Vec<_> = ours
            .0
            .iter()
            .map(|(device, head)| (*device, *head))
            .collect();
        let heads = &heads[..heads.len().min(MAX_KNOWN_DEVICES)];
        let count = heads.len().div_ceil(MAX_WANT_RANGES).max(1);
        let part = |n: usize| heads.iter().skip(n * MAX_WANT_RANGES).take(MAX_WANT_RANGES);
        let message = |n| SyncMsg::Have {
            known: VersionVector::from_heads(part(n).copied()),
            is_last: n + 1 == count,
        };
        (0..count).map(message).collect()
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
            SyncMsg::Hello { .. } | SyncMsg::Incompatible { .. } | SyncMsg::Presence(_) => false,
            SyncMsg::Have { known, is_last } => {
                let is_empty = known.0.is_empty() && !is_last;
                if is_empty || known.0.values().any(|head| head.seq == 0) {
                    return Err(SyncError::Malformed);
                }
                known.0.len() > MAX_WANT_RANGES
            }
            SyncMsg::Want(ranges) => {
                if ranges.iter().any(|r| r.from == 0 || r.from > r.to) {
                    return Err(SyncError::Malformed);
                }
                ranges.len() > MAX_WANT_RANGES
            }
            SyncMsg::Events(events) => events.len() > MAX_EVENTS_PER_BATCH,
            SyncMsg::Own(own) => own.read.len() > MAX_READ_MARKS,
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
    use crate::{Body, EventId, Hlc, PROTOCOL_VERSION, VerifiedEvent};

    fn head(seq: u64) -> Head {
        Head {
            seq,
            id: EventId([seq as u8; 32]),
            hlc: Hlc { ms: seq, c: 0 },
        }
    }

    fn vv(entries: &[((UserId, DeviceId), u64)]) -> VersionVector {
        VersionVector::from_heads(entries.iter().map(|&(key, seq)| (key, head(seq))))
    }

    /// A log of `count` events of one device.
    fn log(count: usize) -> Vec<VerifiedEvent> {
        let mut actor = Actor::new(1, 1);
        let emit = |_| actor.emit(GroupId([9; 32]), None, Body::ChannelDelete, 1_000);
        (0..count).map(emit).collect()
    }

    fn small_event() -> SignedEvent {
        Actor::new(1, 1).create_group(1_000).1.raw
    }

    fn event_with_body(size: usize) -> SignedEvent {
        let mut actor = Actor::new(1, 1);
        let event = actor.emit(GroupId([9; 32]), None, Body::ChannelDelete, 1_000);
        let poll = actor.alter(&event, |content, body| {
            content.kind = "poll.create".into();
            *body = vec![1; size];
        });
        poll.raw
    }

    fn hello(app: &str) -> SyncMsg {
        SyncMsg::Hello {
            version: PROTOCOL_VERSION,
            group: GroupId([9; 32]),
            app: app.into(),
            now_ms: 1_800_000_000_000,
        }
    }

    fn last_have(known: VersionVector) -> SyncMsg {
        SyncMsg::Have {
            known,
            is_last: true,
        }
    }

    fn own(marks: usize) -> SyncMsg {
        let id = EventId([1; 32]);
        let mark = ReadMark {
            channel: ChannelId(id),
            until: (Hlc { ms: 5, c: 0 }, id),
        };
        SyncMsg::Own(Own {
            is_used: false,
            read: vec![mark; marks],
        })
    }

    fn range(from: u64, to: u64) -> SeqRange {
        SeqRange {
            author: UserId([1; 32]),
            device: DeviceId([2; 32]),
            from,
            to,
        }
    }

    fn vector_of(count: usize) -> VersionVector {
        let entry = |i: usize| {
            let mut device = [0; 32];
            device[..8].copy_from_slice(&i.to_be_bytes());
            ((UserId([1; 32]), DeviceId(device)), head(1))
        };
        VersionVector((0..count).map(entry).collect())
    }

    #[test]
    fn advance_detects_duplicate_and_gap() {
        let log = log(3);
        let (a, d) = (log[0].content.author, log[0].content.device);
        let mut vv = VersionVector::default();
        assert_eq!(vv.advance(&log[1]), Advance::Gap { expected: 1 });
        assert_eq!(vv.head(&a, &d), None);
        assert_eq!(vv.advance(&log[0]), Advance::Applied);
        assert_eq!(vv.advance(&log[0]), Advance::Duplicate);
        assert_eq!(vv.advance(&log[2]), Advance::Gap { expected: 2 });
        assert_eq!(vv.head(&a, &d), Some(log[0].head()));
        assert_eq!(vv.advance(&log[1]), Advance::Applied);
        assert_eq!(vv.advance(&log[0]), Advance::Duplicate);
        assert_eq!(vv.head(&a, &d), Some(log[1].head()));
    }

    #[test]
    fn note_only_goes_forward() {
        let log = log(3);
        let who = (log[0].content.author, log[0].content.device);
        let mut vv = VersionVector::default();
        for (event, expected) in [(1, 1), (0, 1), (2, 2)] {
            vv.note(&log[event]);
            assert_eq!(vv.head(&who.0, &who.1), Some(log[expected].head()));
        }
    }

    /// A thief wants an event to look older than it is.
    #[test]
    fn device_cannot_go_back_in_time() {
        let g = GroupId([9; 32]);
        let mut actor = Actor::new(1, 1);
        let at = |ms, c| Hlc { ms, c };
        let first = actor.emit_at(g, None, Body::ChannelDelete, at(50_000, 3));
        let mut vv = VersionVector::default();
        assert_eq!(vv.advance(&first), Advance::Applied);
        for (ms, c) in [(4_500, 0), (50_000, 2), (50_000, 3)] {
            let mut thief = Actor::new(1, 1);
            thief.head = actor.head;
            let early = thief.emit_at(g, None, Body::ChannelDelete, at(ms, c));
            assert_eq!(vv.advance(&early), Advance::BackInTime);
        }
        let next = actor.emit_at(g, None, Body::ChannelDelete, at(50_000, 4));
        assert_eq!(vv.advance(&next), Advance::Applied);
    }

    /// The power went out before the database was written, and the device used
    /// the same number again.
    #[test]
    fn a_reused_number_is_noticed() {
        let g = GroupId([9; 32]);
        let mut actor = Actor::new(1, 1);
        let first = actor.emit(g, None, Body::ChannelDelete, 1_000);
        let saved = actor.head;
        let lost = actor.emit(g, None, Body::ChannelDelete, 2_000);
        actor.head = saved;
        let again = actor.emit(g, None, Body::ChannelDelete, 3_000);
        let after = actor.emit(g, None, Body::ChannelDelete, 4_000);
        let who = (actor.user.id(), actor.device.id());

        let (mut anya, mut gena) = (VersionVector::default(), VersionVector::default());
        for event in [&first, &lost] {
            assert_eq!(anya.advance(event), Advance::Applied);
        }
        for event in [&first, &again] {
            assert_eq!(gena.advance(event), Advance::Applied);
        }
        // Equal numbers: seen when the vectors are compared, or on delivery.
        assert_eq!(anya.forks(&gena), [who]);
        assert_eq!(gena.forks(&anya), [who]);
        assert_eq!(anya.advance(&again), Advance::Fork);
        // One of them is ahead: seen on the next event.
        assert_eq!(gena.advance(&after), Advance::Applied);
        assert_eq!(anya.forks(&gena), []);
        assert_eq!(anya.advance(&after), Advance::Fork);
        assert_eq!(anya.head(&who.0, &who.1), Some(lost.head()));
        assert_eq!(anya.forks(&anya), []);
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
            last_have(vector_of(3)),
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
        assert_eq!(bytes[..3], [0, 4, 1]);
        bytes[1] = 5;
        bytes.extend([1, 2, 3]);
        let SyncMsg::Hello { version, .. } = SyncMsg::decode(&bytes).unwrap() else {
            panic!("not a Hello");
        };
        assert_eq!(version.major, 5);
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
                last_have(vector_of(MAX_WANT_RANGES)),
                last_have(vector_of(MAX_WANT_RANGES + 1)),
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
            (
                own(MAX_READ_MARKS),
                own(MAX_READ_MARKS + 1),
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
    fn vector_entry_without_events_is_malformed() {
        let (a, d) = (UserId([1; 32]), DeviceId([2; 32]));
        let bytes = postcard::to_stdvec(&last_have(vv(&[((a, d), 0)]))).unwrap();
        assert_eq!(SyncMsg::decode(&bytes).unwrap_err(), SyncError::Malformed);
    }

    #[test]
    fn long_vector_goes_in_parts() {
        for (count, parts) in [
            (0, 1),
            (1, 1),
            (MAX_WANT_RANGES, 1),
            (MAX_WANT_RANGES + 1, 2),
            (3 * MAX_WANT_RANGES, 3),
        ] {
            let ours = vector_of(count);
            let messages = SyncMsg::have(&ours);
            assert_eq!(messages.len(), parts);
            let mut theirs = VersionVector::default();
            for (n, message) in messages.iter().enumerate() {
                let bytes = message.encode().unwrap();
                let Ok(SyncMsg::Have { known, is_last }) = SyncMsg::decode(&bytes) else {
                    panic!("not Have");
                };
                assert_eq!(is_last, n + 1 == parts);
                theirs.append(known).unwrap();
            }
            assert_eq!(theirs, ours);
        }
    }

    /// A peer could keep us listening to its list for ever.
    #[test]
    fn vector_in_parts_has_an_end() {
        let empty = SyncMsg::Have {
            known: VersionVector::default(),
            is_last: false,
        };
        assert_eq!(empty.encode().unwrap_err(), SyncError::Malformed);
        let mut theirs = vector_of(5);
        assert_eq!(theirs.append(vector_of(5)), Err(SyncError::Malformed));
        let mut all = vector_of(MAX_KNOWN_DEVICES);
        let one_more = vv(&[((UserId([2; 32]), DeviceId([0; 32])), 1)]);
        assert_eq!(all.append(one_more.clone()), Err(SyncError::TooMany));
        assert_eq!(theirs.append(one_more), Ok(()));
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
