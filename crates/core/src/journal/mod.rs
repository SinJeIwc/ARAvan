//! The history of one group: takes events in, decides what they are worth and
//! writes new ones. Knows nothing about the network.

mod roles;
mod strays;
mod waiting;

use std::collections::{BTreeMap, BTreeSet};

use aravan_protocol::{
    Admission, Advance, Body, BodyError, ChannelId, ChannelKind, ChannelLook, DeviceId,
    EventContent, EventId, GroupId, Head, Hlc, HlcClock, MAX_CLOCK_SKEW_MS, MAX_DEVICES,
    PROTOCOL_VERSION, Reject, Rejudge, Role, SALT_BYTES, Seen, SeqRange, SignedEvent, TargetInfo,
    Timeline, UserId, UserKey, Verdict, VerifiedEvent, VersionVector, is_control_kind,
};

use crate::identity::{Founding, Identity, IdentityError, random};
use crate::store::{Store, StoreError, Stored};
use crate::view::clean_line;
pub use roles::{RoleChange, Roles};
use waiting::WaitingRoom;
pub use waiting::{MAX_WAITING, MAX_WAITING_BYTES, MAX_WAITING_PER_DEVICE};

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
    /// Two of them may leave at the same moment, so the rules do not forbid it.
    #[error("the group would be left without an admin")]
    LastAdmin,
    #[error(transparent)]
    Body(#[from] BodyError),
    #[error("the event is larger than the protocol allows")]
    TooLarge,
    #[error("the message is not in the history")]
    UnknownTarget,
    #[error("this history belongs to another group")]
    OtherGroup,
    /// Our own event did not come after the one before it. The clock of this
    /// computer cannot go any further: see [`Journal::write`].
    #[error("the clock of this computer has nowhere left to go")]
    NoTimeLeft,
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
    /// What was judged before the group has changed.
    again: Rejudge,
    /// Messages and photos about which there is something new.
    touched: BTreeSet<EventId>,
    /// Channels that are deleted since now.
    dropped: BTreeSet<ChannelId>,
}

impl Received {
    /// An edit or a deletion changes what a message says or where a photo is,
    /// and a channel takes them along.
    fn look_at_what_it_changes(&mut self, event: &VerifiedEvent, status: Stored) {
        match event.content.kind.as_str() {
            "photo.add" => {
                self.touched.insert(event.id);
            }
            "message.edit" | "message.delete" | "photo.edit" | "photo.delete" => {
                self.touched.extend(event.content.target);
            }
            "channel.delete" if status == Stored::Accepted => {
                self.dropped.extend(event.content.channel);
            }
            _ => {}
        }
    }
}

/// Our own events that are signed one after another and saved together.
struct Draft<'a> {
    identity: &'a Identity,
    /// With this key the person signs what they decide about themselves.
    owner: Option<&'a UserKey>,
    channel: Option<ChannelId>,
    now_ms: u64,
    last: Option<Head>,
    /// What the group is like after the events so far, if they change who may do
    /// what.
    after: Option<Timeline>,
    /// What was said about invites already.
    about: Vec<Body>,
    events: Vec<VerifiedEvent>,
}

pub struct Journal {
    store: Store,
    group: GroupId,
    own: DeviceId,
    control: Vec<VerifiedEvent>,
    timeline: Timeline,
    /// See [`Journal::files_changed`].
    files_changed: bool,
    /// Set when `control` has grown and `timeline` does not know it yet.
    stale: bool,
    have: VersionVector,
    clock: HlcClock,
    waiting: WaitingRoom,
}

