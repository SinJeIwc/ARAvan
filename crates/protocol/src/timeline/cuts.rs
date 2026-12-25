//! What decisions take away from the past.
//!
//! The author of an event chooses its time, so time alone would let someone who
//! was removed undo that "a moment before". That is why a decision names the
//! last events that still count, and whatever is not among them comes after it.
//!
//! A decision may be a lie as well: a junior admin could say that they have seen
//! nothing. So it only concerns those who are junior to its author, and only
//! since they are. That holds also for what follows from it.

use std::collections::{BTreeMap, BTreeSet};

use super::Invite;
use super::standing::OwnWords;
use crate::body::{Guests, Seen};
use crate::event::{EventContent, OrderKey};
use crate::ids::{DeviceId, EventId, UserId};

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

/// An event that takes something away.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Decision {
    pub id: EventId,
    pub turn: Turn,
    pub cut: Cut,
}

/// When a decision is taken into account. What it cuts off may hold other
/// decisions, so the most senior admin speaks first. Whatever falls because of
/// that is junior to them.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) enum Turn {
    Admin {
        since: Place,
        /// The person comes before their device: they may say it was stolen.
        by_device: bool,
    },
    /// Of someone who is not an admin. It concerns nobody but themselves.
    Nobody,
}

#[derive(Clone, PartialEq, Debug)]
pub(super) enum Cut {
    Device(UserId, DeviceId, DeviceCut),
    Person(UserId, PersonCut),
    /// Since when the one who has cancelled it is an admin.
    Invite(EventId, Place),
}

/// The device was revoked: its later events do not count.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct DeviceCut {
    pub reach: Reach,
    pub last_valid_seq: u64,
    pub guests: Guests,
}

/// Someone was removed, suspended, or stopped being an admin: everything that
/// is not in `seen` was written after that.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct PersonCut {
    pub at: Place,
    pub reach: Reach,
    pub devices: BTreeMap<DeviceId, u64>,
    pub guests: Guests,
    /// What the person has said with their own key is another matter.
    pub own_words: OwnWords,
}

impl PersonCut {
    pub fn new(at: &Place, reach: Reach, seen: &Seen, own_words: OwnWords) -> PersonCut {
        PersonCut {
            at: at.clone(),
            reach,
            devices: seen.devices.iter().copied().collect(),
            guests: seen.guests.clone(),
            own_words,
        }
    }

    fn has_seen(&self, event: &EventContent) -> bool {
        let last = self.devices.get(&event.device);
        last.is_some_and(|last| event.seq <= *last)
    }
}

/// How far into the past a decision reaches.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub(super) struct Reach {
    /// Until then the person was senior to the author of the decision, or an
    /// admin whose word stands, if they decide about themselves.
    pub start: Option<Place>,
    /// Since when the author is an admin. `None` if they decide about themselves.
    pub rank: Option<Place>,
}

impl Reach {
    /// Not the step with which the person has stopped being an admin: it is the
    /// last one of that time.
    fn covers(&self, place: &Place) -> bool {
        is_after(place, &self.start)
    }

    /// Whether it says anything about those who have come in at this time. If
    /// they did before the author became an admin, they may be senior now.
    fn covers_guests(&self, at: &Place) -> bool {
        self.rank.as_ref().is_none_or(|rank| rank <= at)
    }
}

fn is_after(place: &Place, start: &Option<Place>) -> bool {
    start.as_ref().is_none_or(|start| start < place)
}

/// What the decisions of all admins have cut off. It has to be known before the
/// first event is judged, because what is cut off may stand before the decision.
#[derive(Clone, Debug, Default)]
pub(super) struct Cuts {
    /// Which decisions are here already.
    pub decisions: BTreeSet<EventId>,
    devices: BTreeMap<(UserId, DeviceId), Vec<DeviceCut>>,
    people: BTreeMap<UserId, Vec<PersonCut>>,
    invites: BTreeMap<EventId, Place>,
}

impl Cuts {
    pub fn add(&mut self, decision: Decision) {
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

    pub fn place(&self, event: &EventContent, time: OrderKey, is_by_owner: bool) -> Place {
        let mut place = Place::from(time);
        for cut in self.of_person(&event.author) {
            let covers = match (&cut.own_words, is_by_owner) {
                (_, false) => cut.reach.covers(&place),
                (OwnWords::Stand, true) => false,
                (OwnWords::MovedSince(start), true) => is_after(&place, start),
            };
            if !cut.has_seen(event) && place < cut.at && covers {
                place = Place::right_after(&cut.at, time);
            }
        }
        place
    }

    pub fn is_cut_off(&self, event: &EventContent, place: &Place) -> bool {
        self.of_device(&event.author, &event.device)
            .iter()
            .any(|cut| event.seq > cut.last_valid_seq && cut.reach.covers(place))
    }

    /// Whether this guest cannot come in with the invite at this time. `None`
    /// asks about someone who comes in now.
    pub fn closes(&self, id: &EventId, invite: &Invite, guest: Option<(&UserId, &Place)>) -> bool {
        let is_known = |guests: &Guests| {
            guest.is_some_and(|(guest, _)| {
                let mut known = guests.iter();
                known.any(|(invite, user)| (invite, user) == (id, guest))
            })
        };
        let concerns = |reach: &Reach| {
            reach.covers(&invite.at) && guest.is_none_or(|(_, at)| reach.covers_guests(at))
        };
        let cancelled = self.invites.get(id);
        let mut devices = self.of_device(&invite.author, &invite.device).iter();
        let mut people = self.of_person(&invite.author).iter();
        cancelled.is_some_and(|rank| guest.is_none_or(|(_, at)| rank <= at))
            || devices.any(|cut| concerns(&cut.reach) && !is_known(&cut.guests))
            || people
                .any(|cut| invite.at < cut.at && concerns(&cut.reach) && !is_known(&cut.guests))
    }

    /// The last event of a device that counts, if the device is revoked.
    pub fn last_valid_seq(&self, user: &UserId, device: &DeviceId) -> Option<u64> {
        let cuts = self.of_device(user, device).iter();
        cuts.map(|cut| cut.last_valid_seq).min()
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
    pub fn about(&self, user: &UserId) -> impl PartialEq {
        let devices = self.devices.iter().filter(|((owner, _), _)| owner == user);
        (self.of_person(user), devices.collect::<Vec<_>>())
    }
}
