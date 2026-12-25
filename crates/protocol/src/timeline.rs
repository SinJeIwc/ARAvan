//! Who is in the group and what they may do, derived from control events.
//!
//! The events are folded in the order of `(hlc, id)`, the same for every peer.
//! An accepted event changes the state from its own place on; of two events
//! that contradict each other, the earlier one wins.
//!
//! The author of an event chooses its time, so time alone would let someone who
//! was removed undo that "a moment before". Two things prevent it. An admin
//! decides only about those who have become admins later. And a decision also
//! names the last events of the person that still count, so the rest comes after
//! it, whatever time it claims. See [`Cuts`].

use std::collections::{BTreeMap, BTreeSet};

use crate::body::{Admission, Body, BodyError, Role, Seen, is_control_kind};
use crate::event::{EventContent, OrderKey, VerifiedEvent};
use crate::ids::{DeviceId, EventId, GroupId, InviteId, UserId};
use crate::invite::{Invite, SignedInvite};
use crate::keys::verify_revocation;

/// Devices of one person over the whole life of the group, revoked ones
/// included. Everyone keeps the last event of every device, so without a limit
/// one person could fill the memory of all the others.
pub const MAX_DEVICES: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    NotMember,
    Active(Role),
    Suspended(Role),
}

/// Why an event does not count.
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
pub enum Reject {
    #[error("the event belongs to another group")]
    WrongGroup,
    #[error("the group does not exist yet")]
    NoGroup,
    #[error("the event does not found this group")]
    BadGenesis,
    #[error("not a member of the group")]
    NotMember,
    #[error("only an admin may do this")]
    NotAdmin,
    #[error("the other one has been an admin for longer")]
    NotSenior,
    #[error("the author is suspended")]
    Suspended,
    #[error("the device is not registered or is revoked")]
    BadDevice,
    #[error("the person already has {MAX_DEVICES} devices")]
    TooManyDevices,
    #[error("this needs a signature by the key of the device owner")]
    NeedsOwnerKey,
    #[error("already a member of the group")]
    AlreadyMember,
    #[error("the last admin has to stay")]
    LastAdmin,
    #[error("an admin cannot be suspended")]
    AdminCannotBeSuspended,
    #[error("the invite is not valid")]
    BadInvite,
    #[error("the invite has expired")]
    InviteExpired,
    #[error("the invite is already used")]
    InviteUsed,
    #[error("the invite was revoked")]
    InviteRevoked,
    #[error("only the author may do this")]
    NotAuthor,
    #[error("the event needs a channel")]
    NoChannel,
    #[error("the event must not name a channel")]
    ChannelNotAllowed,
    #[error("the event body is not valid")]
    BadBody,
}

/// Devices of one person. The value is the last sequence number that counts,
/// if the device is revoked.
type Devices = BTreeMap<DeviceId, Option<u64>>;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Member {
    pub role: Role,
    pub suspended: bool,
    pub devices: Devices,
}

/// What has to be judged again after the group has changed.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Rejudge {
    /// Everything these people have ever written.
    pub authors: BTreeSet<UserId>,
    /// Control events.
    pub events: BTreeSet<EventId>,
}

/// Where an event stands among the others. Usually that is its time. What was
/// written behind the back of an admin stands right after their decision.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Place(Vec<OrderKey>);

impl From<OrderKey> for Place {
    fn from(time: OrderKey) -> Place {
        Place(vec![time])
    }
}

impl Place {
    fn right_after(decision: &Place, time: OrderKey) -> Place {
        Place([&decision.0[..], &[time]].concat())
    }
}

/// What the decisions of all admins have cut off. It has to be known before the
/// first event is judged, because what is cut off may stand before the decision.
#[derive(Clone, Debug, Default)]
struct Cuts {
    /// Which decisions are here already.
    decisions: BTreeSet<EventId>,
    devices: BTreeMap<(UserId, DeviceId), Vec<DeviceCut>>,
    people: BTreeMap<UserId, Vec<PersonCut>>,
    /// Since when those who have cancelled them are admins.
    invites: BTreeMap<InviteId, Place>,
}

/// The device was revoked: its later events do not count.
#[derive(Clone, PartialEq, Eq, Debug)]
struct DeviceCut {
    at: Place,
    reach: Reach,
    last_valid_seq: u64,
}

