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

use super::doors::{Closing, Entrance};
use super::standing::OwnWords;
use crate::body::{Seen, is_control_kind};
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
    /// Not behind the back of anyone.
    fn is_plain(&self) -> bool {
        self.0.len() == 1
    }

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
/// that is junior to them, or not an admin at all.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) enum Turn {
    Admin {
        since: Place,
        /// The person comes before their device: they may say it was stolen.
        by_device: bool,
    },
    /// Of someone who is not an admin. It concerns themselves and those who have
    /// come in with their invites, so whoever has come first speaks first.
    Member { since: Place },
}

#[derive(Clone, PartialEq, Debug)]
pub(super) enum Cut {
    Device(UserId, DeviceId, DeviceCut),
    Person(UserId, PersonCut),
    Invites(Vec<(EventId, Closing)>),
}

/// The device was revoked: its later events do not count.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct DeviceCut {
    pub start: Start,
    /// The same for what the device has changed in the group. Whoever was removed
    /// cannot take back their guests together with the messages of a thief.
    pub start_in_group: Start,
    pub last_valid_seq: u64,
}

/// Someone was removed, suspended, or stopped being an admin: everything that
/// is not in `seen` was written after that.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct PersonCut {
    pub at: Place,
    pub start: Start,
    pub devices: BTreeMap<DeviceId, u64>,
    /// What the person has said with their own key is another matter.
    pub own_words: OwnWords,
}

impl PersonCut {
    pub fn new(at: &Place, start: Start, seen: &Seen, own_words: OwnWords) -> PersonCut {
        PersonCut {
            at: at.clone(),
            start,
            devices: seen.devices.iter().copied().collect(),
            own_words,
        }
    }

    fn has_seen(&self, event: &EventContent) -> bool {
        let last = self.devices.get(&event.device);
        last.is_some_and(|last| event.seq <= *last)
    }

    /// Whether an event that stands here has to go after this decision.
    fn moves(&self, event: &EventContent, place: &Place, is_by_owner: bool) -> bool {
        let start = match (&self.own_words, is_by_owner) {
            (_, false) => &self.start,
            (OwnWords::Stand, true) => return false,
            (OwnWords::MovedSince(start), true) => start,
        };
        *place < self.at && is_after(place, start) && !self.has_seen(event)
    }
}

/// How far into the past a decision reaches. Until then the person was senior to
/// the author of the decision, or an admin whose word stands, if they decide
/// about themselves.
pub(super) type Start = Option<Place>;

/// Not the step with which the person has stopped being an admin: it is the last
/// one of that time.
fn is_after(place: &Place, start: &Start) -> bool {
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
    /// Only those words that count.
    invites: BTreeMap<EventId, Closing>,
}

impl Cuts {
    /// Returns whether it changes anything but the places of events.
    pub fn add(&mut self, decision: Decision) -> bool {
        self.decisions.insert(decision.id);
        match decision.cut {
            Cut::Device(user, device, cut) => {
                let cuts = self.devices.entry((user, device)).or_default();
                let is_new = !cuts.contains(&cut);
                if is_new {
                    cuts.push(cut);
                }
                is_new
            }
            Cut::Person(user, cut) => {
                let cuts = self.people.entry(user).or_default();
                let earlier = cuts.partition_point(|known| known.at < cut.at);
                cuts.insert(earlier, cut);
                false
            }
            Cut::Invites(closings) => {
                let mut has_changed = false;
                for (invite, closing) in closings {
                    let known = self.invites.get(&invite);
                    if known.is_none_or(|known| closing.overrules(known)) {
                        self.invites.insert(invite, closing);
                        has_changed = true;
                    }
                }
                has_changed
            }
        }
    }

