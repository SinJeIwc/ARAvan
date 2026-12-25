//! Hybrid logical clock: orders events by time without trusting anyone's clock.

use serde::{Deserialize, Serialize};

/// A remote timestamp further in the future than this does not move our clock.
pub const MAX_CLOCK_SKEW_MS: u64 = 60_000;

/// Compared by `ms` first, then by `c`.
#[derive(
    Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default, Serialize, Deserialize,
)]
pub struct Hlc {
    /// Milliseconds since the Unix epoch.
    pub ms: u64,
    /// Orders events within one millisecond.
    pub c: u32,
}

/// The clock of this device. The caller passes the wall time in.
#[derive(Clone, Debug, Default)]
pub struct HlcClock {
    last: Hlc,
}

impl HlcClock {
    pub fn new() -> HlcClock {
        HlcClock::default()
    }

    /// The clock after a restart. `last` is the time of our own last event: if
    /// the wall clock was corrected backwards, new events still come after it.
    pub fn resume(last: Hlc) -> HlcClock {
        HlcClock { last }
    }

    /// A timestamp for a new event, greater than those of all our events and of
    /// everything taken into account by [`observe`](HlcClock::observe).
    pub fn tick(&mut self, now_ms: u64) -> Hlc {
        self.last = if now_ms > self.last.ms {
            Hlc { ms: now_ms, c: 0 }
        } else {
            match self.last.c.checked_add(1) {
                Some(c) => Hlc {
                    ms: self.last.ms,
                    c,
                },
                None => match self.last.ms.checked_add(1) {
                    Some(ms) => Hlc { ms, c: 0 },
                    None => self.last,
                },
            }
        };
        self.last
    }

    /// Moves the clock past a timestamp, however far it is. Only for events
    /// that ours have to come after, such as our own admission.
    pub fn follow(&mut self, seen: Hlc) {
        self.last = self.last.max(seen);
    }

    /// Takes a received timestamp into account. The event itself is never
    /// rejected for its time: peers with different clocks would then disagree.
    pub fn observe(&mut self, remote: Hlc, now_ms: u64) {
        if remote.ms <= now_ms.saturating_add(MAX_CLOCK_SKEW_MS) {
            self.last = self.last.max(remote);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tick_is_strictly_increasing_even_if_wall_clock_goes_back() {
        let mut c = HlcClock::new();
        let a = c.tick(1_000);
        let b = c.tick(900);
        let d = c.tick(900);
        assert!(a < b && b < d);
        assert_eq!(b, Hlc { ms: 1_000, c: 1 });
    }

    #[test]
    fn observe_moves_clock_past_remote() {
        let mut c = HlcClock::new();
        c.observe(Hlc { ms: 5_000, c: 3 }, 1_000);
        assert!(c.tick(1_000) > Hlc { ms: 5_000, c: 3 });
    }

    #[test]
    fn observe_ignores_remote_far_in_future() {
        let mut c = HlcClock::new();
        c.observe(
            Hlc {
                ms: 1_000 + MAX_CLOCK_SKEW_MS + 1,
                c: 0,
            },
            1_000,
        );
        assert_eq!(c.tick(1_000), Hlc { ms: 1_000, c: 0 });
    }

    #[test]
    fn observe_never_moves_clock_back() {
        let mut c = HlcClock::new();
        let a = c.tick(5_000);
        c.observe(Hlc { ms: 1_000, c: 9 }, 5_000);
        assert!(c.tick(5_000) > a);
    }

    #[test]
    fn follow_has_no_limit_and_never_goes_back() {
        let mut c = HlcClock::new();
        let far = Hlc {
            ms: 1_000 + 10 * MAX_CLOCK_SKEW_MS,
            c: 4,
        };
        c.follow(far);
        assert!(c.tick(1_000) > far);
        let last = c.tick(1_000);
        c.follow(Hlc { ms: 5, c: 0 });
        assert!(c.tick(1_000) > last);
    }

    /// The clock was an hour fast, was corrected, and the app restarted.
    #[test]
    fn resumed_clock_stays_after_our_own_events() {
        let last = Hlc {
            ms: 1_000 + 3_600_000,
            c: 0,
        };
        assert!(HlcClock::resume(last).tick(1_000) > last);
    }

    #[test]
    fn tick_survives_a_remote_with_an_exhausted_counter() {
        let mut c = HlcClock::new();
        let remote = Hlc {
            ms: 1_000,
            c: u32::MAX,
        };
        c.observe(remote, 1_000);
        assert_eq!(c.tick(1_000), Hlc { ms: 1_001, c: 0 });
    }

    #[test]
    fn clock_stops_at_the_end_of_time() {
        let mut clock = HlcClock::new();
        let last = Hlc {
            ms: u64::MAX,
            c: u32::MAX,
        };
        clock.follow(last);
        assert_eq!(clock.tick(1_000), last);
    }
}