/// Someone was removed, suspended, or stopped being an admin: everything that
/// is not in `seen` was written after that.
#[derive(Clone, PartialEq, Eq, Debug)]
struct PersonCut {
    at: Place,
    reach: Reach,
    seen: BTreeMap<DeviceId, u64>,
}

/// How far into the past a decision reaches. Without limits a junior admin
/// could say that they have seen nothing, and strike out what the founder
/// decided before leaving, or the way a senior admin has come into the group.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
struct Reach {
    /// Until then the person was senior to the author of the decision.
    start: Option<Place>,
    /// Since when the author is an admin. `None` if they decide about themselves.
    rank: Option<Place>,
}

impl Reach {
    fn covers(&self, place: &Place) -> bool {
        self.start.as_ref().is_none_or(|start| start <= place)
    }

    /// Whether it makes us doubt that the person opened the door at this time.
    fn covers_door(&self, place: &Place) -> bool {
        self.covers(place) && self.rank.as_ref().is_none_or(|rank| rank <= place)
    }
}

/// An event that takes something away.
#[derive(Clone, Debug)]
struct Decision {
    id: EventId,
    author: UserId,
    /// Since when the author is an admin.
    rank: Option<Place>,
    cut: Cut,
}

#[derive(Clone, Debug)]
enum Cut {
    Device(UserId, DeviceId, DeviceCut),
    Person(UserId, PersonCut),
    Invite(InviteId, Place),
}

impl PersonCut {
    fn has_seen(&self, event: &EventContent) -> bool {
        self.seen
            .get(&event.device)
            .is_some_and(|last| event.seq <= *last)
    }
}

impl Cuts {
    fn add(&mut self, decision: Decision) {
        self.decisions.insert(decision.id);
        match decision.cut {
            Cut::Device(user, device, cut) => {
                self.devices.entry((user, device)).or_default().push(cut);
            }
            Cut::Person(user, cut) => {
                let cuts = self.people.entry(user).or_default();
                cuts.push(cut);
                cuts.sort_by(|a, b| a.at.cmp(&b.at));
            }
            Cut::Invite(invite, rank) => {
                let first = self.invites.entry(invite).or_insert_with(|| rank.clone());
                *first = rank.min(first.clone());
            }
        }
    }

    fn place(&self, event: &VerifiedEvent) -> Place {
        let time = event.order_key();
        let mut place = Place::from(time);
        for cut in self.of_person(&event.content.author) {
            if !cut.has_seen(&event.content) && place < cut.at && cut.reach.covers(&place) {
                place = Place::right_after(&cut.at, time);
            }
        }
        place
    }

    fn is_cut_off(&self, event: &EventContent, place: &Place) -> bool {
        self.of_device(&event.author, &event.device)
            .iter()
            .any(|cut| event.seq > cut.last_valid_seq && cut.reach.covers(place))
    }

    /// The time of an event that comes late may be a lie.
    fn is_doubtful(&self, event: &EventContent, at: &Place) -> bool {
        let mut devices = self.of_device(&event.author, &event.device).iter();
        let mut people = self.of_person(&event.author).iter();
        devices.any(|cut| event.seq > cut.last_valid_seq && cut.reach.covers_door(at))
            || people.any(|cut| !cut.has_seen(event) && *at < cut.at && cut.reach.covers_door(at))
    }

    fn of_person(&self, user: &UserId) -> &[PersonCut] {
        self.people.get(user).map_or(&[], Vec::as_slice)
    }

    fn of_device(&self, user: &UserId, device: &DeviceId) -> &[DeviceCut] {
        self.devices
            .get(&(*user, *device))
            .map_or(&[], Vec::as_slice)
    }

    /// Everything that was decided about this person.
    fn about(&self, user: &UserId) -> impl PartialEq {
        let devices = self.devices.iter().filter(|((owner, _), _)| owner == user);
        (self.of_person(user), devices.collect::<Vec<_>>())
    }
}

/// A control event with everything that does not depend on the others.
struct Claim<'a> {
    event: &'a VerifiedEvent,
    body: Result<Body, BodyError>,
    /// Whether the certificate, the invite or the revocation in it is real.
    is_signed: bool,
}

