//! Who is in the group and what they may do, derived from control events.
//!
//! The events are folded in the order of `(hlc, id)`, the same for every peer.
//! An accepted event changes the state from its own place on; of two events
//! that contradict each other, the earlier one wins.
//!
//! What an event may do depends only on those who are senior to its author. So
//! the group can be worked out from the most senior admin down, and whatever is
//! settled stays settled. See [`cuts`] for what happens to the past.

mod claim;
mod cuts;
mod doors;
mod standing;

use std::collections::{BTreeMap, BTreeSet};

use crate::body::{Admission, Body, Role, Seen, is_control_kind};
use crate::event::{EventContent, VerifiedEvent};
use crate::ids::{DeviceId, EventId, GroupId, UserId};
use crate::invite::Pass;
use claim::Claim;
pub use cuts::Place;
use cuts::{Cut, Cuts, Decision, DeviceCut, PersonCut, Start, Turn};
use doors::{Closing, Door, Entrance};
use standing::{OwnWords, Standings};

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
    #[error("the invite is not in the history")]
    UnknownInvite,
    #[error("no senior admin has confirmed how this person came in")]
    NotConfirmed,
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

/// Permission for one person to join, see `invite.create`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Invite {
    pub author: UserId,
    /// Where it was made.
    pub device: DeviceId,
    pub issued_ms: u64,
    pub expires_ms: u64,
    /// Who has come in with it.
    pub guest: Option<UserId>,
    door: Option<Door>,
}

impl Invite {
    /// The event that has let the guest in.
    pub fn door(&self) -> Option<EventId> {
        self.door.map(|door| door.id)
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
    /// Every way the members have come in since they were out the last time.
    entrances: BTreeMap<UserId, BTreeSet<Entrance>>,
    standings: Standings,
    /// Everyone who has ever been a member. Kept after they leave: their old
    /// messages still count, and a revoked device stays revoked if they return.
    changes: BTreeMap<UserId, Vec<(Place, Status)>>,
    /// Whose events are a part of the history: devices of everyone who has ever
    /// been a member, and those that have let someone in.
    devices: BTreeMap<UserId, Devices>,
    /// Which event has added a device. Up to [`MAX_DEVICES`] for each person,
    /// also for those whom nobody has let in.
    registered: BTreeMap<UserId, BTreeMap<DeviceId, EventId>>,
    /// All devices with a valid certificate.
    certified: BTreeSet<(UserId, DeviceId)>,
    /// Devices that have let someone in. They stay a part of the history whatever
    /// becomes of their owner, or the guest would be out too.
    doors: BTreeSet<(UserId, DeviceId)>,
    invites: BTreeMap<EventId, Invite>,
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
        let claims = Claim::all(group, control);
        let mut order = Order::new(&claims);
        let mut timeline = Timeline::fold(group, &order, Cuts::default());
        loop {
            let new = timeline.new_decisions();
            if new.is_empty() {
                return timeline;
            }
            let mut has_changed = false;
            let mut people = BTreeSet::new();
            for decision in new {
                if let Cut::Person(user, _) = &decision.cut {
                    people.insert(*user);
                }
                has_changed |= timeline.cuts.add(decision);
            }
            has_changed |= order.update(&timeline.cuts, &people);
            // Most decisions say nothing new. A thief could write thousands of
            // them, so it matters that they cost nothing.
            if has_changed {
                timeline = Timeline::fold(group, &order, timeline.cuts);
            }
        }
    }

