//! Who has come in with which invite.
//!
//! The door is opened by any member, and the time on the event is whatever their
//! program says. So whoever knows a link could say later that somebody else had
//! come in with it earlier. That is why an admin names the event that has really
//! let the guest in, and from then on nothing else counts. The programs of admins
//! do it by themselves, see [`Timeline::about_invites`]. What a program has only
//! seen is less than what an admin has decided, and the first to see it is right:
//! someone who was offline for a month may have heard of the wrong guest first.

use super::{Invite, Place, Reject, Timeline};
use crate::body::{Body, Closings, MAX_CLOSINGS, Role, Uses};
use crate::event::VerifiedEvent;
use crate::ids::{DeviceId, EventId, UserId};

/// How someone has become a member.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) enum Entrance {
    ByAdmin,
    Invite(EventId),
}

/// The event that has let someone in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Door {
    pub id: EventId,
    pub author: UserId,
    pub device: DeviceId,
    pub seq: u64,
}

/// What an admin has said about an invite.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Closing {
    pub door: Option<EventId>,
    /// Not only seen.
    pub is_decided: bool,
    pub author: UserId,
    pub device: DeviceId,
    /// Since when the author is an admin.
    pub rank: Place,
    pub at: Place,
}

impl Closing {
    pub fn overrules(&self, other: &Closing) -> bool {
        match (self.is_decided, other.is_decided) {
            (true, true) if self.rank == other.rank => self.at >= other.at,
            (true, true) => self.rank < other.rank,
            (false, false) => self.at < other.at,
            (is_decided, _) => is_decided,
        }
    }

    /// Whether an admin with this rank may decide otherwise.
    fn yields_to(&self, rank: &Place) -> bool {
        !self.is_decided || rank <= &self.rank
    }

    /// Why nobody else comes in with the invite.
    pub fn reason(&self) -> Reject {
        match self.door {
            Some(_) => Reject::InviteUsed,
            None => Reject::InviteRevoked,
        }
    }
}

impl Timeline {
    /// What the program of an admin has to say about invites before it writes
    /// this decision, or at any time if there is none. `events` are those from
    /// which the timeline was built. Empty if `author` is not an admin.
    pub fn about_invites(
        &self,
        events: &[VerifiedEvent],
        author: &UserId,
        decision: Option<&Body>,
    ) -> Vec<Body> {
        // Whatever was written on a stolen device is not to be confirmed.
        let without = match decision {
            Some(Body::DeviceRevoke {
                user,
                device,
                last_valid_seq,
                ..
            }) => Some(self.without(events, (user, device), *last_valid_seq)),
            _ => None,
        };
        let known = without.as_ref().unwrap_or(self);
        let Some(rank) = known.ranks.get(author) else {
            return vec![];
        };
        let closings = match decision {
            Some(
                Body::MemberRemove { user, .. }
                | Body::MemberSuspend {
                    user,
                    suspended: true,
                    ..
                }
                | Body::MemberRole {
                    user,
                    role: Role::Member,
                    ..
                },
            ) => known.loose_ends(rank, |theirs, _| theirs == user),
            Some(Body::MemberRole { user, .. }) => known.unconfirmed(rank, user),
            Some(Body::DeviceRevoke {
                user,
                device,
                last_valid_seq,
                ..
            }) => {
                let mut closings = known.loose_ends(rank, |by, on| (by, on) == (user, device));
                let is_later = |door: &Door| {
                    (door.author, door.device) == (*user, *device) && door.seq > *last_valid_seq
                };
                closings.extend(self.doors_to_undo(known, rank, is_later));
                closings.sort();
                closings.dedup();
                closings
            }
            _ => vec![],
        };
        let used = known.left_open();
        let used = used.chunks(MAX_CLOSINGS).map(|part| Body::InviteUsed {
            invites: part.to_vec(),
        });
        let closed = closings.chunks(MAX_CLOSINGS).map(|part| Body::InviteClose {
            invites: part.to_vec(),
        });
        used.chain(closed).collect()
    }

    /// Those who have come in with an invite while no admin has said so yet.
    fn left_open(&self) -> Uses {
        let open = |id: &EventId| self.cuts.closing(id).is_none();
        let invites = self.invites.iter().filter(|(id, _)| open(id));
        let used = invites.filter_map(|(id, invite)| Some((*id, invite.door()?)));
        used.collect()
    }

    /// The invites that this person could still misuse, because they have made
    /// them, or have said that someone came in, and nobody has seen it.
    fn loose_ends(&self, rank: &Place, is_theirs: impl Fn(&UserId, &DeviceId) -> bool) -> Closings {
        let unused = self
            .invites
            .iter()
            .filter(|(_, invite)| invite.door.is_none());
        let loose = unused.filter(|(id, invite)| match self.cuts.closing(id) {
            None => is_theirs(&invite.author, &invite.device),
            Some(closing) => {
                let may_open = closing.door.is_some() && closing.yields_to(rank);
                may_open && is_theirs(&closing.author, &closing.device)
            }
        });
        loose.map(|(id, _)| (*id, None)).collect()
    }

    /// The way this person has come in, if it takes a word of this admin to make
    /// them an admin too.
    fn unconfirmed(&self, rank: &Place, user: &UserId) -> Closings {
        let entrances = self.entrances.get(user).into_iter().flatten();
        let mut confirmed = entrances
            .clone()
            .filter(|way| self.cuts.confirms(way, rank));
        if confirmed.next().is_some() {
            return vec![];
        }
        let invites = entrances.filter_map(|way| match way {
            Entrance::Invite(id) => Some((*id, self.invites.get(id)?.door())),
            Entrance::ByAdmin => None,
        });
        invites.collect()
    }

    /// The group as it would be if the device had written nothing after this
    /// number.
    fn without(
        &self,
        events: &[VerifiedEvent],
        device: (&UserId, &DeviceId),
        last_valid_seq: u64,
    ) -> Timeline {
        let counts = |event: &&VerifiedEvent| {
            let content = &event.content;
            (&content.author, &content.device) != device || content.seq <= last_valid_seq
        };
        let counted: Vec<_> = events.iter().filter(counts).cloned().collect();
        Timeline::build(self.group, &counted)
    }

    /// Who had come in with the invites in truth, where the thief has let someone
    /// in.
    fn doors_to_undo(
        &self,
        known: &Timeline,
        rank: &Place,
        is_by_thief: impl Fn(&Door) -> bool,
    ) -> Closings {
        let by_thief = |invite: &Invite| invite.door.as_ref().is_some_and(&is_by_thief);
        let opened = self.invites.iter().filter(|(_, invite)| by_thief(invite));
        let may_decide = |id: &EventId| {
            let closing = known.cuts.closing(id);
            closing.is_none_or(|closing| closing.yields_to(rank))
        };
        let undo = opened.filter_map(|(id, _)| Some((*id, known.invites.get(id)?.door())));
        undo.filter(|(id, _)| may_decide(id)).collect()
    }
}