impl<'a> Claim<'a> {
    fn new(group: GroupId, event: &'a VerifiedEvent) -> Claim<'a> {
        let EventContent { author, device, .. } = event.content;
        let body = event.body();
        let is_signed = match &body {
            Ok(Body::GroupCreate { cert, .. } | Body::DeviceAdd { cert }) => {
                (cert.group, cert.user, cert.device) == (group, author, device) && cert.verify()
            }
            Ok(Body::DeviceRevoke {
                device,
                last_valid_seq,
                owner_sig: Some(sig),
            }) => verify_revocation(group, author, *device, *last_valid_seq, sig),
            Ok(Body::MemberAdd {
                user,
                via: Admission::Invite(pass),
            }) => pass.is_for(*user),
            _ => false,
        };
        Claim {
            event,
            body,
            is_signed: is_signed && event.content.group == group,
        }
    }

    /// Nobody can take back that the group was founded. The right to join comes
    /// from the invite, not from whoever has opened the door.
    fn stands_alone(&self) -> bool {
        matches!(
            self.body,
            Ok(Body::GroupCreate { .. }
                | Body::MemberAdd {
                    via: Admission::Invite(_),
                    ..
                })
        )
    }
}

#[derive(Clone, Debug)]
pub struct Timeline {
    group: GroupId,
    members: BTreeMap<UserId, Member>,
    /// Since when the admins are admins.
    ranks: BTreeMap<UserId, Place>,
    /// From when to when those who no longer are used to be admins.
    past_ranks: BTreeMap<UserId, Vec<(Place, Place)>>,
    /// Everyone who has ever been a member. Kept after they leave: their old
    /// messages still count, and a revoked device stays revoked if they return.
    devices: BTreeMap<UserId, Devices>,
    changes: BTreeMap<UserId, Vec<(Place, Status)>>,
    used_invites: BTreeSet<InviteId>,
    revoked_invites: BTreeSet<InviteId>,
    certified: BTreeSet<(UserId, DeviceId)>,
    verdicts: BTreeMap<EventId, Result<(), Reject>>,
    cuts: Cuts,
    decisions: Vec<Decision>,
}

impl Timeline {
    /// Accepts events in any order and with duplicates, and looks only at
    /// control events.
    pub fn build(group: GroupId, events: &[VerifiedEvent]) -> Timeline {
        let mut control: Vec<&VerifiedEvent> = events
            .iter()
            .filter(|e| is_control_kind(&e.content.kind))
            .collect();
        control.sort_by_key(|e| e.order_key());
        control.dedup_by_key(|e| e.id);
        let claims: Vec<Claim> = control.into_iter().map(|e| Claim::new(group, e)).collect();
        let certified = certified(&claims);
        let mut cuts = cuts_by_owners(&claims);
        // What a decision cuts off may hold other decisions, so the most senior
        // admin speaks first. Whatever falls because of that is junior to them.
        loop {
            let mut timeline = Timeline::fold(group, &claims, certified.clone(), cuts);
            let new = timeline.new_decisions();
            if new.is_empty() {
                return timeline;
            }
            cuts = timeline.cuts;
            new.into_iter().for_each(|decision| cuts.add(decision));
        }
    }

    fn fold(
        group: GroupId,
        claims: &[Claim],
        certified: BTreeSet<(UserId, DeviceId)>,
        cuts: Cuts,
    ) -> Timeline {
        let place = |claim: &Claim| match claim.stands_alone() {
            true => claim.event.order_key().into(),
            false => cuts.place(claim.event),
        };
        let mut order: Vec<(Place, &Claim)> = claims.iter().map(|c| (place(c), c)).collect();
        order.sort_by(|(a, _), (b, _)| a.cmp(b));
        let mut timeline = Timeline {
            group,
            members: BTreeMap::new(),
            ranks: BTreeMap::new(),
            past_ranks: BTreeMap::new(),
            devices: BTreeMap::new(),
            changes: BTreeMap::new(),
            used_invites: BTreeSet::new(),
            revoked_invites: BTreeSet::new(),
            certified,
            verdicts: BTreeMap::new(),
            cuts,
            decisions: vec![],
        };
        for (place, claim) in order {
            let verdict = match &claim.body {
                // A newer schema: not for us to judge.
                Ok(Body::Unknown) => continue,
                Ok(Body::Erased) | Err(_) => Err(Reject::BadBody),
                Ok(body) => timeline.apply(claim, body, &place),
            };
            timeline.verdicts.insert(claim.event.id, verdict);
        }
        for (user, member) in &mut timeline.members {
            member.devices = timeline.devices.get(user).cloned().unwrap_or_default();
        }
        timeline
    }

