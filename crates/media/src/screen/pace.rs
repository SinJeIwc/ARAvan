//! How much of a picture the way to one viewer can take.
//!
//! The viewer says which shots they have seen, so we know how long each was on
//! its way. When a queue grows somewhere in between, all of them begin to come
//! late, and we have to send less.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Bits in a second.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Rate(pub u32);

const LEAST: Rate = Rate(250_000);

/// Shots may be late by so much before we stop to send them.
const PATIENCE: Duration = Duration::from_millis(250);

/// The way changes, for example when the connection goes through a relay, so
/// the shortest time on it is forgotten after a while.
const MEMORY: Duration = Duration::from_secs(5);

/// Between two changes. Their effect has to be seen first.
const PAUSE: Duration = Duration::from_millis(500);

pub struct Pace {
    most: Rate,
    rate: Rate,
    on_the_way: VecDeque<Shot>,
    /// Since the beginning.
    seen: u32,
    /// Seen in the last second.
    lately: VecDeque<Seen>,
    shortest: Shortest,
    changed: Instant,
    /// Where it became too much the last time.
    ceiling: Option<Rate>,
}

struct Shot {
    sent: Instant,
    bytes: usize,
}

struct Seen {
    at: Instant,
    took: Duration,
    bytes: usize,
}

impl Pace {
    /// `most` is what the best picture needs.
    pub fn new(most: Rate, now: Instant) -> Pace {
        Pace {
            most,
            rate: most.times(0.5),
            on_the_way: VecDeque::new(),
            seen: 0,
            lately: VecDeque::new(),
            shortest: Shortest::new(now),
            changed: now,
            ceiling: None,
        }
    }

    pub fn rate(&self) -> Rate {
        self.rate
    }

    /// The picture has another size now.
    pub fn set_most(&mut self, most: Rate) {
        self.most = most;
        self.rate = self.rate.min(most);
    }

    /// Whether another shot may go. If not, the next pictures are skipped, so
    /// that the viewer does not fall behind.
    pub fn is_open(&self, now: Instant) -> bool {
        // A decoder may show a shot only when the next one comes.
        const ALWAYS: usize = 2;
        if self.on_the_way.len() <= ALWAYS {
            return true;
        }
        let limit = match self.shortest.get() {
            Some(shortest) => shortest + PATIENCE,
            None => PATIENCE * 4,
        };
        now.duration_since(self.on_the_way[0].sent) < limit
    }

    pub fn sent(&mut self, bytes: usize, now: Instant) {
        self.on_the_way.push_back(Shot { sent: now, bytes });
    }

    /// So many shots have been seen since the beginning. The viewer may say
    /// anything, also what cannot be true.
    pub fn seen(&mut self, count: u32, now: Instant) {
        let new = count.saturating_sub(self.seen) as usize;
        if new == 0 || new > self.on_the_way.len() {
            return;
        }
        self.seen = count;
        for Shot { sent, bytes } in self.on_the_way.drain(..new) {
            let took = now.duration_since(sent);
            self.shortest.note(took, now);
            self.lately.push_back(Seen {
                at: now,
                took,
                bytes,
            });
        }
        let is_old = |seen: &Seen| now.duration_since(seen.at) > Duration::from_secs(1);
        while self.lately.front().is_some_and(is_old) {
            self.lately.pop_front();
        }
        self.judge(now);
    }