    fn fold(group: GroupId, order: &Order, cuts: Cuts) -> Timeline {
        let mut timeline = Timeline {
            group,
            members: BTreeMap::new(),
            ranks: BTreeMap::new(),
            past_ranks: BTreeMap::new(),
            entrances: BTreeMap::new(),
            standings: Standings::default(),
            changes: BTreeMap::new(),
            devices: BTreeMap::new(),
            registered: order.registered(),
            certified: order.claims().filter_map(Claim::certifies).collect(),
            doors: BTreeSet::new(),
            invites: BTreeMap::new(),
            verdicts: BTreeMap::new(),
            cuts,
            decisions: vec![],
        };
        // These speak for their author, wherever they stand.
        let is_personal = |claim: &Claim| {
            claim.is_owner_revocation() || matches!(claim.body, Ok(Body::DeviceAdd { .. }))
        };
        let (personal, others): (Vec<_>, Vec<_>) =
            order.0.iter().partition(|(_, claim)| is_personal(claim));
        for (place, claim) in others.into_iter().chain(personal) {
            let verdict = match &claim.body {
                // A newer schema: not for us to judge.
                Ok(Body::Unknown) => continue,
                Ok(Body::Erased) | Err(_) => Err(Reject::BadBody),
                Ok(body) => timeline.apply(claim, body, place),
            };
            timeline.verdicts.insert(claim.event.id, verdict);
        }
        timeline.list_devices();
        timeline
    }

    fn list_devices(&mut self) {
        let of_members = self.registered.iter();
        let of_members = of_members.filter(|(user, _)| self.changes.contains_key(user));
        let of_members =
            of_members.flat_map(|(user, devices)| devices.keys().map(|device| (*user, *device)));
        for (user, device) in of_members.chain(self.doors.iter().copied()) {
            let last_valid_seq = self.cuts.last_valid_seq(&user, &device);
            let devices = self.devices.entry(user).or_default();
            devices.insert(device, last_valid_seq);
        }
        for (user, member) in &mut self.members {
            member.devices = self.devices.get(user).cloned().unwrap_or_default();
        }
    }

    /// Those whose turn it is, without the ones that are in the cuts already.
    fn new_decisions(&self) -> Vec<Decision> {
        let is_new = |decision: &&Decision| !self.cuts.decisions.contains(&decision.id);
        let new = || self.decisions.iter().filter(is_new);
        let next = new().map(|decision| &decision.turn).min();
        let now = new().filter(|decision| Some(&decision.turn) == next);
        now.cloned().collect()
    }

    pub fn group(&self) -> GroupId {
        self.group
    }

    /// The members after all events.
    pub fn members(&self) -> &BTreeMap<UserId, Member> {
        &self.members
    }

    pub(crate) fn place(&self, event: &VerifiedEvent) -> Place {
        self.cuts.place(&event.content, event.order_key(), false)
    }

    /// Whether the device of the event was registered and not revoked before
    /// this event.
    pub(crate) fn is_from_good_device(&self, event: &EventContent, place: &Place) -> bool {
        self.is_registered(&event.author, &event.device) && !self.cuts.is_cut_off(event, place)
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
        let last_valid_seq = self.devices.get(user).and_then(|d| d.get(device));
        self.is_registered(user, device)
            && last_valid_seq.is_some_and(|last| last.is_none_or(|last| seq <= last))
    }

    /// The last event of a revoked device that counts.
    pub fn last_valid_seq(&self, user: &UserId, device: &DeviceId) -> Option<u64> {
        self.cuts.last_valid_seq(user, device)
    }

    /// All invites that admins have ever made.
    pub fn invites(&self) -> &BTreeMap<EventId, Invite> {
        &self.invites
    }