    /// Those of the most senior admin that are not in the cuts yet.
    fn new_decisions(&mut self) -> Vec<Decision> {
        let mut new = std::mem::take(&mut self.decisions);
        new.retain(|decision| !self.cuts.decisions.contains(&decision.id));
        // A member who is not an admin can only leave. That comes last.
        let first = new.iter().min_by_key(|new| (new.rank.is_none(), &new.rank));
        if let Some(author) = first.map(|decision| decision.author) {
            new.retain(|decision| decision.author == author);
        }
        new
    }

    pub fn group(&self) -> GroupId {
        self.group
    }

    /// The members after all events.
    pub fn members(&self) -> &BTreeMap<UserId, Member> {
        &self.members
    }

    pub(crate) fn place(&self, event: &VerifiedEvent) -> Place {
        self.cuts.place(event)
    }

    /// Whether the device of the event was registered and not revoked before
    /// this event.
    pub(crate) fn is_from_good_device(&self, event: &EventContent, place: &Place) -> bool {
        self.has_device(&event.author, &event.device) && !self.cuts.is_cut_off(event, place)
    }

    /// The status set by the changes strictly before `at`.
    pub fn status_at(&self, user: &UserId, at: &Place) -> Status {
        let changes = self.changes.get(user).map_or(&[][..], Vec::as_slice);
        match changes.partition_point(|(place, _)| place < at) {
            0 => Status::NotMember,
            n => changes[n - 1].1,
        }
    }

    /// Whether the device belongs to the user and its event `seq` would count
    /// if it came now. A revocation cuts by number, not by time: the thief of a
    /// device can put any time into its events.
    pub fn device_ok(&self, user: &UserId, device: &DeviceId, seq: u64) -> bool {
        match self.devices.get(user).and_then(|d| d.get(device)) {
            Some(last_valid_seq) => last_valid_seq.is_none_or(|last| seq <= last),
            None => false,
        }
    }

    /// Whether nobody has come in with this invite and nobody has revoked it.
    pub fn is_invite_open(&self, invite: &InviteId) -> bool {
        self.require_open(invite).is_ok()
    }

    /// `None` for events that are not control events or were not in `build`.
    pub fn control_verdict(&self, id: &EventId) -> Option<Result<(), Reject>> {
        self.verdicts.get(id).copied()
    }

    /// Adds everything on which this timeline and an older one may disagree.
    pub fn compare(&self, old: &Timeline, again: &mut Rejudge) {
        let authors = self.devices.keys().chain(old.devices.keys());
        let authors = authors.chain(self.changes.keys()).chain(old.changes.keys());
        again.authors.extend(authors.filter(|user| {
            self.devices.get(user) != old.devices.get(user)
                || self.changes.get(user) != old.changes.get(user)
                || self.cuts.about(user) != old.cuts.about(user)
        }));
        let events = self.verdicts.keys().chain(old.verdicts.keys());
        let changed = |id: &&EventId| self.verdicts.get(id) != old.verdicts.get(id);
        again.events.extend(events.filter(changed));
    }