impl Journal {
    /// A new group with the first channel.
    pub fn create(
        mut store: Store,
        founding: &Founding,
        name: &str,
    ) -> Result<Journal, JournalError> {
        let (identity, at) = (&founding.keys.identity, founding.at);
        let create = Body::GroupCreate {
            nonce: founding.nonce,
            name: name.into(),
            cert: identity.cert.clone(),
        };
        // One step, so that a power loss does not leave a group half founded.
        store.begin()?;
        let mut journal = Journal::empty(store, identity.group(), identity.device.id())?;
        journal.clock.follow(at);
        let create = journal.sign(identity, None, create, at, None)?;
        journal.save(vec![create])?;
        let general = Body::ChannelCreate {
            name: "общий".into(),
            kind: ChannelKind::Text,
        };
        let begin = vec![roles::of_a_new_group(), general];
        journal.write_all(identity, None, None, begin, at.ms)?;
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
        let mut journal = Journal {
            files_changed: false,
            timeline: Timeline::build(group, &control),
            stale: false,
            have: store.heads()?,
            waiting: WaitingRoom::default(),
            store,
            group,
            own,
            control,
            clock,
        };
        if journal.store.judged_by()? != Some(PROTOCOL_VERSION) {
            journal.judge_everything()?;
        }
        Ok(journal)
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
        offer.retain(|user, device| *device == self.own || self.timeline.has_device(user, device));
        offer
    }

    /// What a decision about this person rests on: the last event of each of
    /// their devices that counts for us.
    pub fn seen(&self, user: &UserId) -> Seen {
        let mut devices: Vec<_> = self.have.devices_of(user).collect();
        devices.sort_by_key(|(device, _)| !self.timeline.is_registered(user, device));
        devices.truncate(MAX_DEVICES);
        let last = |(device, head): (DeviceId, Head)| {
            let last_valid_seq = self.timeline.last_valid_seq(user, &device);
            (device, head.seq.min(last_valid_seq.unwrap_or(u64::MAX)))
        };
        Seen {
            devices: devices.into_iter().map(last).collect(),
        }
    }

    /// Whom this event has let into the group.
    pub(crate) fn guest_of(&self, door: &EventId) -> Option<UserId> {
        let event = self.control.iter().find(|event| event.id == *door)?;
        match event.body() {
            Ok(Body::MemberAdd { user, .. }) => Some(user),
            _ => None,
        }
    }

    /// What this person has decided on other computers than this one, as far as
    /// it counts.
    pub(crate) fn control_elsewhere(&self, user: &UserId) -> impl Iterator<Item = &VerifiedEvent> {
        self.control.iter().filter(|event| {
            let EventContent { author, device, .. } = event.content;
            let counts = || self.timeline.control_verdict(&event.id) == Some(Ok(()));
            author == *user && device != self.own && counts()
        })
    }

    /// When this device has come into the group.
    pub(crate) fn added_ms(&self, user: &UserId, device: &DeviceId) -> Option<u64> {
        let first = self.control.iter().filter(|event| {
            let kind = event.content.kind.as_str();
            let EventContent { author, .. } = event.content;
            (author, event.content.device) == (*user, *device)
                && matches!(kind, "group.create" | "device.add")
                && self.timeline.control_verdict(&event.id) == Some(Ok(()))
        });
        first.map(|event| event.content.hlc.ms).max()
    }

