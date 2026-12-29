//! What the others have made of everyone, as if nobody had ever left or given up
//! the rights of an admin.
//!
//! Someone who was removed could still say with their own key that they had left
//! long before, and that would undo all they have decided since. So a decision
//! about a person puts such words after itself. But an admin may be able to
//! remove a person only because of those very words: a founder who has left is
//! nobody's senior. Then the words were first, and they stay where they are. To
//! tell one from the other, one has to know what the person would be without them.

use std::collections::{BTreeMap, BTreeSet};

use super::Place;
use super::doors::Entrance;
use crate::ids::UserId;

#[derive(Clone, Debug, Default)]
pub(super) struct Standings(BTreeMap<UserId, Standing>);

#[derive(Clone, Debug, Default)]
struct Standing {
    is_member: bool,
    /// Every way they have come in since they were removed the last time.
    entrances: BTreeSet<Entrance>,
    is_suspended: bool,
    admin_since: Option<Place>,
    /// From when to when they used to be an admin.
    past: Vec<(Place, Place)>,
}

/// Which of the words of a person a decision of an admin puts after itself.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum OwnWords {
    /// None: the person is senior to the admin, or has decided it themselves.
    Stand,
    /// Those said after the person was senior to the admin for the last time.
    MovedSince(Option<Place>),
}

impl Standings {
    pub fn add(&mut self, user: UserId, way: Entrance) {
        let standing = self.0.entry(user).or_default();
        standing.entrances.insert(way);
        if !standing.is_member {
            standing.is_member = true;
            standing.is_suspended = false;
        }
    }

    /// `is_confirmed` tells whether the promoter knows this way of coming in.
    pub fn promote(&mut self, user: &UserId, at: &Place, is_confirmed: impl Fn(&Entrance) -> bool) {
        let known = self.0.get_mut(user);
        if let Some(standing) = known.filter(|s| s.is_member && !s.is_suspended)
            && standing.entrances.iter().any(is_confirmed)
        {
            standing.admin_since.get_or_insert_with(|| at.clone());
        }
    }

    pub fn remove(&mut self, user: &UserId, at: &Place, by: &Place) {
        if let Some(standing) = self.junior(user, by) {
            standing.demote(at);
            standing.is_member = false;
            standing.entrances.clear();
        }
    }

    pub fn demote(&mut self, user: &UserId, at: &Place, by: &Place) {
        if let Some(standing) = self.junior(user, by) {
            standing.demote(at);
        }
    }

    pub fn suspend(&mut self, user: &UserId, at: &Place, by: &Place) {
        if let Some(standing) = self.junior(user, by) {
            standing.demote(at);
            standing.is_suspended = true;
        }
    }

    pub fn restore(&mut self, user: &UserId) {
        if let Some(standing) = self.0.get_mut(user) {
            standing.is_suspended = false;
        }
    }

    /// `by` is since when the author of the decision is an admin.
    pub fn own_words(&self, user: &UserId, by: &Place) -> OwnWords {
        let Some(standing) = self.0.get(user) else {
            return OwnWords::MovedSince(None);
        };
        if standing.is_senior(by) {
            return OwnWords::Stand;
        }
        OwnWords::MovedSince(last_before(&standing.past, by))
    }

    fn junior(&mut self, user: &UserId, by: &Place) -> Option<&mut Standing> {
        self.0.get_mut(user).filter(|s| !s.is_senior(by))
    }
}

impl Standing {
    fn is_senior(&self, by: &Place) -> bool {
        self.admin_since.as_ref().is_some_and(|since| since < by)
    }

    fn demote(&mut self, at: &Place) {
        if let Some(since) = self.admin_since.take() {
            self.past.push((since, at.clone()));
        }
    }
}

/// When the last of these times that began before `rank` was over. They go one
/// after another.
pub(super) fn last_before(past: &[(Place, Place)], rank: &Place) -> Option<Place> {
    let began = past.partition_point(|(since, _)| since < rank);
    past[..began].last().map(|(_, until)| until.clone())
}