    fn apply(&mut self, claim: &Claim, body: &Body, at: &Place) -> Result<(), Reject> {
        let EventContent {
            author,
            device,
            seq,
            channel,
            hlc,
            group,
            ..
        } = claim.event.content;
        if group != self.group {
            return Err(Reject::WrongGroup);
        }
        if channel.is_some() {
            return Err(Reject::ChannelNotAllowed);
        }
        if let Body::DeviceRevoke {
            owner_sig: Some(_), ..
        } = body
        {
            // Already in force, see `cuts_by_owners`.
            return claim.is_signed.then_some(()).ok_or(Reject::NeedsOwnerKey);
        }
        if let Body::GroupCreate { nonce, .. } = body {
            let first = self.changes.is_empty() && seq == 1;
            let own = GroupId::derive(author, device, hlc, *nonce) == self.group;
            if !(first && own && claim.is_signed) {
                return Err(Reject::BadGenesis);
            }
            self.register(author, device);
            self.set_member(at, author, Role::Admin, false);
            return Ok(());
        }
        if self.changes.is_empty() {
            return Err(Reject::NoGroup);
        }
        let member = self.members.get(&author).ok_or(Reject::NotMember)?;
        let (is_admin, is_suspended) = (member.role == Role::Admin, member.suspended);

        if let Body::DeviceAdd { .. } = body {
            if self.has_device(&author, &device) || !claim.is_signed {
                return Err(Reject::BadDevice);
            }
            if self.devices.get(&author).map_or(0, BTreeMap::len) >= MAX_DEVICES {
                return Err(Reject::TooManyDevices);
            }
            self.register(author, device);
            return Ok(());
        }
        // A decision may have moved the registration, but not the certificate.
        let is_from_good_device = match claim.stands_alone() {
            true => self.owners(&device).contains(&author),
            false => self.is_from_good_device(&claim.event.content, at),
        };
        if !is_from_good_device {
            return Err(Reject::BadDevice);
        }
        if is_suspended {
            return Err(Reject::Suspended);
        }

        match body {
            Body::DeviceRevoke {
                device,
                last_valid_seq,
                ..
            } => {
                let owners = self.owners(device);
                if owners.contains(&author) {
                    return Err(Reject::NeedsOwnerKey);
                }
                require_admin(is_admin)?;
                for owner in &owners {
                    self.require_senior(&author, owner)?;
                }
                for &owner in &owners {
                    let cut = DeviceCut {
                        at: at.clone(),
                        reach: self.reach(&author, &owner),
                        last_valid_seq: *last_valid_seq,
                    };
                    self.decide(claim, Cut::Device(owner, *device, cut));
                }
                let is_registered = |owner| self.has_device(owner, device);
                if !owners.iter().any(is_registered) {
                    return Err(Reject::BadDevice);
                }
            }
            Body::MemberAdd { user, via } => {
                match via {
                    Admission::ByAdmin => require_admin(is_admin)?,
                    Admission::Invite(pass) => {
                        self.check_invite(claim, &pass.invite)?;
                    }
                }
                if self.members.contains_key(user) {
                    return Err(Reject::AlreadyMember);
                }
                if let Admission::Invite(pass) = via {
                    self.used_invites.insert(pass.invite.id());
                }
                self.set_member(at, *user, Role::Member, false);
            }
            Body::MemberRemove { user, seen } => {
                if *user != author {
                    require_admin(is_admin)?;
                }
                self.require_right_over(&author, user)?;
                self.cut_off(claim, at, *user, seen);
                if self.members.remove(user).is_none() {
                    return Err(Reject::NotMember);
                }
                self.end_rank(at, *user);
                self.record(at, *user, Status::NotMember);
            }
            Body::MemberRole {
                user,
                role: role @ Role::Member,
                seen,
            } => {
                require_admin(is_admin)?;
                self.require_right_over(&author, user)?;
                self.cut_off(claim, at, *user, seen);
                let member = self.members.get(user).ok_or(Reject::NotMember)?;
                self.set_member(at, *user, *role, member.suspended);
            }
            Body::MemberRole {
                user,
                role: role @ Role::Admin,
                ..
            } => {
                require_admin(is_admin)?;
                let member = self.members.get(user).ok_or(Reject::NotMember)?;
                // Otherwise the only admin left could be unable to act.
                if member.suspended {
                    return Err(Reject::AdminCannotBeSuspended);
                }
                self.set_member(at, *user, *role, false);
            }
            Body::MemberSuspend {
                user,
                suspended,
                seen,
            } => {
                require_admin(is_admin)?;
                let role = self.members.get(user).map(|member| member.role);
                if role == Some(Role::Admin) {
                    return Err(Reject::AdminCannotBeSuspended);
                }
                if *suspended {
                    self.cut_off(claim, at, *user, seen);
                }
                let role = role.ok_or(Reject::NotMember)?;
                self.set_member(at, *user, role, *suspended);
            }
            Body::InviteRevoke { invite } => {
                require_admin(is_admin)?;
                let rank = self.ranks[&author].clone();
                self.decide(claim, Cut::Invite(*invite, rank));
                self.require_open(invite)?;
                self.revoked_invites.insert(*invite);
            }
            _ => unreachable!("build passes only control events, the rest is handled above"),
        }
        Ok(())
    }