    fn judge(&mut self, now: Instant) {
        let shortest = self.shortest.get().unwrap_or_default();
        // One large shot takes longer than the others and means nothing. In a
        // queue every one of them does.
        let recent = self.lately.iter().rev();
        let recent = recent.take_while(|seen| now.duration_since(seen.at) <= PAUSE * 3 / 5);
        let queue = recent.map(|seen| seen.took).min().unwrap_or_default();
        let queue = queue.saturating_sub(shortest);
        if now.duration_since(self.changed) < PAUSE + shortest + queue {
            return;
        }
        let came = self.came(now);
        if queue > PATIENCE * 2 / 5 {
            self.ceiling = Some(self.rate.min(came));
            self.rate = self.rate.times(0.85).min(came.times(0.9)).max(LEAST);
            self.changed = now;
        } else if queue < PATIENCE / 8 && came >= self.rate.times(0.5) {
            let is_near = self
                .ceiling
                .is_some_and(|ceiling| self.rate >= ceiling.times(0.85));
            let more = if is_near { 1.03 } else { 1.15 };
            self.rate = self.rate.times(more).min(self.most);
            self.changed = now;
            // The network has become better.
            self.ceiling
                .take_if(|ceiling| self.rate > ceiling.times(1.1));
        }
    }

    /// What has come through in the last second.
    fn came(&self, now: Instant) -> Rate {
        let Some(first) = self.lately.front() else {
            return Rate(0);
        };
        let bytes = self.lately.iter().map(|seen| seen.bytes as f64);
        let time = now.duration_since(first.at).max(PAUSE);
        Rate((bytes.sum::<f64>() * 8.0 / time.as_secs_f64()) as u32)
    }
}

impl Rate {
    pub(super) fn times(self, share: f64) -> Rate {
        Rate((f64::from(self.0) * share) as u32)
    }
}

/// The shortest time on the way, not longer ago than twice [`MEMORY`].
struct Shortest {
    now: Option<Duration>,
    before: Option<Duration>,
    since: Instant,
}

impl Shortest {
    fn new(now: Instant) -> Shortest {
        Shortest {
            now: None,
            before: None,
            since: now,
        }
    }

    fn note(&mut self, took: Duration, now: Instant) {
        if now.duration_since(self.since) > MEMORY {
            self.before = self.now.take();
            self.since = now;
        }
        self.now = Some(self.now.map_or(took, |shortest| shortest.min(took)));
    }

