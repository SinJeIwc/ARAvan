//! Who is in the group and what they may do, derived from control events.
//!
//! The events are folded in the order of `(hlc, id)`, the same for every peer.
//! An accepted event changes the state from its own position on; of two events
//! that contradict each other, the earlier one wins. The only exception is a
//! device revoked by its owner: that counts from the beginning.

use std::collections::{BTreeMap, BTreeSet};

use crate::body::{Admission, Body, Role, is_control_kind};
use crate::event::{EventContent, OrderKey, VerifiedEvent};
use crate::ids::{DeviceId, EventId, GroupId, InviteId, UserId};
use crate::invite::SignedInvite;
use crate::keys::{DeviceCert, verify_revocation};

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

#[derive(Clone, Debug)]
pub struct Timeline {
    group: GroupId,
    members: BTreeMap<UserId, Member>,
    /// Everyone who has ever been a member. Kept after they leave: their old
    /// messages still count, and a revoked device stays revoked if they return.
    devices: BTreeMap<UserId, Devices>,
    changes: BTreeMap<UserId, Vec<(OrderKey, Status)>>,
    used_invites: BTreeSet<InviteId>,
    revoked_invites: BTreeSet<InviteId>,
    owner_cuts: BTreeMap<(UserId, DeviceId), u64>,
    certified: BTreeSet<(UserId, DeviceId)>,
    verdicts: BTreeMap<EventId, Result<(), Reject>>,
}

impl Timeline {
    /// Accepts events in any order and with duplicates, and looks only at
    /// control events.
    pub fn build(group: GroupId, events: &[VerifiedEvent]) -> Timeline {
        let mut timeline = Timeline {
            group,
            members: BTreeMap::new(),
            devices: BTreeMap::new(),
            changes: BTreeMap::new(),
            used_invites: BTreeSet::new(),
            revoked_invites: BTreeSet::new(),
            owner_cuts: BTreeMap::new(),
            certified: BTreeSet::new(),
            verdicts: BTreeMap::new(),
        };
        let mut control: Vec<&VerifiedEvent> = events
            .iter()
            .filter(|e| is_control_kind(&e.content.kind))
            .collect();
        control.sort_by_key(|e| e.order_key());
        control.dedup_by_key(|e| e.id);
        for event in &control {
            timeline.collect_timeless(event);
        }
        for event in control {
            let verdict = match event.body() {
                // A newer schema: not for us to judge.
                Ok(Body::Unknown) => continue,
                Ok(Body::Erased) | Err(_) => Err(Reject::BadBody),
                Ok(body) => timeline.apply(event, body),
            };
            timeline.verdicts.insert(event.id, verdict);
        }
        for (user, member) in &mut timeline.members {
            member.devices = timeline.devices.get(user).cloned().unwrap_or_default();
        }
        timeline
    }

    pub fn group(&self) -> GroupId {
        self.group
    }

    /// The members after all events.
    pub fn members(&self) -> &BTreeMap<UserId, Member> {
        &self.members
    }

    /// The status set by the changes strictly before `at`.
    pub fn status_at(&self, user: &UserId, at: &OrderKey) -> Status {
        let changes = self.changes.get(user).map_or(&[][..], Vec::as_slice);
        match changes.partition_point(|(key, _)| key < at) {
            0 => Status::NotMember,
            n => changes[n - 1].1,
        }
    }

