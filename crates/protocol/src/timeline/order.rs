//! In what order the events are looked at.

use std::collections::{BTreeMap, BTreeSet};

use super::MAX_DEVICES;
use super::claim::Claim;
use super::cuts::{Cuts, Place};
use crate::ids::{DeviceId, EventId, UserId};

/// All claims from the first to the last.
pub(super) struct Order<'a>(pub Vec<(Place, &'a Claim<'a>)>);

impl<'a> Order<'a> {
    pub fn new(claims: &'a [Claim<'a>]) -> Order<'a> {
        let place = |claim: &Claim| Place::from(claim.event.order_key());
        let mut order: Vec<_> = claims.iter().map(|claim| (place(claim), claim)).collect();
        order.sort_by(|(a, _), (b, _)| a.cmp(b));
        Order(order)
    }

    /// Takes into account what was decided about these people. Returns whether
    /// anything stands elsewhere now.
    pub fn update(&mut self, cuts: &Cuts, people: &BTreeSet<UserId>) -> bool {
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

    pub fn claims(&self) -> impl Iterator<Item = &'a Claim<'a>> {
        self.0.iter().map(|(_, claim)| *claim)
    }

    pub fn registered(&self) -> BTreeMap<UserId, BTreeMap<DeviceId, EventId>> {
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