    /// The number of the last event that we have from this device.
    pub fn last_seq(&self, user: &UserId, device: &DeviceId) -> u64 {
        self.have.head(user, device).map_or(0, |head| head.seq)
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

    /// Ids of the events in these ranges, in the order to send them. Each event
    /// comes once, however often it was asked for.
    pub fn outgoing(&self, ranges: &[SeqRange]) -> Result<Vec<EventId>, JournalError> {
        let mut merged: BTreeMap<_, SeqRange> = BTreeMap::new();
        for range in ranges {
            merged
                .entry((range.author, range.device))
                .and_modify(|all| {
                    all.from = all.from.min(range.from);
                    all.to = all.to.max(range.to);
                })
                .or_insert(*range);
        }
        let ranges: Vec<_> = merged.into_values().collect();
        Ok(self.store.ids_in(&ranges)?)
    }

    /// Makes sure that what we write next comes after our own admission. The
    /// clock of whoever let us in may have been ahead of ours.
    pub fn follow_admission(&mut self, user: &UserId) {
        let admitted = self.control.iter().filter(|event| {
            matches!(event.body(), Ok(Body::MemberAdd { user: added, .. }) if added == *user)
                && self.timeline.control_verdict(&event.id) == Some(Ok(()))
        });
        if let Some(admission) = admitted.map(|event| event.content.hlc).max() {
            self.clock.follow(admission);
        }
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
    ///
    /// Nothing is written when the clock has nowhere left to go: whoever let
    /// us in may have stamped our admission with a time at the very end of
    /// what a timestamp can hold, and our own events have to come after it.
    /// That is a dead end, but not a reason to end the program: the person
    /// hears that the message did not go, and the rest of the window lives.
    pub fn write(
        &mut self,
        identity: &Identity,
        channel: Option<ChannelId>,
        body: Body,
        now_ms: u64,
    ) -> Result<VerifiedEvent, JournalError> {
        let mut written = self.write_all(identity, None, channel, vec![body], now_ms)?;
        written.pop().ok_or(JournalError::NoTimeLeft)
    }

    /// Writes all of these events or none. With the key of the person, what they
    /// decide about themselves is signed with it. Before a decision of an admin
    /// comes what it takes to say about invites, see
    /// [`Timeline::about_invites`].
    pub fn write_all(
        &mut self,
        identity: &Identity,
        owner: Option<&UserKey>,
        channel: Option<ChannelId>,
        bodies: Vec<Body>,
        now_ms: u64,
    ) -> Result<Vec<VerifiedEvent>, JournalError> {
        let mut draft = self.draft(identity, owner, channel, now_ms);
        for body in bodies {
            self.put(&mut draft, body)?;
        }
        self.save_own(draft.events)
    }

    /// A new channel that looks like this from the beginning.
    pub fn add_channel(
        &mut self,
        identity: &Identity,
        name: String,
        kind: ChannelKind,
        look: ChannelLook,
        now_ms: u64,
    ) -> Result<Vec<VerifiedEvent>, JournalError> {
        let mut draft = self.draft(identity, None, None, now_ms);
        let created = self.put(&mut draft, Body::ChannelCreate { name, kind })?;
        if look != ChannelLook::default() {
            draft.channel = Some(ChannelId(created));
            self.put(&mut draft, Body::ChannelLook(look))?;
        }
        self.save_own(draft.events)
    }

    /// Says what this computer is called, unless it has said so already.
    pub fn name_computer(
        &mut self,
        identity: &Identity,
        name: &str,
        now_ms: u64,
    ) -> Result<Vec<VerifiedEvent>, JournalError> {
        let name = clean_line(name);
        let known = self.names_of_computers(&identity.user())?;
        if name.is_empty() || known.get(&self.own) == Some(&name) {
            return Ok(vec![]);
        }
        let named = Body::ProfileDevice { name };
        self.write_all(identity, None, None, vec![named], now_ms)
    }

    /// If we are an admin, says who has come in with the invites, unless we have
    /// said it already. Nobody has asked for this, so a refusal is no reason to
    /// stop whatever else is going on.
    pub fn confirm_guests(
        &mut self,
        identity: &Identity,
        now_ms: u64,
    ) -> Result<Vec<VerifiedEvent>, JournalError> {
        if !self.is_welcome(&self.own) {
            return Ok(vec![]);
        }
        let me = identity.user();
        let about = self.timeline.about_invites(&self.control, &me, None);
        if about.is_empty() {
            return Ok(vec![]);
        }
        let mut draft = self.draft(identity, None, None, now_ms);
        for body in about {
            self.put_exactly(&mut draft, body)?;
        }
        match self.save_own(draft.events) {
            Err(JournalError::Rejected(reason)) => {
                tracing::warn!("cannot say who has come in: {reason}");
                Ok(vec![])
            }
            written => written,
        }
    }

    fn draft<'a>(
        &self,
        identity: &'a Identity,
        owner: Option<&'a UserKey>,
        channel: Option<ChannelId>,
        now_ms: u64,
    ) -> Draft<'a> {
        Draft {
            identity,
            owner,
            channel,
            now_ms,
            last: self.have.head(&identity.user(), &identity.device.id()),
            after: None,
            about: vec![],
            events: vec![],
        }
    }

