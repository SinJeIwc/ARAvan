//! Who has just come, and who has only lost their line for a while.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use aravan_protocol::{ChannelId, UserId};

use crate::link::{Group, Seat};

/// Whoever is away for less has not left.
const AWAY: Duration = Duration::from_secs(60);
/// A friend whom we have only now found may have sat there for an hour.
const FOUND: Duration = Duration::from_secs(3);

#[derive(Default)]
pub struct Guests {
    /// When they were last seen in a room.
    seen: HashMap<(ChannelId, UserId), Instant>,
    /// Since when they are online.
    online: HashMap<UserId, Instant>,
}

impl Guests {
    pub fn meet(&mut self, group: &Group, now: Instant) {
        let people = group.people.iter().filter(|person| person.online);
        let online = people.map(|person| {
            let since = self.online.get(&person.id).copied();
            (person.id, since.unwrap_or(now))
        });
        self.online = online.collect();
    }

    /// They have sat there until now.
    pub fn remember(&mut self, seats: &[Seat], now: Instant) {
        self.seen.retain(|_, seen| now - *seen < AWAY);
        let seats = seats.iter();
        self.seen
            .extend(seats.map(|seat| ((seat.room, seat.user), now)));
    }

    pub fn is_new(&self, seat: &Seat, now: Instant) -> bool {
        let lately = |since: Option<&Instant>, most| since.is_some_and(|since| now - *since < most);
        !lately(self.seen.get(&(seat.room, seat.user)), AWAY)
            && !lately(self.online.get(&seat.user), FOUND)
    }
}
