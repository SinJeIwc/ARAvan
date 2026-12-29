//! Who has come in with which invite.
//!
//! The door is opened by any member, and the time on the event is whatever their
//! program says. So whoever knows a link could say later that somebody else had
//! come in with it earlier. That is why an admin names the event that has really
//! let the guest in, and from then on nothing else counts. The programs of admins
//! do it by themselves, see [`Timeline::about_invites`]. What a program has only
//! seen is less than what an admin has decided, and the first to see it is right:
//! someone who was offline for a month may have heard of the wrong guest first.

use std::collections::BTreeSet;

use super::cuts::Cut;
use super::{Place, Reject, Timeline};
use crate::body::{Admission, Body, Closings, MAX_CLOSINGS, Role};
use crate::event::VerifiedEvent;
use crate::ids::{DeviceId, EventId, UserId};
use crate::rights::{Right, Rights};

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

    /// Why nobody else comes in with the invite.
    pub fn reason(&self) -> Reject {
        match self.door {
            Some(_) => Reject::InviteUsed,
            None => Reject::InviteRevoked,
        }
    }
}

impl Timeline {
    /// What the program of `author` has to say about invites before it writes
    /// this decision, or at any time if there is none. `events` are those from
    /// which the timeline was built. Whoever is not an admin has something to say
    /// only about their own ones.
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
        if !known.ranks.contains_key(author) {
            let own = known.own_to_cancel(author, decision);
            return parts(own, |invites| Body::InviteClose { invites });
        }
        let mut seen = known.not_said_by(author);
        seen.extend(known.dead());
        let mut closed = vec![];
        match decision {
            Some(Body::MemberRole {
                user,
                role: Role::Admin,
                ..
            }) => closed.extend(known.way_in(author, user)),
            Some(
                decision @ (Body::MemberRemove { user, .. }
                | Body::MemberSuspend {
                    user,
                    suspended: true,
                    ..
                }
                | Body::MemberRole { user, .. }),
            ) => {
                let is_theirs = |by: &UserId, _: &DeviceId| by == user;
                let rights = match decision {
                    Body::MemberRole { role, .. } => known.roles.rights(*role, None),
                    _ => Rights::NONE,
                };
                if !rights.has(Right::Invite) {
                    seen.extend(known.unused(is_theirs));
                }
                closed.extend(known.kept_in_reserve(is_theirs));
            }
            Some(Body::DeviceRevoke {
                user,
                device,
                last_valid_seq,
                ..
            }) => {
                let is_theirs = |by: &UserId, on: &DeviceId| (by, on) == (user, device);
                seen.extend(known.unused(is_theirs));
                closed.extend(known.kept_in_reserve(is_theirs));
                let by_thief = events.iter().filter(|event| {
                    is_theirs(&event.content.author, &event.content.device)
                        && event.content.seq > *last_valid_seq
                });
                closed.extend(known.opened_by(by_thief));
            }
            _ => {}
        }
        let mut say = parts(seen, |invites| Body::InviteSeen { invites });
        say.extend(parts(closed, |invites| Body::InviteClose { invites }));
        say
    }

    /// Those who leave or give up a device do not leave links behind. Who still
    /// has them is not known, and one day the right to invite may come back.
    fn own_to_cancel(&self, author: &UserId, decision: Option<&Body>) -> Closings {
        if !self.rights(author).has(Right::Invite) {
            return vec![];
        }
        let mut own = match decision {
            Some(Body::MemberRemove { user, .. }) if user == author => {
                self.unused(|by, _| by == author)
            }
            Some(Body::DeviceRevoke { user, device, .. }) if user == author => {
                self.unused(|by, on| (by, on) == (user, device))
            }
            _ => vec![],
        };
        own.retain(|(id, _)| !self.invites[id].is_cancelled);
        own
    }

    /// The invites that let nobody in any more, while no admin has said so yet:
    /// their author has cancelled them or may not invite now. The time on the
    /// event that opens the door could still be from before that.
    fn dead(&self) -> Closings {
        let unused = self.unused(|_, _| true).into_iter();
        let dead = unused.filter(|(id, _)| {
            let invite = &self.invites[id];
            invite.is_cancelled || !self.rights(&invite.author).has(Right::Invite)
        });
        dead.collect()
    }

    /// Those who have come in with an invite while this admin has not said so yet.
    /// It does not matter that another one has: they may turn out to be a thief.
    fn not_said_by(&self, author: &UserId) -> Closings {
        let said = self.said_by(author, |_| true);
        let invites = self.invites.iter().filter(|(id, _)| !said.contains(id));
        let used = invites.filter_map(|(id, invite)| Some((*id, Some(invite.door()?))));
        used.collect()
    }

    /// The invites with which someone has come in according to this admin.
    fn said_by(&self, author: &UserId, counts: impl Fn(&Closing) -> bool) -> BTreeSet<&EventId> {
        let words = self
            .decisions
            .iter()
            .filter_map(|decision| match &decision.cut {
                Cut::Invites(closings) => Some(closings),
                _ => None,
            });
        let own = words.flatten().filter(|(_, closing)| {
            closing.author == *author && closing.door.is_some() && counts(closing)
        });
        own.map(|(id, _)| id).collect()
    }

    /// The invites that this person has made and nobody has used. An admin who was
    /// offline may be wrong about that, so for them it is not a decision.
    fn unused(&self, is_theirs: impl Fn(&UserId, &DeviceId) -> bool) -> Closings {
        let unused = self.invites.iter().filter(|(id, invite)| {
            invite.door.is_none()
                && self.cuts.closing(id).is_none()
                && is_theirs(&invite.author, &invite.device)
        });
        unused.map(|(id, _)| (*id, None)).collect()
    }

    /// The invites with which someone has come in according to this person, while
    /// nobody has heard of it. The event could still turn up.
    fn kept_in_reserve(&self, is_theirs: impl Fn(&UserId, &DeviceId) -> bool) -> Closings {
        let unused = self.invites.iter().filter(|(_, i)| i.door.is_none());
        let reserved = unused.filter(|(id, _)| {
            self.cuts.closing(id).is_some_and(|closing| {
                closing.door.is_some() && is_theirs(&closing.author, &closing.device)
            })
        });
        reserved.map(|(id, _)| (*id, None)).collect()
    }

    /// How this person has come in, for the admin who makes them an admin too.
    fn way_in(&self, author: &UserId, user: &UserId) -> Closings {
        let said = self.said_by(author, |closing| closing.is_decided);
        let entrances = self.entrances.get(user).into_iter().flatten();
        let door = |id| match self.invites.get(id) {
            Some(invite) => invite.door(),
            // The invite is void, but another admin has decided that they stay.
            None => self.cuts.closing(id)?.door,
        };
        let invites = entrances.filter_map(|way| match way {
            Entrance::Invite(id) if !said.contains(id) => Some((*id, door(id))),
            _ => None,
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

    /// Who has come in in truth with the invites that a thief has used. That may
    /// have been in vain, because the thief had closed the invite before. But the
    /// right to come in does not go away with the stolen device, and it would
    /// count as soon as the rest is undone.
    fn opened_by<'a>(&self, thief: impl Iterator<Item = &'a VerifiedEvent>) -> Closings {
        let opened = thief.filter_map(|event| match event.body() {
            Ok(Body::MemberAdd {
                via: Admission::Invite(pass),
                ..
            }) => Some(pass.invite),
            _ => None,
        });
        let undone = opened.filter_map(|id| Some((id, self.invites.get(&id)?.door())));
        undone.collect()
    }
}

/// As many events as it takes.
fn parts(mut invites: Closings, say: impl Fn(Closings) -> Body) -> Vec<Body> {
    invites.sort();
    invites.dedup();
    let parts = invites.chunks(MAX_CLOSINGS);
    parts.map(|part| say(part.to_vec())).collect()
}

#[cfg(test)]
mod tests;