    /// Everything the person has written that is not in `seen` comes after this
    /// event. That holds even if the event itself has nothing left to do: the
    /// person may have left "a moment before" exactly to escape it.
    fn cut_off(&mut self, claim: &Claim, at: &Place, user: UserId, seen: &Seen) {
        let cut = PersonCut {
            at: at.clone(),
            reach: self.reach(&claim.event.content.author, &user),
            seen: seen.iter().copied().collect(),
        };
        self.decide(claim, Cut::Person(user, cut));
    }

    fn decide(&mut self, claim: &Claim, cut: Cut) {
        let author = claim.event.content.author;
        self.decisions.push(Decision {
            id: claim.event.id,
            author,
            rank: self.ranks.get(&author).cloned(),
            cut,
        });
    }

    fn reach(&self, author: &UserId, user: &UserId) -> Reach {
        let rank = self.ranks.get(author);
        let past = self.past_ranks.get(user).into_iter().flatten();
        let senior = past.filter(|(since, _)| rank.is_none_or(|rank| since < rank));
        Reach {
            start: senior.map(|(_, until)| until).max().cloned(),
            rank: rank.filter(|_| author != user).cloned(),
        }
    }

    fn check_invite(&self, claim: &Claim, signed: &SignedInvite) -> Result<(), Reject> {
        let Invite {
            group,
            admin,
            device,
            expires_ms,
            ..
        } = signed.invite;
        let time = claim.event.order_key();
        let at = Place::from(time);
        // Then it does not help that the invite was good at that time. It has
        // to be good to this day.
        let is_doubtful = self.cuts.is_doubtful(&claim.event.content, &at);
        let stops =
            |cut_at: &Place, reach: &Reach| reach.covers(&at) && (is_doubtful || *cut_at <= at);

        let member = self.members.get(&admin);
        let from_admin = member.is_some_and(|member| member.role == Role::Admin);
        let cuts = self.cuts.of_device(&admin, &device);
        let from_good_device =
            self.has_device(&admin, &device) && !cuts.iter().any(|cut| stops(&cut.at, &cut.reach));
        let mut cuts = self.cuts.of_person(&admin).iter();
        let is_still_admin =
            !is_doubtful || !cuts.any(|cut| cut.at > at && stops(&cut.at, &cut.reach));
        if group != self.group
            || !claim.is_signed
            || !from_admin
            || !from_good_device
            || !is_still_admin
        {
            return Err(Reject::BadInvite);
        }
        if time.0.ms > expires_ms {
            return Err(Reject::InviteExpired);
        }
        let cancelled = self.cuts.invites.get(&signed.id());
        if is_doubtful && cancelled.is_some_and(|rank| *rank <= at) {
            return Err(Reject::InviteRevoked);
        }
        self.require_open(&signed.id())
    }

    /// Fails if `user` has been an admin for longer than the author. Otherwise
    /// two admins could remove each other, and a wrong time would decide who
    /// was first.
    fn require_senior(&self, author: &UserId, user: &UserId) -> Result<(), Reject> {
        match (self.ranks.get(author), self.ranks.get(user)) {
            (Some(ours), Some(theirs)) if theirs < ours => Err(Reject::NotSenior),
            _ => Ok(()),
        }
    }

    /// Whether the author may remove or demote this person, or themselves.
    fn require_right_over(&self, author: &UserId, user: &UserId) -> Result<(), Reject> {
        let is_last = self.ranks.len() == 1 && self.ranks.contains_key(user);
        if is_last && author == user {
            return Err(Reject::LastAdmin);
        }
        self.require_senior(author, user)
    }

    /// Fails if the invite is already used or revoked.
    fn require_open(&self, invite: &InviteId) -> Result<(), Reject> {
        if self.used_invites.contains(invite) {
            return Err(Reject::InviteUsed);
        }
        if self.revoked_invites.contains(invite) {
            return Err(Reject::InviteRevoked);
        }
        Ok(())
    }