    /// Whether somebody can still come in with this invite, if it is not too
    /// late.
    pub fn check_invite(&self, id: &EventId) -> Result<(), Reject> {
        let invite = self.invites.get(id).ok_or(Reject::UnknownInvite)?;
        if invite.guest.is_some() {
            return Err(Reject::InviteUsed);
        }
        if let Some(closing) = self.cuts.closing(id) {
            return Err(closing.reason());
        }
        if !self.ranks.contains_key(&invite.author) {
            return Err(Reject::BadInvite);
        }
        Ok(())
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
        if let Body::GroupCreate { nonce, .. } = body {
            let first = self.changes.is_empty() && seq == 1;
            let own = GroupId::derive(author, device, hlc, *nonce) == self.group;
            if !(first && own && claim.is_signed) {
                return Err(Reject::BadGenesis);
            }
            self.standings.add(author, Entrance::ByAdmin);
            self.standings.promote(&author, at, |_| true);
            self.let_in(author, Entrance::ByAdmin);
            self.set_member(at, author, Role::Admin, false);
            return Ok(());
        }
        if self.changes.is_empty() {
            return Err(Reject::NoGroup);
        }
        match body {
            Body::DeviceAdd { .. } => return self.add_device(claim),
            Body::DeviceRevoke {
                device,
                last_valid_seq,
                owner_sig: Some(_),
                ..
            } => return self.revoke_own(claim, at, *device, *last_valid_seq),
            Body::MemberAdd {
                user,
                via: Admission::Invite(pass),
            } => return self.open_door(claim, at, *user, pass),
            _ => {}
        }

        let member = self.members.get(&author).ok_or(Reject::NotMember)?;
        let (is_admin, is_suspended) = (member.role == Role::Admin, member.suspended);
        let is_from_good_device = match claim.is_by_owner {
            true => self.is_registered(&author, &device),
            false => self.is_from_good_device(&claim.event.content, at),
        };
        if !is_from_good_device {
            return Err(Reject::BadDevice);
        }
        if is_suspended {
            return Err(Reject::Suspended);
        }
        let leaves = matches!(body, Body::MemberRemove { user, .. } if *user == author);
        if !is_admin && !leaves {
            return match body {
                Body::DeviceRevoke { user, .. } if *user == author => Err(Reject::NeedsOwnerKey),
                _ => Err(Reject::NotAdmin),
            };
        }

        match body {
            Body::DeviceRevoke {
                user,
                device,
                last_valid_seq,
                ..
            } => {
                if *user == author {
                    return Err(Reject::NeedsOwnerKey);
                }
                self.require_senior(&author, user)?;
                let cut = DeviceCut {
                    start: self.start(&author, user),
                    last_valid_seq: *last_valid_seq,
                };
                self.decide(claim, Cut::Device(*user, *device, cut));
                if !self.changes.contains_key(user) {
                    return Err(Reject::NotMember);
                }
            }
            Body::MemberAdd { user, .. } => {
                self.standings.add(*user, Entrance::ByAdmin);
                self.let_in(*user, Entrance::ByAdmin);
                if self.members.contains_key(user) {
                    return Err(Reject::AlreadyMember);
                }
                self.set_member(at, *user, Role::Member, false);
            }
            Body::MemberRemove { user, seen, .. } => {
                self.cut_off(claim, at, *user, seen)?;
                if let Some(rank) = self.rank_over(&author, user) {
                    self.standings.remove(user, at, &rank);
                }
                // Someone who has left may be removed once more. That is how a
                // senior admin puts an end to what comes from their past.
                if !self.changes.contains_key(user) {
                    return Err(Reject::NotMember);
                }
                if self.members.remove(user).is_some() {
                    self.entrances.remove(user);
                    self.end_rank(at, *user);
                    self.record(at, *user, Status::NotMember);
                }
            }
            Body::MemberRole {
                user,
                role: role @ Role::Member,
                seen,
                ..
            } => {
                self.cut_off(claim, at, *user, seen)?;
                if let Some(rank) = self.rank_over(&author, user) {
                    self.standings.demote(user, at, &rank);
                }
                let member = self.members.get(user).ok_or(Reject::NotMember)?;
                self.set_member(at, *user, *role, member.suspended);
            }
            Body::MemberRole {
                user,
                role: role @ Role::Admin,
                ..
            } => {
                let rank = &self.ranks[&author];
                let is_confirmed = |way: &Entrance| self.cuts.confirms(way, rank);
                self.standings.promote(user, at, is_confirmed);
                let member = self.members.get(user).ok_or(Reject::NotMember)?;
                // Otherwise the only admin left could be unable to act.
                if member.suspended {
                    return Err(Reject::AdminCannotBeSuspended);
                }
                // Or someone junior to them could say that it was not them who had
                // come in, and take away all they have decided.
                if member.role != Role::Admin && !self.entrances[user].iter().any(is_confirmed) {
                    return Err(Reject::NotConfirmed);
                }
                self.set_member(at, *user, *role, false);
            }
            Body::MemberSuspend {
                user,
                suspended: true,
                seen,
            } => {
                if *user == author {
                    return Err(Reject::AdminCannotBeSuspended);
                }
                self.cut_off(claim, at, *user, seen)?;
                if let Some(rank) = self.rank_over(&author, user) {
                    self.standings.suspend(user, at, &rank);
                }
                self.members.get(user).ok_or(Reject::NotMember)?;
                self.set_member(at, *user, Role::Member, true);
            }
            Body::MemberSuspend {
                user,
                suspended: false,
                ..
            } => {
                self.standings.restore(user);
                let member = self.members.get(user).ok_or(Reject::NotMember)?;
                self.set_member(at, *user, member.role, false);
            }
            Body::InviteCreate { expires_ms, .. } => {
                let invite = Invite {
                    author,
                    device,
                    issued_ms: hlc.ms,
                    expires_ms: *expires_ms,
                    guest: None,
                    door: None,
                };
                self.invites.insert(claim.event.id, invite);
            }
            Body::InviteSeen { invites } => {
                self.close_invites(claim, at, invites, false);
            }
            Body::InviteClose { invites } => {
                self.close_invites(claim, at, invites, true);
            }
            _ => unreachable!("build passes only control events, the rest is handled above"),
        }
        Ok(())
    }