    fn get(&self) -> Option<Duration> {
        self.now.into_iter().chain(self.before).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Duration = Duration::from_micros(16_667);

    /// A network that lets through so many bits in a second. The rest waits.
    struct Way {
        pace: Pace,
        capacity: u32,
        round_trip: Duration,
        /// Up to so much on top of it, each time another.
        jitter: Duration,
        now: Instant,
        free_at: Instant,
        /// When we will hear that they were seen.
        coming: VecDeque<Instant>,
        seen: u32,
        dice: u32,
        /// Of the last run.
        skipped: u32,
        longest: Duration,
    }

    impl Way {
        fn new(most: u32, capacity: u32) -> Way {
            let now = Instant::now();
            Way {
                pace: Pace::new(Rate(most), now),
                capacity,
                round_trip: Duration::from_millis(40),
                jitter: Duration::ZERO,
                now,
                free_at: now,
                coming: VecDeque::new(),
                seen: 0,
                dice: 7,
                skipped: 0,
                longest: Duration::ZERO,
            }
        }

        /// The picture moves all the time, so the encoder uses all it has.
        fn run(&mut self, seconds: u32) -> &Way {
            (self.skipped, self.longest) = (0, Duration::ZERO);
            for _ in 0..seconds * 60 {
                self.now += FRAME;
                while self.coming.front().is_some_and(|at| *at <= self.now) {
                    self.coming.pop_front();
                    self.seen += 1;
                    self.pace.seen(self.seen, self.now);
                }
                if !self.pace.is_open(self.now) {
                    self.skipped += 1;
                    continue;
                }
                let bytes = self.pace.rate().0 / 8 / 60;
                self.pace.sent(bytes as usize, self.now);
                let takes = f64::from(bytes) * 8.0 / f64::from(self.capacity);
                self.free_at = self.free_at.max(self.now) + Duration::from_secs_f64(takes);
                self.dice = self.dice.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                let late = self.jitter * (self.dice >> 16 & 0xFF) / 255;
                let seen_at = self.free_at + self.round_trip + late;
                let seen_at = seen_at.max(self.coming.back().copied().unwrap_or(seen_at));
                self.coming.push_back(seen_at);
                self.longest = self.longest.max(seen_at - self.now);
            }
            self
        }

        fn megabits(&self) -> f64 {
            f64::from(self.pace.rate().0) / 1e6
        }
    }

    #[test]
    fn good_network_gets_the_best_picture() {
        let mut way = Way::new(15_000_000, 100_000_000);
        assert!(way.megabits() >= 5.0, "begins with {}", way.megabits());
        assert_eq!(way.run(5).skipped, 0);
        assert_eq!(way.pace.rate(), Rate(15_000_000));
        assert_eq!(way.run(60).skipped, 0);
        assert_eq!(way.pace.rate(), Rate(15_000_000));
    }

    #[test]
    fn slow_network_gets_as_much_as_it_can_take() {
        let mut way = Way::new(15_000_000, 4_000_000);
        way.run(10);
        way.run(60);
        assert!((2.4..4.6).contains(&way.megabits()), "{}", way.megabits());
        assert!(
            way.longest < Duration::from_millis(400),
            "{:?}",
            way.longest
        );
        assert!(way.skipped < 60 * 3, "{} skipped", way.skipped);
    }

    #[test]
    fn network_becomes_slow_and_fast_again() {
        let mut way = Way::new(15_000_000, 50_000_000);
        way.run(10);
        way.capacity = 2_000_000;
        way.run(6);
        way.run(10);
        assert!((1.0..2.6).contains(&way.megabits()), "{}", way.megabits());
        assert!(
            way.longest < Duration::from_millis(500),
            "{:?}",
            way.longest
        );
        way.capacity = 50_000_000;
        way.run(12);
        assert!(way.megabits() > 10.0, "{}", way.megabits());
    }

    /// Wireless networks are like that all the time.
    #[test]
    fn uneven_network_is_not_a_slow_one() {
        let mut way = Way::new(15_000_000, 60_000_000);
        way.jitter = Duration::from_millis(60);
        way.run(60);
        assert!(way.megabits() > 12.0, "{}", way.megabits());
    }

    #[test]
    fn far_friend_is_not_a_slow_one() {
        let mut way = Way::new(15_000_000, 60_000_000);
        way.round_trip = Duration::from_millis(350);
        way.run(60);
        assert_eq!(way.run(10).skipped, 0);
        assert!(way.megabits() > 12.0, "{}", way.megabits());
    }

    /// There is nothing to learn from a picture that does not move.
    #[test]
    fn still_picture_changes_nothing() {
        let mut now = Instant::now();
        let mut pace = Pace::new(Rate(10_000_000), now);
        let rate = pace.rate();
        for n in 1..100 {
            pace.sent(200, now);
            now += Duration::from_millis(100);
            pace.seen(n, now);
        }
        assert_eq!(pace.rate(), rate);
        assert!(pace.is_open(now));
    }

    #[test]
    fn silent_viewer_gets_no_more() {
        let mut now = Instant::now();
        let mut pace = Pace::new(Rate(10_000_000), now);
        let mut sent = 0;
        for _ in 0..600 {
            now += FRAME;
            if pace.is_open(now) {
                pace.sent(20_000, now);
                sent += 1;
            }
        }
        assert!((3..=120).contains(&sent), "{sent}");
        // One word is enough to go on.
        pace.seen(sent, now);
        assert!(pace.is_open(now + FRAME));
    }

    #[test]
    fn lies_do_no_harm() {
        let now = Instant::now();
        let mut pace = Pace::new(Rate(10_000_000), now);
        pace.seen(5, now);
        pace.seen(u32::MAX, now);
        pace.seen(0, now);
        for n in 0..50 {
            pace.sent(usize::MAX, now);
            pace.seen(u32::MAX - n, now);
            pace.seen(0, now);
        }
        assert!(pace.rate() <= Rate(10_000_000));
        assert!(pace.rate() >= Rate(100_000));
    }
}