    /// Adds an event to the draft, and before it what has to be said about
    /// invites and was not said there yet.
    fn put(&mut self, draft: &mut Draft, body: Body) -> Result<EventId, JournalError> {
        let me = draft.identity.user();
        self.check_sense(&me, &body)?;
        let timeline = draft.after.as_ref().unwrap_or(&self.timeline);
        for about in timeline.about_invites(&self.control, &me, Some(&body)) {
            if !draft.about.contains(&about) {
                draft.about.push(about.clone());
                self.put_exactly(draft, about)?;
            }
        }
        self.put_exactly(draft, body)
    }

    fn put_exactly(&mut self, draft: &mut Draft, body: Body) -> Result<EventId, JournalError> {
        let hlc = self.clock.tick(draft.now_ms);
        let body = match draft.owner {
            Some(owner) => body.sign_by_owner(owner, self.group, self.own, hlc),
            None => body,
        };
        let event = self.sign(draft.identity, draft.channel, body, hlc, draft.last)?;
        let id = event.id;
        draft.last = Some(event.head());
        draft.events.push(event);
        Ok(id)
    }

    fn save_own(&mut self, events: Vec<VerifiedEvent>) -> Result<Vec<VerifiedEvent>, JournalError> {
        self.check_own(&events)?;
        self.save(events)
    }

    fn sign(
        &self,
        identity: &Identity,
        channel: Option<ChannelId>,
        body: Body,
        hlc: Hlc,
        last: Option<Head>,
    ) -> Result<VerifiedEvent, JournalError> {
        let (user, device) = (identity.user(), identity.device.id());
        debug_assert_eq!(device, self.own);
        let mut salt = [0; SALT_BYTES];
        salt.copy_from_slice(&random()?[..SALT_BYTES]);
        let body = body.seal(salt)?;
        let content = EventContent::new(self.group, user, device, last, hlc, channel, &body);
        SignedEvent::sign(&content, body.bytes, &identity.device)
            .and_then(SignedEvent::trusted)
            .map_err(|_| JournalError::TooLarge)
    }

    /// Our own events, in one step.
    fn save(&mut self, events: Vec<VerifiedEvent>) -> Result<Vec<VerifiedEvent>, JournalError> {
        let count = events.len();
        self.store.begin()?;
        let mut out = Received::default();
        for event in events {
            self.append(event, &mut out)?;
        }
        self.refresh(&mut out)?;
        self.finish(&mut out)?;
        out.new.truncate(count);
        Ok(out.new)
    }

    /// Refuses events that the other members would reject.
    fn check_own(&self, events: &[VerifiedEvent]) -> Result<(), JournalError> {
        let new = events.iter().filter(|e| is_control_kind(&e.content.kind));
        let new: Vec<_> = new.cloned().collect();
        let trial;
        let timeline = match new.is_empty() {
            true => &self.timeline,
            false => {
                trial = Timeline::build(self.group, &[&self.control[..], &new].concat());
                &trial
            }
        };
        for event in events {
            match self.verdict(timeline, event)? {
                Verdict::Accept | Verdict::AcceptHidden => {}
                Verdict::NeedTarget(_) => return Err(JournalError::UnknownTarget),
                Verdict::Reject(reason) => return Err(JournalError::Rejected(reason)),
            }
        }
        if has_admin(&self.timeline) && !has_admin(timeline) {
            return Err(JournalError::LastAdmin);
        }
        Ok(())
    }