    fn add_device(&self, claim: &Claim) -> Result<(), Reject> {
        let EventContent { author, device, .. } = claim.event.content;
        if !self.changes.contains_key(&author) {
            return Err(Reject::NotMember);
        }
        let devices = self.registered.get(&author);
        match devices.and_then(|devices| devices.get(&device)) {
            Some(event) if *event == claim.event.id => Ok(()),
            None if claim.is_signed => Err(Reject::TooManyDevices),
            _ => Err(Reject::BadDevice),
        }
    }

    /// The signature is enough: whoever has a stolen device does not have the key
    /// of the person. It does not matter when it was made and whether the owner
    /// is in the group now. But what they have decided as an admin before they
    /// stopped being one is not theirs to take back.
    fn revoke_own(
        &mut self,
        claim: &Claim,
        at: &Place,
        device: DeviceId,
        last_valid_seq: u64,
    ) -> Result<(), Reject> {
        let owner = claim.event.content.author;
        if !claim.is_by_owner {
            return Err(Reject::NeedsOwnerKey);
        }
        if !self.changes.contains_key(&owner) {
            return Err(Reject::NotMember);
        }
        if !self.is_registered(&owner, &claim.event.content.device) {
            return Err(Reject::BadDevice);
        }
        let past = self.past_ranks.get(&owner).map_or(&[][..], Vec::as_slice);
        let (ended, later) = past.split_at(past.partition_point(|(_, until)| until <= at));
        let start = ended.last().map(|(_, until)| until.clone());
        let later = later.first().map(|(since, _)| since);
        let turn = match later.or_else(|| self.ranks.get(&owner)) {
            Some(since) => Turn::Admin {
                since: since.clone(),
                by_device: false,
            },
            None => Turn::Nobody,
        };
        let cut = DeviceCut {
            start,
            last_valid_seq,
        };
        self.decisions.push(Decision {
            id: claim.event.id,
            turn,
            cut: Cut::Device(owner, device, cut),
        });
        Ok(())
    }