    /// Whether the device belongs to the user and its event `seq` counts.
    /// A revocation cuts by number, not by time: the thief of a device can
    /// put any time into its events.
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
        }));
        let events = self.verdicts.keys().chain(old.verdicts.keys());
        let changed = |id: &&EventId| self.verdicts.get(id) != old.verdicts.get(id);
        again.events.extend(events.filter(changed));
    }

    /// Finds what counts whatever its place in the order: certificates, and
    /// devices revoked by their owners. The order of events must not matter here: the thief of the
    /// device can put any time into them, and could otherwise remove the owner
    /// or revoke their new device a moment "before" being cut off.
    fn collect_timeless(&mut self, event: &VerifiedEvent) {
        if let Ok(Body::DeviceAdd { cert }) = event.body() {
            let EventContent { author, device, .. } = event.content;
            let own = self.certified.iter().filter(|(user, _)| *user == author);
            if own.count() < MAX_DEVICES && self.is_cert_for(&cert, author, device) {
                self.certified.insert((author, device));
            }
        }
        if let Ok(Body::DeviceRevoke {
            device,
            last_valid_seq,
            owner_sig: Some(sig),
        }) = event.body()
        {
            let owner = event.content.author;
            if event.content.group == self.group
                && verify_revocation(self.group, owner, device, last_valid_seq, &sig)
            {
                self.owner_cuts
                    .entry((owner, device))
                    .and_modify(|last| *last = last_valid_seq.min(*last))
                    .or_insert(last_valid_seq);
            }
        }
    }

    fn apply(&mut self, event: &VerifiedEvent, body: Body) -> Result<(), Reject> {
        let EventContent {
            group,
            author,
            device,
            seq,
            channel,
            ..
        } = event.content;
        let at = event.order_key();
        if group != self.group {
            return Err(Reject::WrongGroup);
        }
        if channel.is_some() {
            return Err(Reject::ChannelNotAllowed);
        }
        if let Body::DeviceRevoke {
            device,
            last_valid_seq,
            owner_sig: Some(sig),
        } = &body
        {
            // Already in force, see `collect_timeless`.
            return if verify_revocation(group, author, *device, *last_valid_seq, sig) {
                Ok(())
            } else {
                Err(Reject::NeedsOwnerKey)
            };
        }
        if let Body::GroupCreate { nonce, cert, .. } = &body {
            let first = self.changes.is_empty() && seq == 1;
            let own = GroupId::derive(author, device, at.0, *nonce) == group;
            if !(first && own && self.is_cert_for(cert, author, device)) {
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

        if let Body::DeviceAdd { cert } = &body {
            let known = self.has_device(&author, &device);
            if known || !self.is_cert_for(cert, author, device) {
                return Err(Reject::BadDevice);
            }
            if self.devices.get(&author).map_or(0, BTreeMap::len) >= MAX_DEVICES {
                return Err(Reject::TooManyDevices);
            }
            self.register(author, device);
            return Ok(());
        }
        // The right to join comes from the invite, so a guest does not lose it
        // when the device that let them in turns out to be revoked.
        let by_invite = matches!(
            &body,
            Body::MemberAdd {
                via: Admission::Invite { .. },
                ..
            }
        );
        if !(self.device_ok(&author, &device, seq)
            || by_invite && self.has_device(&author, &device))
        {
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
                if self.has_device(&author, &device) {
                    return Err(Reject::NeedsOwnerKey);
                }
                require_admin(is_admin)?;
                let owners: Vec<UserId> = self
                    .devices
                    .iter()
                    .filter(|(_, devices)| devices.contains_key(&device))
                    .map(|(user, _)| *user)
                    .collect();
                if owners.is_empty() {
                    return Err(Reject::BadDevice);
                }
                for owner in owners {
                    self.revoke(&owner, &device, last_valid_seq);
                }
            }
            Body::MemberAdd { user, via } => {
                let invite = match &via {
                    Admission::ByAdmin => {
                        require_admin(is_admin)?;
                        None
                    }
                    Admission::Invite { invite, secret } => {
                        self.check_invite(invite, secret, at.0.ms)?;
                        Some(invite.id())
                    }
                };
                if self.members.contains_key(&user) {
                    return Err(Reject::AlreadyMember);
                }
                self.used_invites.extend(invite);
                self.set_member(at, user, Role::Member, false);
            }
            Body::MemberRemove { user } => {
                if user != author {
                    require_admin(is_admin)?;
                }
                self.require_another_admin(&user)?;
                self.members.remove(&user);
                self.record(at, user, Status::NotMember);
            }
            Body::MemberRole { user, role } => {
                require_admin(is_admin)?;
                let member = self.members.get(&user).ok_or(Reject::NotMember)?;
                let suspended = member.suspended;
                match role {
                    // Otherwise the only admin left could be unable to act.
                    Role::Admin if suspended => return Err(Reject::AdminCannotBeSuspended),
                    Role::Admin => {}
                    Role::Member => self.require_another_admin(&user)?,
                }
                self.set_member(at, user, role, suspended);
            }
            Body::MemberSuspend { user, suspended } => {
                require_admin(is_admin)?;
                let member = self.members.get(&user).ok_or(Reject::NotMember)?;
                if member.role == Role::Admin {
                    return Err(Reject::AdminCannotBeSuspended);
                }
                self.set_member(at, user, Role::Member, suspended);
            }
            Body::InviteRevoke { invite } => {
                require_admin(is_admin)?;
                self.require_open(&invite)?;
                self.revoked_invites.insert(invite);
            }
            _ => unreachable!("build passes only control events, the rest is handled above"),
        }
        Ok(())
    }

    fn check_invite(
        &self,
        signed: &SignedInvite,
        secret: &[u8; 32],
        now_ms: u64,
    ) -> Result<(), Reject> {
        let invite = &signed.invite;
        let from_admin = self
            .members
            .get(&invite.admin)
            .is_some_and(|m| m.role == Role::Admin);
        if invite.group != self.group
            || !from_admin
            || !signed.secret_matches(secret)
            || !signed.verify_sig()
        {
            return Err(Reject::BadInvite);
        }
        if now_ms > invite.expires_ms {
            return Err(Reject::InviteExpired);
        }
        self.require_open(&signed.id())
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

    /// Fails if `user` is not a member or is the only admin.
    fn require_another_admin(&self, user: &UserId) -> Result<(), Reject> {
        let member = self.members.get(user).ok_or(Reject::NotMember)?;
        let admins = self.members.values().filter(|m| m.role == Role::Admin);
        if member.role == Role::Admin && admins.count() == 1 {
            return Err(Reject::LastAdmin);
        }
        Ok(())
    }

    fn is_cert_for(&self, cert: &DeviceCert, user: UserId, device: DeviceId) -> bool {
        (cert.group, cert.user, cert.device) == (self.group, user, device) && cert.verify()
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

    fn register(&mut self, user: UserId, device: DeviceId) {
        let cut = self.owner_cuts.get(&(user, device)).copied();
        self.devices.entry(user).or_default().insert(device, cut);
    }

    fn revoke(&mut self, user: &UserId, device: &DeviceId, last_valid_seq: u64) {
        if let Some(last) = self.devices.get_mut(user).and_then(|d| d.get_mut(device)) {
            *last = Some(last.map_or(last_valid_seq, |old| old.min(last_valid_seq)));
        }
    }

    fn set_member(&mut self, at: OrderKey, user: UserId, role: Role, suspended: bool) {
        let member = Member {
            role,
            suspended,
            devices: Devices::new(), // filled in at the end of `build`
        };
        self.members.insert(user, member);
        let status = if suspended {
            Status::Suspended(role)
        } else {
            Status::Active(role)
        };
        self.record(at, user, status);
    }

    fn record(&mut self, at: OrderKey, user: UserId, status: Status) {
        self.changes.entry(user).or_default().push((at, status));
    }
}

fn require_admin(is_admin: bool) -> Result<(), Reject> {
    if is_admin {
        Ok(())
    } else {
        Err(Reject::NotAdmin)
    }
}
