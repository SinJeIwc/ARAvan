//! The history of one group: takes events in, decides what they are worth and
//! writes new ones. Knows nothing about the network.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use aravan_protocol::{
    Advance, Body, BodyError, ChannelId, DeviceId, EventContent, EventId, GroupId, Hlc, HlcClock,
    MAX_CLOCK_SKEW_MS, Reject, SeqRange, SignedEvent, TargetInfo, Timeline, UserId, Verdict,
    VerifiedEvent, VersionVector, is_control_kind,
};

use crate::identity::{Identity, IdentityError, random};
use crate::store::{Store, StoreError, Stored};

/// Limits on events of devices that nobody has let in yet.
pub const MAX_WAITING: usize = 512;
pub const MAX_WAITING_PER_DEVICE: usize = 64;
pub const MAX_WAITING_BYTES: usize = 4 * 1024 * 1024;

/// After [`Store`] the journal must not be used any more: what it has in
/// memory may be ahead of the disk.
///
/// [`Store`]: JournalError::Store
#[derive(Debug, thiserror::Error)]
pub enum JournalError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Identity(#[from] IdentityError),
    #[error("not allowed: {0}")]
    Rejected(Reject),
    #[error(transparent)]
    Body(#[from] BodyError),
    #[error("the event is larger than the protocol allows")]
    TooLarge,
    #[error("the message is not in the history")]
    UnknownTarget,
    #[error("this history belongs to another group")]
    OtherGroup,
}

/// What became of a batch of events.
#[derive(Debug, Default)]
pub struct Received {
    /// Everything that got into the history, also from the waiting room.
    pub new: Vec<VerifiedEvent>,
    /// Members, roles or devices may have changed.
    pub group_changed: bool,
    /// Something is missing before some of these events.
    pub incomplete: bool,
    /// Devices that used a number twice.
    pub forks: BTreeSet<(UserId, DeviceId)>,
    /// There were events that no honest peer sends.
    pub invalid: bool,
}

pub struct Journal {
    store: Store,
    group: GroupId,
    own: DeviceId,
    control: Vec<VerifiedEvent>,
    timeline: Timeline,
    have: VersionVector,
    clock: HlcClock,
    waiting: WaitingRoom,
}

impl Journal {
    /// A new group with the first channel.
    pub fn create(
        mut store: Store,
        identity: &Identity,
        name: &str,
        now_ms: u64,
    ) -> Result<Journal, JournalError> {
        let mut nonce = [0; 16];
        nonce.copy_from_slice(&random()?[..16]);
        let mut clock = HlcClock::new();
        let founded = clock.tick(now_ms);
        let device = identity.device.id();
        let group = GroupId::derive(identity.user.id(), device, founded, nonce);
        let create = Body::GroupCreate {
            nonce,
            name: name.into(),
            cert: identity.user.certify(group, device),
        };
        create.encode()?;
        // One step, so that a power loss does not leave a group half founded.
        store.begin()?;
        let mut journal = Journal::empty(store, group, device)?;
        journal.clock = clock;
        journal.write_at(identity, None, create, founded)?;
        let general = Body::ChannelCreate {
            name: "общий".into(),
            kind: aravan_protocol::ChannelKind::Text,
        };
        journal.write(identity, None, general, now_ms)?;
        journal.store.commit()?;
        Ok(journal)
    }

    /// A group we are about to join: nothing is known but its id.
    pub fn empty(mut store: Store, group: GroupId, own: DeviceId) -> Result<Journal, JournalError> {
        if store.group()?.is_some_and(|other| other != group) {
            return Err(JournalError::OtherGroup);
        }
        store.set_group(group)?;
        Journal::load_from(store, group, own, 0)
    }

    /// The history of a previous run, `None` if there is no group in it.
    pub fn open(store: Store, own: DeviceId, now_ms: u64) -> Result<Option<Journal>, JournalError> {
        match store.group()? {
            Some(group) => Journal::load_from(store, group, own, now_ms).map(Some),
            None => Ok(None),
        }
    }

    fn load_from(
        store: Store,
        group: GroupId,
        own: DeviceId,
        now_ms: u64,
    ) -> Result<Journal, JournalError> {
        let last_own = store.last_own(&own)?;
        let mut clock = HlcClock::resume(last_own.map(|e| e.content.hlc).unwrap_or_default());
        // New events come after everything we have already seen.
        if let Some(seen) = store.latest_until(now_ms.saturating_add(MAX_CLOCK_SKEW_MS))? {
            clock.observe(seen.content.hlc, now_ms);
        }
        let control = store.control_events()?;
        Ok(Journal {
            timeline: Timeline::build(group, &control),
            have: store.heads()?,
            waiting: WaitingRoom::default(),
            store,
            group,
            own,
            control,
            clock,
        })
    }

    pub fn group(&self) -> GroupId {
        self.group
    }

    pub fn timeline(&self) -> &Timeline {
        &self.timeline
    }

    pub fn have(&self) -> &VersionVector {
        &self.have
    }

    /// What we tell others we have. A device that turned out to be a stranger
    /// stays on our disk, but we do not spread its events.
    pub fn offer(&self) -> VersionVector {
        let mut offer = self.have.clone();
        offer.retain(|user, device| *device == self.own || self.timeline.belongs(user, device));
        offer
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Number of events whose devices nobody has let in yet.
    pub fn waiting(&self) -> usize {
        self.waiting.count
    }

    /// Whether to talk to this device at all: it belongs to a member and is
    /// not revoked.
    pub fn is_welcome(&self, device: &DeviceId) -> bool {
        let mut members = self.timeline.members().values();
        members.any(|member| member.devices.get(device) == Some(&None))
    }

    /// Devices of the members, without the revoked ones.
    pub fn active_devices(&self) -> Vec<DeviceId> {
        let members = self.timeline.members().values();
        let devices = members.flat_map(|member| &member.devices);
        let active = devices.filter(|(_, last_valid_seq)| last_valid_seq.is_none());
        active.map(|(device, _)| *device).collect()
    }

    /// Ids of the events in these ranges, in the order to send them.
    pub fn outgoing(&self, ranges: &[SeqRange]) -> Result<Vec<EventId>, JournalError> {
        Ok(self.store.ids_in(ranges)?)
    }

    pub fn load(&self, ids: &[EventId]) -> Result<Vec<SignedEvent>, JournalError> {
        let mut events = vec![];
        for id in ids {
            events.extend(self.store.event(id)?.map(|(event, _)| event.raw));
        }
        Ok(events)
    }

    /// Signs an event and saves it. When this returns, the event is on the
    /// disk and may be sent.
    pub fn write(
        &mut self,
        identity: &Identity,
        channel: Option<ChannelId>,
        body: Body,
        now_ms: u64,
    ) -> Result<VerifiedEvent, JournalError> {
        let hlc = self.clock.tick(now_ms);
        self.write_at(identity, channel, body, hlc)
    }

    fn write_at(
        &mut self,
        identity: &Identity,
        channel: Option<ChannelId>,
        body: Body,
        hlc: Hlc,
    ) -> Result<VerifiedEvent, JournalError> {
        let (user, device) = (identity.user.id(), identity.device.id());
        debug_assert_eq!(device, self.own);
        let last = self.have.head(&user, &device);
        let content = EventContent::new(self.group, user, device, last, hlc, channel, &body)?;
        let event = SignedEvent::sign(&content, &identity.device)
            .and_then(SignedEvent::trusted)
            .map_err(|_| JournalError::TooLarge)?;
        self.check_own(&event)?;

        self.store.begin()?;
        let mut out = Received::default();
        self.append(event.clone(), &mut out)?;
        self.settle(&mut out)?;
        self.judge(&out)?;
        self.store.commit()?;
        Ok(event)
    }

    /// Refuses an event that the other members would reject.
    fn check_own(&self, event: &VerifiedEvent) -> Result<(), JournalError> {
        let verdict = if is_control_kind(&event.content.kind) {
            let mut control = self.control.clone();
            control.push(event.clone());
            Timeline::build(self.group, &control).verdict(event, None)
        } else {
            self.verdict(event)?
        };
        match verdict {
            Verdict::Accept | Verdict::AcceptHidden => Ok(()),
            Verdict::NeedTarget(_) => Err(JournalError::UnknownTarget),
            Verdict::Reject(reason) => Err(JournalError::Rejected(reason)),
        }
    }

    /// Takes events from a peer, in any order and any number of times.
    pub fn receive(
        &mut self,
        events: Vec<SignedEvent>,
        now_ms: u64,
    ) -> Result<Received, JournalError> {
        let mut out = Received::default();
        let mut waited = BTreeSet::new();
        self.store.begin()?;
        for raw in events {
            let event = match raw.verify() {
                Ok(event) if event.content.group == self.group => event,
                _ => {
                    out.invalid = true;
                    continue;
                }
            };
            self.clock.observe(event.content.hlc, now_ms);
            let log = (event.content.author, event.content.device);
            if self.timeline.belongs(&log.0, &log.1) {
                self.append(event, &mut out)?;
            } else {
                let control = is_control_kind(&event.content.kind);
                self.waiting.add(event);
                waited.insert(log);
                if control {
                    self.settle(&mut out)?;
                }
            }
        }
        self.judge(&out)?;
        self.store.commit()?;
        out.incomplete |= waited.iter().any(|log| self.waiting.logs.contains_key(log));
        out.new.sort_by_key(VerifiedEvent::order_key);
        Ok(out)
    }

    /// Adds an event to the log of its device, if it is the next one there.
    fn append(&mut self, event: VerifiedEvent, out: &mut Received) -> Result<(), JournalError> {
        match self.have.advance(&event) {
            Advance::Applied => {}
            Advance::Duplicate => return Ok(()),
            Advance::Gap { .. } => {
                out.incomplete = true;
                return Ok(());
            }
            Advance::Fork => {
                out.forks
                    .insert((event.content.author, event.content.device));
                return Ok(());
            }
        }
        self.store.insert(&event, Stored::Waiting)?;
        out.new.push(event.clone());
        if is_control_kind(&event.content.kind) {
            self.control.push(event);
            self.timeline = Timeline::build(self.group, &self.control);
            out.group_changed = true;
            self.settle(out)?;
        }
        Ok(())
    }

    /// Moves logs from the waiting room into the history, if their devices are
    /// let in by what we have together with what waits.
    fn settle(&mut self, out: &mut Received) -> Result<(), JournalError> {
        if self.waiting.logs.is_empty() {
            return Ok(());
        }
        let mut control = self.control.clone();
        let mut ready: BTreeMap<_, Vec<VerifiedEvent>> = BTreeMap::new();
        for (log, events) in &self.waiting.logs {
            // Only what continues our history: an event after a gap must not
            // let anyone in.
            let mut have = self.have.clone();
            let known = have.head(&log.0, &log.1).map_or(0, |head| head.seq);
            let run: Vec<_> = events
                .range(known + 1..)
                .map(|(_, event)| event)
                .take_while(|event| have.advance(event) == Advance::Applied)
                .cloned()
                .collect();
            let is_control = |e: &&VerifiedEvent| is_control_kind(&e.content.kind);
            control.extend(run.iter().filter(is_control).cloned());
            ready.insert(*log, run);
        }
        let trial = Timeline::build(self.group, &control);
        ready.retain(|log, run| !run.is_empty() && trial.belongs(&log.0, &log.1));
        if ready.is_empty() {
            return Ok(());
        }
        for (log, run) in ready {
            // The rest comes after a gap: it will be asked for again.
            let last = run.last().map(|event| event.content.seq);
            out.incomplete |= last < self.waiting.last_seq(&log);
            self.waiting.remove(&log);
            for event in run {
                self.have.advance(&event);
                self.store.insert(&event, Stored::Waiting)?;
                if is_control_kind(&event.content.kind) {
                    self.control.push(event.clone());
                    out.group_changed = true;
                }
                out.new.push(event);
            }
        }
        self.timeline = Timeline::build(self.group, &self.control);
        // They may have let in someone else.
        self.settle(out)
    }

    /// Decides what the new events are worth. A change in the group may also
    /// change what the old ones are worth.
    fn judge(&mut self, out: &Received) -> Result<(), JournalError> {
        let mut changes = vec![];
        let mut failed = None;
        if out.group_changed {
            self.store.for_each(|event, old| {
                match self.stored(&event) {
                    Ok(new) if new != old => changes.push((event.id, new)),
                    Ok(_) => {}
                    Err(e) => failed = Some(e),
                };
            })?;
        } else {
            for event in &out.new {
                changes.push((event.id, self.stored(event)?));
                for waiting in self.store.waiting_for(&event.id)? {
                    changes.push((waiting.id, self.stored(&waiting)?));
                }
            }
        }
        if let Some(e) = failed {
            return Err(e);
        }
        Ok(self.store.set_statuses(&changes)?)
    }

    fn stored(&self, event: &VerifiedEvent) -> Result<Stored, JournalError> {
        Ok(match self.verdict(event)? {
            Verdict::Accept => Stored::Accepted,
            Verdict::AcceptHidden => Stored::Hidden,
            Verdict::NeedTarget(_) => Stored::Waiting,
            Verdict::Reject(_) => Stored::Rejected,
        })
    }

    fn verdict(&self, event: &VerifiedEvent) -> Result<Verdict, JournalError> {
        match self.timeline.verdict(event, None) {
            Verdict::NeedTarget(target) => {
                let target = self.store.event(&target)?.map(|(target, _)| TargetInfo {
                    author: target.content.author,
                });
                Ok(self.timeline.verdict(event, target.as_ref()))
            }
            verdict => Ok(verdict),
        }
    }
}

/// Events of devices that nobody has let in yet: their admission may still be
/// on its way. Lost on restart, which is safe: we never said we have them.
#[derive(Default)]
struct WaitingRoom {
    logs: BTreeMap<(UserId, DeviceId), BTreeMap<u64, VerifiedEvent>>,
    /// The logs from the oldest to the newest.
    order: VecDeque<(UserId, DeviceId)>,
    count: usize,
    bytes: usize,
}

impl WaitingRoom {
    fn add(&mut self, event: VerifiedEvent) {
        let log = (event.content.author, event.content.device);
        let events = self.logs.entry(log).or_insert_with(|| {
            self.order.push_back(log);
            BTreeMap::new()
        });
        // The first events of a log matter most: they ask to let the device in.
        if events.contains_key(&event.content.seq) {
            return;
        }
        self.count += 1;
        self.bytes += event.raw.content.len();
        events.insert(event.content.seq, event);
        if events.len() > MAX_WAITING_PER_DEVICE
            && let Some((_, last)) = events.pop_last()
        {
            self.count -= 1;
            self.bytes -= last.raw.content.len();
        }
        while (self.count > MAX_WAITING || self.bytes > MAX_WAITING_BYTES) && self.order.len() > 1 {
            let oldest = self.order[0];
            self.remove(&oldest);
        }
    }

    fn last_seq(&self, log: &(UserId, DeviceId)) -> Option<u64> {
        let (seq, _) = self.logs.get(log)?.last_key_value()?;
        Some(*seq)
    }

    fn remove(&mut self, log: &(UserId, DeviceId)) {
        for event in self.logs.remove(log).unwrap_or_default().into_values() {
            self.count -= 1;
            self.bytes -= event.raw.content.len();
        }
        self.order.retain(|other| other != log);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aravan_protocol::testkit::{Actor, two_member_group};
    use aravan_protocol::{
        Admission, ChannelKind, EventId, Hlc, Reject, Role, Ticket, VerifiedEvent,
    };
    use proptest::prelude::*;

    const CHANNEL: Option<ChannelId> = Some(ChannelId(EventId([7; 32])));
    const NOW: u64 = 1_000_000;

    fn message(text: &str) -> Body {
        Body::MessageCreate {
            text: text.into(),
            reply_to: None,
            mentions: vec![],
            attachments: vec![],
        }
    }

    fn identity(actor: &Actor) -> Identity {
        Identity {
            user: actor.user.clone(),
            device: actor.device.clone(),
        }
    }

    fn watcher(group: GroupId) -> Journal {
        let store = Store::open_in_memory().unwrap();
        Journal::empty(store, group, DeviceId([0xEE; 32])).unwrap()
    }

    fn raws(events: &[VerifiedEvent]) -> Vec<SignedEvent> {
        events.iter().map(|e| e.raw.clone()).collect()
    }

    fn give(journal: &mut Journal, events: &[VerifiedEvent]) -> Received {
        journal.receive(raws(events), NOW).unwrap()
    }

    fn ids(events: &[VerifiedEvent]) -> Vec<EventId> {
        events.iter().map(|e| e.id).collect()
    }

    fn status(journal: &Journal, event: &VerifiedEvent) -> Option<Stored> {
        let found = journal.store().event(&event.id).unwrap();
        found.map(|(_, status)| status)
    }

    fn statuses(journal: &Journal) -> Vec<(EventId, Stored)> {
        let mut all = vec![];
        let store = journal.store();
        store
            .for_each(|e, status| all.push((e.id, status)))
            .unwrap();
        all
    }

    /// Brings `to` everything that `from` has, the way a session does.
    fn sync(from: &Journal, to: &mut Journal) {
        loop {
            let missing = to.have().missing_from(from.have());
            if missing.is_empty() {
                return;
            }
            let before = to.have().clone();
            for ids in from.outgoing(&missing).unwrap().chunks(7) {
                to.receive(from.load(ids).unwrap(), NOW).unwrap();
            }
            assert_ne!(&before, to.have(), "no progress");
        }
    }

    #[test]
    fn new_group_has_a_founder_and_a_channel() {
        let anya = identity(&Actor::new(1, 1));
        let store = Store::open_in_memory().unwrap();
        let journal = Journal::create(store, &anya, "Друзья", NOW).unwrap();
        let members = journal.timeline().members();
        assert_eq!(members[&anya.user.id()].role, Role::Admin);
        assert!(journal.is_welcome(&anya.device.id()));
        let kinds: Vec<String> = statuses(&journal)
            .iter()
            .map(|(id, _)| journal.store().event(id).unwrap().unwrap().0)
            .map(|e| e.content.kind)
            .collect();
        assert_eq!(kinds, ["group.create", "channel.create"]);
    }

    /// If the power goes out right after a message is sent, its number must
    /// not be used again.
    #[test]
    fn event_is_on_disk_before_it_is_returned() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.db");
        let anya = identity(&Actor::new(1, 1));
        let mut journal =
            Journal::create(Store::open(&path).unwrap(), &anya, "Друзья", NOW).unwrap();
        let first = journal.write(&anya, CHANNEL, message("раз"), NOW).unwrap();
        // A second connection sees only what is committed.
        let copy = Store::open(&path).unwrap();
        assert_eq!(copy.event(&first.id).unwrap().unwrap().0, first);
        drop((journal, copy));

        let store = Store::open(&path).unwrap();
        let mut journal = Journal::open(store, anya.device.id(), 0).unwrap().unwrap();
        let second = journal.write(&anya, CHANNEL, message("два"), 0).unwrap();
        assert_eq!(second.content.seq, first.content.seq + 1);
        assert_eq!(second.content.prev, Some(first.id));
        assert!(second.order_key() > first.order_key());
    }

    #[test]
    fn answer_after_a_restart_comes_after_the_question() {
        let (group, anya, mut borya, events) = two_member_group();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.db");
        let own = anya.device.id();
        let mut journal = Journal::empty(Store::open(&path).unwrap(), group, own).unwrap();
        give(&mut journal, &events);
        // The clock of Borya is half a minute ahead.
        let question = borya.emit(group, CHANNEL, message("?"), NOW + 30_000);
        give(&mut journal, std::slice::from_ref(&question));
        drop(journal);
        let store = Store::open(&path).unwrap();
        let mut journal = Journal::open(store, own, NOW).unwrap().unwrap();
        let answer = journal.write(&identity(&anya), CHANNEL, message("!"), NOW);
        assert!(answer.unwrap().order_key() > question.order_key());
    }

    #[test]
    fn open_without_a_group_is_none() {
        let store = Store::open_in_memory().unwrap();
        let journal = Journal::open(store, DeviceId([1; 32]), NOW).unwrap();
        assert!(journal.is_none());
    }

    #[test]
    fn write_refuses_what_others_would_reject() {
        let (group, mut anya, borya, mut events) = two_member_group();
        let suspend = Body::MemberSuspend {
            user: borya.user.id(),
            suspended: true,
        };
        events.push(anya.emit(group, None, suspend, 4_000));
        let store = Store::open_in_memory().unwrap();
        let mut journal = Journal::empty(store, group, borya.device.id()).unwrap();
        give(&mut journal, &events);
        let before = statuses(&journal);
        let borya = identity(&borya);
        let refused = |r: Result<_, JournalError>| match r {
            Err(JournalError::Rejected(reason)) => reason,
            _ => panic!("not refused"),
        };
        let said = journal.write(&borya, CHANNEL, message("эй"), NOW);
        assert_eq!(refused(said), Reject::Suspended);
        let user = anya.user.id();
        let removed = journal.write(&borya, None, Body::MemberRemove { user }, NOW);
        assert_eq!(refused(removed), Reject::Suspended);
        assert_eq!(statuses(&journal), before);
        assert_eq!(journal.have(), &journal.store().heads().unwrap());
    }

    #[test]
    fn events_of_a_newcomer_wait_for_their_admission() {
        let (group, mut anya, _, events) = two_member_group();
        let mut vasya = Actor::new(3, 3);
        let user = vasya.user.id();
        let via = Admission::ByAdmin;
        let added = anya.emit(group, None, Body::MemberAdd { user, via }, 4_000);
        let device = vasya.add_device(group, 5_000);
        let said = vasya.emit(group, CHANNEL, message("привет"), 6_000);

        let mut journal = watcher(group);
        give(&mut journal, &events);
        for early in [&said, &device] {
            let received = give(&mut journal, std::slice::from_ref(early));
            assert!(received.new.is_empty() && received.incomplete);
            assert_eq!(status(&journal, early), None);
        }
        let received = give(&mut journal, std::slice::from_ref(&added));
        assert_eq!(ids(&received.new), ids(&[added, device, said.clone()]));
        assert!(received.group_changed);
        assert_eq!(status(&journal, &said), Some(Stored::Accepted));
    }

    /// Gena lost the race for an invite: their first event is refused for good,
    /// but it is a link in the chain of the later ones.
    #[test]
    fn refused_device_is_stored_once_it_registers() {
        let (group, mut anya, _, mut events) = two_member_group();
        let mut gena = Actor::new(4, 4);
        let refused = gena.add_device(group, 4_000);
        let (user, via) = (gena.user.id(), Admission::ByAdmin);
        events.push(anya.emit(group, None, Body::MemberAdd { user, via }, 5_000));
        let device = gena.add_device(group, 6_000);
        let mut journal = watcher(group);
        give(&mut journal, std::slice::from_ref(&refused));
        assert_eq!(status(&journal, &refused), None);
        // Now Gena is known, and what they wrote belongs in the history.
        give(&mut journal, &events);
        assert_eq!(status(&journal, &refused), Some(Stored::Rejected));
        assert!(!journal.is_welcome(&gena.device.id()));
        give(&mut journal, std::slice::from_ref(&device));
        assert_eq!(status(&journal, &refused), Some(Stored::Rejected));
        assert_eq!(status(&journal, &device), Some(Stored::Accepted));
        assert!(journal.is_welcome(&gena.device.id()));
    }

    /// Anya removes Borya while he restores himself through someone who has not
    /// heard of it. His new device is refused, but his word about the old one
    /// has to count for everyone, whatever they hear first.
    #[test]
    fn revocation_from_a_refused_device_counts_for_everyone() {
        let (group, mut anya, mut borya, mut events) = two_member_group();
        let kept = borya.emit(group, CHANNEL, message("это я"), 4_000);
        let thief = borya.emit(group, CHANNEL, message("а это вор"), 4_500);
        events.extend([kept.clone(), thief.clone()]);
        let user = borya.user.id();
        let removed = anya.emit(group, None, Body::MemberRemove { user }, 5_000);
        let mut new = Actor::new(2, 5);
        let (device, last_valid_seq) = (borya.device.id(), kept.content.seq);
        let sig = new.user.sign_revocation(group, device, last_valid_seq);
        let revoke = Body::DeviceRevoke {
            device,
            last_valid_seq,
            owner_sig: Some(sig),
        };
        let recovery = [
            new.add_device(group, 5_100),
            new.emit(group, None, revoke, 5_200),
        ];

        let (mut a, mut b) = (watcher(group), watcher(group));
        give(&mut a, &events);
        give(&mut a, std::slice::from_ref(&removed));
        give(&mut a, &recovery);
        give(&mut b, &events);
        give(&mut b, &recovery);
        give(&mut b, &[removed]);
        assert_eq!(status(&a, &kept), Some(Stored::Accepted));
        assert_eq!(status(&a, &thief), Some(Stored::Rejected));
        assert_eq!(statuses(&a), statuses(&b));
        assert_eq!(a.offer(), b.offer());
    }

    /// Two members let in two people with one invite. Whoever loses is a
    /// stranger again, and nobody spreads what they wrote.
    #[test]
    fn events_of_the_loser_of_an_invite_race_are_not_offered() {
        let (group, mut anya, mut borya, events) = two_member_group();
        let issued = Hlc { ms: 3_500, c: 0 };
        let ticket = Ticket::new(&anya.user, group, issued, vec![], [5; 32]).unwrap();
        let join = |admits: &mut Actor, who: &Actor, now| {
            let (user, invite) = (who.user.id(), ticket.invite.clone());
            let secret = ticket.secret;
            let via = Admission::Invite { invite, secret };
            admits.emit(group, None, Body::MemberAdd { user, via }, now)
        };
        let (vasya, mut gena) = (Actor::new(3, 3), Actor::new(4, 4));
        let first = join(&mut anya, &vasya, 4_000);
        let second = join(&mut borya, &gena, 4_001);
        let device = gena.add_device(group, 4_100);
        let mut journal = watcher(group);
        give(&mut journal, &events);
        give(&mut journal, &[second, device]);
        let log = (gena.user.id(), gena.device.id());
        assert!(journal.offer().head(&log.0, &log.1).is_some());
        give(&mut journal, &[first]);
        assert!(journal.offer().head(&log.0, &log.1).is_none());
    }

    #[test]
    fn stranger_does_not_enter_the_vector() {
        let (group, _, borya, events) = two_member_group();
        let mut journal = watcher(group);
        give(&mut journal, &events);
        let have = journal.have().clone();
        for i in 0..1_000u32 {
            let mut seed = [0xAA; 32];
            seed[..4].copy_from_slice(&i.to_be_bytes());
            let device = aravan_protocol::DeviceKey::from_seed(seed);
            // Under the name of a real member.
            let user = borya.user.clone();
            let mut stranger = Actor {
                user,
                device,
                ..Actor::new(1, 1)
            };
            let said = stranger.emit(group, CHANNEL, message("спам"), 7_000);
            give(&mut journal, &[said]);
        }
        assert_eq!(journal.have(), &have);
        assert_eq!(statuses(&journal).len(), events.len());
        assert!(journal.waiting() <= MAX_WAITING);
    }

    #[test]
    fn one_device_cannot_fill_the_whole_buffer() {
        let (group, ..) = two_member_group();
        let mut journal = watcher(group);
        let mut noisy = Actor::new(3, 3);
        let noise: Vec<_> = (0..200)
            .map(|_| noisy.emit(group, CHANNEL, message("м"), 7_000))
            .collect();
        give(&mut journal, &noise);
        assert_eq!(journal.waiting(), MAX_WAITING_PER_DEVICE);
    }

    #[test]
    fn late_control_event_changes_old_verdicts() {
        let (group, mut anya, mut borya, events) = two_member_group();
        let body = Body::MemberSuspend {
            user: borya.user.id(),
            suspended: true,
        };
        let suspended = anya.emit(group, None, body, 5_000);
        let said = borya.emit(group, CHANNEL, message("эй"), 6_000);
        let mut journal = watcher(group);
        give(&mut journal, &events);
        give(&mut journal, std::slice::from_ref(&said));
        assert_eq!(status(&journal, &said), Some(Stored::Accepted));
        let received = give(&mut journal, &[suspended]);
        assert!(received.group_changed);
        assert_eq!(status(&journal, &said), Some(Stored::Rejected));
    }

    #[test]
    fn edit_waits_for_its_message() {
        let (group, mut anya, mut borya, events) = two_member_group();
        let said = borya.emit(group, CHANNEL, message("превет"), 4_000);
        let target = said.id;
        let delete = anya.emit(group, CHANNEL, Body::MessageDelete { target }, 5_000);
        let text = "привет".to_string();
        let foreign = anya.emit(group, CHANNEL, Body::MessageEdit { target, text }, 6_000);
        let mut journal = watcher(group);
        give(&mut journal, &events);
        give(&mut journal, &[delete.clone(), foreign.clone()]);
        assert_eq!(status(&journal, &delete), Some(Stored::Waiting));
        assert_eq!(status(&journal, &foreign), Some(Stored::Waiting));
        give(&mut journal, &[said]);
        assert_eq!(status(&journal, &delete), Some(Stored::Accepted));
        assert_eq!(status(&journal, &foreign), Some(Stored::Rejected));
    }

    #[test]
    fn reused_number_is_reported_as_a_fork() {
        let (group, _, mut borya, events) = two_member_group();
        let saved = borya.head;
        let first = borya.emit(group, CHANNEL, message("раз"), 4_000);
        borya.head = saved;
        let second = borya.emit(group, CHANNEL, message("два"), 5_000);
        let mut journal = watcher(group);
        give(&mut journal, &events);
        assert!(
            give(&mut journal, std::slice::from_ref(&first))
                .forks
                .is_empty()
        );
        let received = give(&mut journal, std::slice::from_ref(&second));
        let who = (borya.user.id(), borya.device.id());
        assert_eq!(Vec::from_iter(received.forks), [who]);
        assert_eq!(status(&journal, &first), Some(Stored::Accepted));
        assert_eq!(status(&journal, &second), None);
    }

    #[test]
    fn gaps_duplicates_and_garbage() {
        let (group, _, mut borya, events) = two_member_group();
        let mut journal = watcher(group);
        give(&mut journal, &events);
        let again = give(&mut journal, &events);
        assert!(again.new.is_empty() && !again.incomplete && !again.group_changed);

        let _lost = borya.emit(group, CHANNEL, message("раз"), 4_000);
        let after = borya.emit(group, CHANNEL, message("два"), 5_000);
        let gap = give(&mut journal, &[after]);
        assert!(gap.new.is_empty() && gap.incomplete);

        let mut forged = events[1].raw.clone();
        forged.content[40] ^= 1;
        let bad = journal.receive(vec![forged], NOW).unwrap();
        assert!(bad.invalid && bad.new.is_empty());
        let mut elsewhere = Actor::new(2, 2);
        let foreign = elsewhere.emit(GroupId([0; 32]), CHANNEL, message("м"), 4_000);
        assert!(give(&mut journal, &[foreign]).invalid);
    }

    #[test]
    fn removed_and_revoked_devices_are_not_welcome() {
        let (group, mut anya, borya, events) = two_member_group();
        let mut journal = watcher(group);
        give(&mut journal, &events);
        let device = borya.device.id();
        assert!(journal.is_welcome(&device));
        assert!(!journal.is_welcome(&DeviceId([9; 32])));
        let mut other = watcher(group);
        give(&mut other, &events);

        let body = Body::DeviceRevoke {
            device,
            last_valid_seq: 1,
            owner_sig: None,
        };
        let saved = anya.head;
        give(&mut journal, &[anya.emit(group, None, body, 4_000)]);
        assert!(!journal.is_welcome(&device));
        anya.head = saved;
        let user = borya.user.id();
        let removed = anya.emit(group, None, Body::MemberRemove { user }, 4_000);
        give(&mut other, &[removed]);
        assert!(!other.is_welcome(&device));
    }

    /// 5 people, 40 events: joins, an invite, roles, a suspension, a revoked
    /// device, messages with edits and deletions, a wrong clock.
    fn busy_group() -> (GroupId, Vec<VerifiedEvent>) {
        let (group, mut anya, mut borya, mut all) = two_member_group();
        let mut others: Vec<Actor> = (3..6).map(|i| Actor::new(i, i)).collect();
        let issued = Hlc { ms: 3_500, c: 0 };
        let ticket = Ticket::new(&anya.user, group, issued, vec![], [5; 32]).unwrap();
        let mut now = 4_000;
        for (i, other) in others.iter_mut().enumerate() {
            let via = match i {
                0 => Admission::Invite {
                    invite: ticket.invite.clone(),
                    secret: ticket.secret,
                },
                _ => Admission::ByAdmin,
            };
            let user = other.user.id();
            let admits = if i == 0 { &mut borya } else { &mut anya };
            all.push(admits.emit(group, None, Body::MemberAdd { user, via }, now));
            all.push(other.add_device(group, now + 10));
            now += 100;
        }
        let kind = ChannelKind::Text;
        let name = "игры".to_string();
        all.push(anya.emit(group, None, Body::ChannelCreate { name, kind }, now));
        let mut said: Vec<EventId> = vec![];
        for round in 0..6u64 {
            for (i, other) in others.iter_mut().enumerate() {
                now += 50;
                let wrong_clock = if i == 2 { 40_000 } else { 0 };
                let event = other.emit(group, CHANNEL, message("м"), now + wrong_clock);
                said.push(event.id);
                all.push(event);
            }
            let target = said[(round * 3) as usize];
            let body = match round {
                0 => Body::MessageDelete { target },
                1 => Body::MemberSuspend {
                    user: others[1].user.id(),
                    suspended: true,
                },
                2 => Body::MemberRole {
                    user: borya.user.id(),
                    role: Role::Admin,
                },
                3 => Body::DeviceRevoke {
                    device: others[0].device.id(),
                    last_valid_seq: 4,
                    owner_sig: None,
                },
                4 => Body::MemberSuspend {
                    user: others[1].user.id(),
                    suspended: false,
                },
                _ => Body::MemberRemove {
                    user: others[2].user.id(),
                },
            };
            let channel = matches!(body, Body::MessageDelete { .. })
                .then_some(CHANNEL)
                .flatten();
            all.push(anya.emit(group, channel, body, now));
            let (target, text) = (said[round as usize], "правка".to_string());
            let author = &mut others[round as usize % 3];
            all.push(author.emit(group, CHANNEL, Body::MessageEdit { target, text }, now));
        }
        (group, all)
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]
        #[test]
        fn journals_converge_in_any_delivery_order(
            order in Just((0..busy_group().1.len()).collect::<Vec<_>>()).prop_shuffle(),
            batch in 1usize..9,
        ) {
            let (group, all) = busy_group();
            prop_assert!(all.len() >= 35);
            let mut expected = watcher(group);
            give(&mut expected, &all);
            prop_assert_eq!(statuses(&expected).len(), all.len());

            let shuffled: Vec<_> = order.iter().map(|&i| all[i].clone()).collect();
            let mut journal = watcher(group);
            for part in shuffled.chunks(batch) {
                give(&mut journal, part);
                give(&mut journal, &part[..1]);
            }
            sync(&expected, &mut journal);
            prop_assert_eq!(journal.have(), expected.have());
            prop_assert_eq!(statuses(&journal), statuses(&expected));
            prop_assert_eq!(journal.timeline().members(), expected.timeline().members());

            // The same after a restart.
            let own = DeviceId([0xEE; 32]);
            let Journal { store, .. } = journal;
            let journal = Journal::open(store, own, NOW).unwrap().unwrap();
            prop_assert_eq!(journal.have(), expected.have());
            prop_assert_eq!(journal.timeline().members(), expected.timeline().members());
        }
    }

    /// A newcomer understands everything on the first pass, because the events
    /// come in the order of the protocol and not device by device.
    #[test]
    fn newcomer_gets_the_history_in_one_pass() {
        let (group, all) = busy_group();
        let mut full = watcher(group);
        give(&mut full, &all);
        let mut newcomer = watcher(group);
        let missing = newcomer.have().missing_from(full.have());
        for ids in full.outgoing(&missing).unwrap().chunks(5) {
            let received = newcomer.receive(full.load(ids).unwrap(), NOW).unwrap();
            assert!(!received.incomplete);
        }
        assert_eq!(newcomer.have(), full.have());
        assert_eq!(statuses(&newcomer), statuses(&full));
    }
}