    /// The invite says who may come in. Whoever opens the door only says when, so
    /// it does not matter what becomes of them, and not even whether they have
    /// ever been a member: otherwise their friends could throw the guest out by
    /// throwing them out. A stranger cannot use that, because the program of a
    /// member does not talk to strangers.
    fn open_door(
        &mut self,
        claim: &Claim,
        at: &Place,
        user: UserId,
        pass: &Pass,
    ) -> Result<(), Reject> {
        let EventContent {
            author,
            device,
            seq,
            hlc,
            ..
        } = claim.event.content;
        if !self.owns(&author, &device) {
            return Err(Reject::BadDevice);
        }
        let id = claim.event.id;
        let invite = self.invites.get_mut(&pass.invite);
        let invite = invite.ok_or(Reject::UnknownInvite)?;
        if !claim.is_signed {
            return Err(Reject::BadInvite);
        }
        match self.cuts.closing(&pass.invite) {
            // As good as if the admin had added the person.
            Some(closing) if closing.door == Some(id) => {}
            Some(closing) => return Err(closing.reason()),
            None if !self.ranks.contains_key(&invite.author) => return Err(Reject::BadInvite),
            None if hlc.ms > invite.expires_ms => return Err(Reject::InviteExpired),
            None if invite.guest.is_some() => return Err(Reject::InviteUsed),
            None => {}
        }
        invite.guest = Some(user);
        invite.door = Some(Door {
            id,
            author,
            device,
            seq,
        });
        self.doors.insert((author, device));
        self.standings.add(user, Entrance::Invite(pass.invite));
        self.let_in(user, Entrance::Invite(pass.invite));
        // The invite is spent all the same. Otherwise this person could leave
        // "before that" and throw out whoever has come in with it since.
        if self.members.contains_key(&user) {
            return Err(Reject::AlreadyMember);
        }
        self.set_member(at, user, Role::Member, false);
        Ok(())
    }

    /// Everything the person has written that is not in `seen` comes after this
    /// event. That holds even if the event itself has nothing left to do: the
    /// person may have left "a moment before" exactly to escape it.
    fn cut_off(
        &mut self,
        claim: &Claim,
        at: &Place,
        user: UserId,
        seen: &Seen,
    ) -> Result<(), Reject> {
        let author = claim.event.content.author;
        let is_own = user == author;
        if is_own && !claim.is_by_owner {
            return Err(Reject::NeedsOwnerKey);
        }
        self.require_senior(&author, &user)?;
        let own_words = match self.rank_over(&author, &user) {
            Some(rank) => self.standings.own_words(&user, &rank),
            None => OwnWords::Stand,
        };
        let start = self.start(&author, &user);
        let cut = PersonCut::new(at, start, seen, own_words);
        self.decide(claim, Cut::Person(user, cut));
        Ok(())
    }

    fn close_invites(
        &mut self,
        claim: &Claim,
        at: &Place,
        invites: &[(EventId, Option<EventId>)],
        is_decided: bool,
    ) {
        let EventContent { author, device, .. } = claim.event.content;
        let closing = |door| Closing {
            door,
            is_decided,
            author,
            device,
            rank: self.ranks[&author].clone(),
            at: at.clone(),
        };
        let closings = invites.iter().map(|(id, door)| (*id, closing(*door)));
        let closings = closings.collect();
        self.decide(claim, Cut::Invites(closings));
    }

    fn decide(&mut self, claim: &Claim, cut: Cut) {
        let turn = match self.ranks.get(&claim.event.content.author) {
            Some(since) => Turn::Admin {
                since: since.clone(),
                by_device: !claim.is_by_owner,
            },
            None => Turn::Nobody,
        };
        self.decisions.push(Decision {
            id: claim.event.id,
            turn,
            cut,
        });
    }

    /// Since when the author is an admin, if they decide about someone else.
    fn rank_over(&self, author: &UserId, user: &UserId) -> Option<Place> {
        let rank = self.ranks.get(author);
        rank.filter(|_| author != user).cloned()
    }

    fn start(&self, author: &UserId, user: &UserId) -> Start {
        let past = self.past_ranks.get(user)?;
        match self.ranks.get(author) {
            Some(rank) => last_before(past, rank),
            None => past.last().map(|(_, until)| until.clone()),
        }
    }