    /// Whether the device is or was registered to anyone.
    pub fn knows_device(&self, device: &DeviceId) -> bool {
        let mut everyone = self.devices.values();
        everyone.any(|devices| devices.contains_key(device))
    }

    /// Whether events of this device are a part of the history, even if they do
    /// not count. The device is registered, or it was refused but has a valid
    /// certificate of someone who has ever been a member. Without the second
    /// part, a revocation from a refused device would reach only those who
    /// had it before the refusal.
    pub fn belongs(&self, user: &UserId, device: &DeviceId) -> bool {
        self.has_device(user, device)
            || self.changes.contains_key(user) && self.certified.contains(&(*user, *device))
    }

    /// Whether the device is registered to the user, even if it was revoked later.
    pub fn has_device(&self, user: &UserId, device: &DeviceId) -> bool {
        self.devices
            .get(user)
            .is_some_and(|d| d.contains_key(device))
    }

    /// Those who have ever claimed this device, even if they are not members.
    fn owners(&self, device: &DeviceId) -> BTreeSet<UserId> {
        let registered = self.devices.iter().filter(|(_, d)| d.contains_key(device));
        let certified = self.certified.iter().filter(|(_, d)| d == device);
        let certified = certified.map(|(user, _)| *user);
        registered.map(|(user, _)| *user).chain(certified).collect()
    }

    fn register(&mut self, user: UserId, device: DeviceId) {
        let cuts = self.cuts.of_device(&user, &device).iter();
        let last_valid_seq = cuts.map(|cut| cut.last_valid_seq).min();
        let devices = self.devices.entry(user).or_default();
        devices.insert(device, last_valid_seq);
    }

    fn set_member(&mut self, at: &Place, user: UserId, role: Role, suspended: bool) {
        let member = Member {
            role,
            suspended,
            devices: Devices::new(), // filled in at the end of `fold`
        };
        self.members.insert(user, member);
        match role {
            Role::Admin => {
                self.ranks.entry(user).or_insert_with(|| at.clone());
            }
            Role::Member => self.end_rank(at, user),
        }
        let status = if suspended {
            Status::Suspended(role)
        } else {
            Status::Active(role)
        };
        self.record(at, user, status);
    }

    fn end_rank(&mut self, at: &Place, user: UserId) {
        if let Some(since) = self.ranks.remove(&user) {
            let past = self.past_ranks.entry(user).or_default();
            past.push((since, at.clone()));
        }
    }

    fn record(&mut self, at: &Place, user: UserId, status: Status) {
        let changes = self.changes.entry(user).or_default();
        changes.push((at.clone(), status));
    }
}

/// Devices with a valid certificate, whoever has let their owners in.
fn certified(claims: &[Claim]) -> BTreeSet<(UserId, DeviceId)> {
    let mut certified = BTreeSet::new();
    for claim in claims {
        let EventContent { author, device, .. } = claim.event.content;
        let own = certified.iter().filter(|(user, _)| *user == author);
        if matches!(claim.body, Ok(Body::DeviceAdd { .. }))
            && claim.is_signed
            && own.count() < MAX_DEVICES
        {
            certified.insert((author, device));
        }
    }
    certified
}

/// A signature by the key of the person is enough: whoever has a stolen device
/// does not have that key, whatever they write into their events.
fn cuts_by_owners(claims: &[Claim]) -> Cuts {
    let mut cuts = Cuts::default();
    for claim in claims.iter().filter(|claim| claim.is_signed) {
        if let Ok(Body::DeviceRevoke {
            device,
            last_valid_seq,
            ..
        }) = claim.body
        {
            let author = claim.event.content.author;
            let cut = DeviceCut {
                at: claim.event.order_key().into(),
                reach: Reach::default(),
                last_valid_seq,
            };
            cuts.add(Decision {
                id: claim.event.id,
                author,
                rank: None,
                cut: Cut::Device(author, device, cut),
            });
        }
    }
    cuts
}

fn require_admin(is_admin: bool) -> Result<(), Reject> {
    if is_admin {
        Ok(())
    } else {
        Err(Reject::NotAdmin)
    }
}