    pub fn place(&self, event: &EventContent, time: OrderKey, is_by_owner: bool) -> Place {
        let mut place = Place::from(time);
        let cuts = self.of_person(&event.author);
        let cuts = &cuts[cuts.partition_point(|cut| cut.at <= place)..];
        // Every step only moves the event further. So if a decision moves it even
        // from its own time, nothing that comes before this decision matters. There
        // may be thousands of them, and this is asked again and again.
        let is_certain =
            |cut: &PersonCut| cut.at.is_plain() && cut.moves(event, &place, is_by_owner);
        let last_certain = cuts.iter().rposition(is_certain).unwrap_or(0);
        for cut in &cuts[last_certain..] {
            if cut.moves(event, &place, is_by_owner) {
                place = Place::right_after(&cut.at, time);
            }
        }
        place
    }

    pub fn is_cut_off(&self, event: &EventContent, place: &Place) -> bool {
        let is_about_group = is_control_kind(&event.kind);
        let cuts = self.of_device(&event.author, &event.device);
        cuts.iter().any(|cut| {
            let start = match is_about_group {
                true => &cut.start_in_group,
                false => &cut.start,
            };
            event.seq > cut.last_valid_seq && is_after(place, start)
        })
    }

    pub fn closing(&self, invite: &EventId) -> Option<&Closing> {
        self.invites.get(invite)
    }

    /// Whether an admin with this rank, or a senior one, says that a member has
    /// really come in this way. Then nobody who is junior to them can take it
    /// back.
    pub fn confirms(&self, way: &Entrance, rank: &Place) -> bool {
        match way {
            Entrance::ByAdmin => true,
            Entrance::Invite(invite) => {
                let closing = self.closing(invite);
                closing.is_some_and(|closing| closing.is_decided && &closing.rank <= rank)
            }
        }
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

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::hlc::Hlc;
    use crate::ids::{BodyHash, GroupId};

    fn time(ms: u64) -> OrderKey {
        (Hlc { ms, c: 0 }, EventId([0; 32]))
    }

    fn places() -> impl Strategy<Value = Place> {
        let times = prop::collection::vec(0u64..12, 1..4);
        times.prop_map(|times| Place(times.into_iter().map(time).collect()))
    }

    fn cuts() -> impl Strategy<Value = PersonCut> {
        let own_words = prop_oneof![
            Just(OwnWords::Stand),
            prop::option::of(places()).prop_map(OwnWords::MovedSince),
        ];
        let start = prop::option::weighted(0.4, places());
        let cut = (places(), start, prop::option::of(0u64..4), own_words);
        cut.prop_map(|(at, start, seen, own_words)| PersonCut {
            at,
            start,
            devices: seen
                .map(|seq| (DeviceId([2; 32]), seq))
                .into_iter()
                .collect(),
            own_words,
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig {
            failure_persistence: None,
            ..ProptestConfig::default()
        })]

        #[test]
        fn place_is_the_same_as_if_every_decision_was_tried(
            cuts in prop::collection::vec(cuts(), 0..8),
            (ms, seq, is_by_owner) in (0u64..12, 1u64..4, any::<bool>()),
        ) {
            let user = UserId([1; 32]);
            let mut all = Cuts::default();
            for cut in cuts {
                let since = Place::from(time(0));
                let turn = Turn::Member { since };
                let cut = Cut::Person(user, cut);
                all.add(Decision { id: EventId([3; 32]), turn, cut });
            }
            let event = EventContent {
                v: 1,
                group: GroupId([0; 32]),
                author: user,
                device: DeviceId([2; 32]),
                seq,
                prev: None,
                hlc: Hlc { ms, c: 0 },
                channel: None,
                target: None,
                kind: String::new(),
                body: BodyHash([0; 32]),
            };
            let mut place = Place::from(time(ms));
            for cut in all.of_person(&user) {
                if cut.moves(&event, &place, is_by_owner) {
                    place = Place::right_after(&cut.at, time(ms));
                }
            }
            prop_assert_eq!(all.place(&event, time(ms), is_by_owner), place);
        }
    }
}