    /// Whether what this person decides about the other one would count now.
    pub fn may_decide_about(&self, admin: &UserId, user: &UserId) -> bool {
        self.rank_over(admin, user).is_some() && self.require_senior(admin, user).is_ok()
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

    /// Whoever has ever used this device, also if it is revoked or if they are not
    /// in the group any more.
    pub fn owners(&self, device: &DeviceId) -> impl Iterator<Item = UserId> {
        let everyone = self.devices.iter();
        let owners = everyone.filter(|(_, devices)| devices.contains_key(device));
        owners.map(|(user, _)| *user)
    }

    /// Whether the device is or was registered to anyone.
    pub fn knows_device(&self, device: &DeviceId) -> bool {
        self.owners(device).next().is_some()
    }

    /// Whether events of this device are a part of the history. It does not depend
    /// on any others.
    pub fn has_device(&self, user: &UserId, device: &DeviceId) -> bool {
        let devices = self.devices.get(user);
        devices.is_some_and(|devices| devices.contains_key(device))
    }

    /// Whether the device has a certificate of this person and is within their
    /// limit.
    pub fn is_registered(&self, user: &UserId, device: &DeviceId) -> bool {
        let devices = self.registered.get(user);
        devices.is_some_and(|devices| devices.contains_key(device))
    }

    fn owns(&self, user: &UserId, device: &DeviceId) -> bool {
        self.certified.contains(&(*user, *device))
    }

    fn let_in(&mut self, user: UserId, way: Entrance) {
        self.entrances.entry(user).or_default().insert(way);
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
        if changes.last().is_none_or(|(_, last)| *last != status) {
            changes.push((at.clone(), status));
        }
    }
}

/// All claims from the first to the last.
struct Order<'a>(Vec<(Place, &'a Claim<'a>)>);

impl<'a> Order<'a> {
    fn new(claims: &'a [Claim<'a>]) -> Order<'a> {
        let place = |claim: &Claim| Place::from(claim.event.order_key());
        let mut order: Vec<_> = claims.iter().map(|claim| (place(claim), claim)).collect();
        order.sort_by(|(a, _), (b, _)| a.cmp(b));
        Order(order)
    }

    /// Takes into account what was decided about these people. Returns whether
    /// anything stands elsewhere now.
    fn update(&mut self, cuts: &Cuts, people: &BTreeSet<UserId>) -> bool {
        let mut has_changed = false;
        for (place, claim) in &mut self.0 {
            let event = &claim.event.content;
            if claim.stands_alone() || !people.contains(&event.author) {
                continue;
            }
            let new = cuts.place(event, claim.event.order_key(), claim.is_by_owner);
            has_changed |= new != *place;
            *place = new;
        }
        if has_changed {
            self.0.sort_by(|(a, _), (b, _)| a.cmp(b));
        }
        has_changed
    }

    fn claims(&self) -> impl Iterator<Item = &'a Claim<'a>> {
        self.0.iter().map(|(_, claim)| *claim)
    }

    fn registered(&self) -> BTreeMap<UserId, BTreeMap<DeviceId, EventId>> {
        let mut registered: BTreeMap<UserId, BTreeMap<_, _>> = BTreeMap::new();
        for claim in self.claims() {
            let Some((user, device)) = claim.certifies() else {
                continue;
            };
            let devices = registered.entry(user).or_default();
            if devices.len() < MAX_DEVICES {
                devices.entry(device).or_insert(claim.event.id);
            }
        }
        registered
    }
}

/// When the last of these times that began before `rank` was over. They go one
/// after another.
fn last_before(past: &[(Place, Place)], rank: &Place) -> Option<Place> {
    let began = past.partition_point(|(since, _)| since < rank);
    past[..began].last().map(|(_, until)| until.clone())
}

#[cfg(test)]
mod tests;