    /// Refuses what the others would have to accept, because they cannot tell
    /// whether we should have known better.
    fn check_sense(&self, me: &UserId, body: &Body) -> Result<(), JournalError> {
        let is_wrong = match body {
            Body::InviteClose { invites } => {
                let cancelled = invites.iter().filter(|(_, door)| door.is_none());
                let mut checks = cancelled.map(|(id, _)| self.timeline.check_invite(id));
                checks.find(Result::is_err).unwrap_or(Ok(()))
            }
            Body::MemberAdd {
                via: Admission::Invite(_),
                ..
            } => match self.timeline.members().get(me) {
                None => Err(Reject::NotMember),
                Some(member) if member.suspended => Err(Reject::Suspended),
                Some(_) if !self.is_welcome(&self.own) => Err(Reject::BadDevice),
                Some(_) => Ok(()),
            },
            _ => Ok(()),
        };
        is_wrong.map_err(JournalError::Rejected)
    }

    /// Whether other files may be needed than the last time this was asked.
    pub(crate) fn files_changed(&mut self) -> bool {
        std::mem::take(&mut self.files_changed)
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
            let is_control = is_control_kind(&event.content.kind);
            // Finding out who is in the group is slow, so a row of control
            // events is looked at together.
            if !is_control && !self.timeline.has_device(&log.0, &log.1) {
                self.refresh(&mut out)?;
            }
            if self.timeline.has_device(&log.0, &log.1) {
                self.append(event, &mut out)?;
            } else {
                self.stale |= is_control;
                self.waiting.add(event);
                waited.insert(log);
            }
        }
        self.refresh(&mut out)?;
        self.finish(&mut out)?;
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
            Advance::BackInTime => {
                out.invalid = true;
                return Ok(());
            }
        }
        self.keep(&event, out)?;
        out.new.push(event.clone());
        if is_control_kind(&event.content.kind) {
            self.control.push(event);
            self.stale = true;
            out.group_changed = true;
        }
        Ok(())
    }

    /// Saves an event with what it is worth in the group as we know it now, and
    /// looks again at those that have been waiting for it.
    fn keep(&mut self, event: &VerifiedEvent, out: &mut Received) -> Result<(), JournalError> {
        let status = self.stored(event)?;
        self.store.insert(event, status)?;
        if event.content.kind == "message.create" {
            out.touched.insert(event.id);
        }
        out.look_at_what_it_changes(event, status);
        let mut changes = vec![];
        for waiting in self.store.waiting_for(&event.id)? {
            changes.push((waiting.id, self.stored(&waiting)?));
        }
        if !changes.is_empty() {
            self.store.set_statuses(&changes)?;
        }
        Ok(())
    }

    fn rebuild(&mut self, out: &mut Received) {
        let timeline = Timeline::build(self.group, &self.control);
        timeline.compare(&self.timeline, &mut out.again);
        self.timeline = timeline;
    }

    /// Takes new control events into account.
    fn refresh(&mut self, out: &mut Received) -> Result<(), JournalError> {
        if !self.stale {
            return Ok(());
        }
        self.stale = false;
        self.rebuild(out);
        self.settle(out)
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
        ready.retain(|log, run| !run.is_empty() && trial.has_device(&log.0, &log.1));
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
                self.keep(&event, out)?;
                if is_control_kind(&event.content.kind) {
                    self.control.push(event.clone());
                    out.group_changed = true;
                }
                out.new.push(event);
            }
        }
        self.rebuild(out);
        // They may have let in someone else.
        self.settle(out)
    }

    /// The last part of a step that has begun with [`Store::begin`].
    fn finish(&mut self, out: &mut Received) -> Result<(), JournalError> {
        // Files come and go with a channel, covers do with an event of the
        // album, and all go with those who had no right to send.
        self.files_changed |= out.group_changed;
        let mut kinds = out.new.iter().map(|event| event.content.kind.as_str());
        let of_files = [
            "channel.create",
            "channel.delete",
            "file.block",
            "story.create",
            "story.cover",
            "story.delete",
        ];
        self.files_changed |= kinds.any(|kind| of_files.contains(&kind));
        self.judge(out)?;
        let mut erased = BTreeSet::new();
        if !out.dropped.is_empty() {
            // The rest of the batch may have taken away the right to delete.
            let deleted = self.store.deleted_channels()?.into_iter();
            for channel in deleted.filter(|channel| out.dropped.contains(channel)) {
                erased.extend(self.store.erase_channel(&channel)?);
            }
        }
        for message in &out.touched {
            erased.extend(self.store.erase_deleted(message)?);
            if let Some((event, _)) = self.store.event(message)? {
                self.files_changed |= match event.content.kind == "photo.add" {
                    true => self.describe_photo(&event)?,
                    false => {
                        let shown = self.shown(&event)?;
                        self.store.describe(message, shown.as_ref())?
                    }
                };
            }
        }
        for event in &mut out.new {
            if erased.contains(&event.id) {
                event.raw.body = None;
            }
        }
        self.store.commit()?;
        if !erased.is_empty() {
            self.store.forget()?;
        }
        Ok(())
    }

    /// A change in the group may change what older events are worth.
    fn judge(&mut self, out: &mut Received) -> Result<(), JournalError> {
        let again = std::mem::take(&mut out.again);
        let mut changes = vec![];
        let mut look = |event: VerifiedEvent, old| {
            let new = self.stored(&event)?;
            if new != old {
                changes.push((event.id, new));
                out.look_at_what_it_changes(&event, new);
            }
            Ok::<_, JournalError>(())
        };
        for id in &again.events {
            if let Some((event, old)) = self.store.event(id)? {
                look(event, old)?;
            }
        }
        for author in &again.authors {
            self.store.for_each_of(author, &mut look)?;
        }
        if !changes.is_empty() {
            self.store.set_statuses(&changes)?;
        }
        Ok(())
    }

    /// For an updated program: it may know kinds of events that the old one has
    /// only kept.
    fn judge_everything(&mut self) -> Result<(), JournalError> {
        let everyone = Rejudge {
            authors: self.have.authors().collect(),
            events: BTreeSet::new(),
        };
        let mut out = Received {
            again: everyone,
            ..Received::default()
        };
        self.store.begin()?;
        self.store.set_judged_by(PROTOCOL_VERSION)?;
        self.judge(&mut out)?;
        // Before protocol 4 the texts of a deleted channel stayed.
        out.dropped.extend(self.store.deleted_channels()?);
        self.finish(&mut out)
    }

    fn stored(&self, event: &VerifiedEvent) -> Result<Stored, JournalError> {
        Ok(match self.verdict(&self.timeline, event)? {
            Verdict::Accept => Stored::Accepted,
            Verdict::AcceptHidden => Stored::Hidden,
            Verdict::NeedTarget(_) => Stored::Waiting,
            Verdict::Reject(_) => Stored::Rejected,
        })
    }

    fn verdict(&self, timeline: &Timeline, event: &VerifiedEvent) -> Result<Verdict, JournalError> {
        match timeline.verdict(event, None) {
            Verdict::NeedTarget(target) => {
                let target = self.store.event(&target)?.map(|(target, _)| TargetInfo {
                    author: target.content.author,
                });
                Ok(timeline.verdict(event, target.as_ref()))
            }
            verdict => Ok(verdict),
        }
    }
}

fn has_admin(timeline: &Timeline) -> bool {
    let mut members = timeline.members().values();
    members.any(|member| member.role == Role::Admin)
}

#[cfg(test)]
mod old;
#[cfg(test)]
mod tests;
