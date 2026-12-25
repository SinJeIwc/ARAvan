//! How much of a picture the way to one viewer can take.
//!
//! The viewer says which shots they have seen, so we know how long each was on
//! its way. When a queue grows somewhere in between, all of them begin to come
//! late, and we have to send less. The voices wait in the same queue, so it
//! has to stay short.

use std::collections::VecDeque;
use std::ops::Range;
use std::time::{Duration, Instant};

/// Bits in a second.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Rate(pub u32);

const LEAST: Rate = Rate(250_000);

/// Shots may be late by so much before we stop to send them.
const PATIENCE: Duration = Duration::from_millis(250);

/// A longer queue means that we send too much, a shorter one that we could
/// try to send more.
const LONG: Duration = Duration::from_millis(50);
const SHORT: Duration = Duration::from_millis(10);

/// In a queue every shot comes late, not only one. So many tell for sure, or
/// a few if they are large.
const MANY: usize = 8;
const FEW: usize = 3;
const LARGE: Duration = Duration::from_millis(50);

/// Some networks are uneven all the time. If it does not help to send less
/// again and again, we get used to that, but not to more than this.
const IN_VAIN: u32 = 3;
const LONGEST_USUAL: Duration = Duration::from_millis(150);

/// So much may wait here, where the voices can overtake it. With less, we
/// would skip pictures whenever one of them is quite another one.
const AHEAD: Duration = Duration::from_millis(100);

/// Even the largest shot has to go at some time.
const LONGEST: Duration = Duration::from_secs(1);

/// The way changes, for example when the connection goes through a relay, so
/// the shortest time on it is forgotten after a while.
const MEMORY: Duration = Duration::from_secs(5);

/// Between two changes.
const PAUSE: Duration = Duration::from_millis(500);

/// When we send almost as much as there is room for, we try to send a little
/// more, and if that goes well, a little more than that.
const LONG_PAUSE: Duration = Duration::from_secs(2);
const FIRST_STEP: f64 = 0.03;
const LAST_STEP: f64 = 0.15;

/// Of the best rate, as long as we know nothing about the network.
const FIRST: f64 = 0.25;

/// The network may have become better after so long, and we begin anew.
const FORGET: Duration = Duration::from_secs(30);

pub struct Pace {
    most: Rate,
    rate: Rate,
    on_the_way: VecDeque<Shot>,
    /// Everything has been handed over to the network then.
    free_at: Instant,
    /// Since the beginning.
    seen: u32,
    /// Seen in the last seconds.
    lately: VecDeque<Seen>,
    /// On the way without a queue.
    shortest: Shortest,
    /// How long everything waits somewhere on the way now.
    queue: Duration,
    /// It looks like a queue, but it is always there. Until when we believe
    /// that.
    usual: (Duration, Instant),
    /// How often we have sent less, one time soon after the other.
    in_vain: u32,
    changed: Instant,
    /// The last change was for more.
    has_grown: bool,
    step: f64,
    /// What the network has room for, and when there was a queue the last time.
    room: Option<(Rate, Instant)>,
    obedience: Obedience,
}

struct Shot {
    made: Instant,
    /// When the network should get it.
    sent: Range<Instant>,
    bytes: usize,
}

struct Seen {
    at: Instant,
    took: Duration,
    shot: Shot,
}

impl Pace {
    /// `most` is what the best picture needs.
    pub fn new(most: Rate, now: Instant) -> Pace {
        Pace {
            most,
            rate: most.times(FIRST),
            on_the_way: VecDeque::new(),
            free_at: now,
            seen: 0,
            lately: VecDeque::new(),
            shortest: Shortest::new(now),
            queue: Duration::ZERO,
            usual: (Duration::ZERO, now),
            in_vain: 0,
            changed: now,
            has_grown: true,
            step: FIRST_STEP,
            room: None,
            obedience: Obedience::new(now),
        }
    }

    pub fn rate(&self) -> Rate {
        self.rate
    }

    /// What to tell the encoder so that it keeps to [`Pace::rate`].
    pub fn told(&self) -> Rate {
        self.rate.times(self.obedience.share).max(LEAST)
    }

    /// The picture has another size now.
    pub fn set_most(&mut self, most: Rate) {
        self.most = most;
        self.rate = self.rate.min(most);
    }

    /// When another shot may go. Pictures that come before are skipped, so
    /// that the viewer does not fall behind. `None` if the viewer has to
    /// answer first.
    pub fn opens(&self, now: Instant) -> Option<Instant> {
        // A decoder may show a shot only when the next one comes.
        const ALWAYS: usize = 2;
        let limit = match self.shortest.get() {
            Some(shortest) => shortest + PATIENCE,
            None => PATIENCE * 4,
        };
        let is_late = |shot: &Shot| now.duration_since(shot.made) >= limit;
        if self.on_the_way.len() > ALWAYS && self.on_the_way.front().is_some_and(is_late) {
            return None;
        }
        let ahead = self.free_at.saturating_duration_since(now);
        Some(now + ahead.saturating_sub(AHEAD))
    }

    /// Returns when to hand it over to the network, little by little, so that
    /// a large one does not stand in the way of everything else.
    pub fn sent(&mut self, bytes: usize, now: Instant) -> Range<Instant> {
        let speed = match self.room {
            Some((room, _)) if self.queue > SHORT => room.times(0.7),
            Some((room, _)) => room.max(self.rate),
            None => self.rate.times(3.0),
        };
        let start = self.free_at.max(now);
        self.free_at = start + speed.time_for(bytes as f64).min(LONGEST);
        self.obedience.made(self.free_at - now > AHEAD, now);
        let sent = start..self.free_at;
        self.on_the_way.push_back(Shot {
            made: now,
            sent: sent.clone(),
            bytes,
        });
        sent
    }

    /// So many shots have been seen since the beginning. The viewer may say
    /// anything, also what cannot be true.
    pub fn seen(&mut self, count: u32, now: Instant) {
        let new = count.saturating_sub(self.seen) as usize;
        if new == 0 || new > self.on_the_way.len() {
            return;
        }
        self.seen = count;
        for shot in self.on_the_way.drain(..new) {
            let took = now.saturating_duration_since(shot.sent.end);
            self.shortest.note(took, now);
            self.lately.push_back(Seen {
                at: now,
                took,
                shot,
            });
        }
        let is_old = |seen: &Seen| now.duration_since(seen.at) > MEMORY / 2;
        while self.lately.front().is_some_and(is_old) {
            self.lately.pop_front();
        }
        self.judge(now);
    }

    /// What the viewer has not seen yet, they never will.
    pub fn begin_anew(&mut self) {
        self.seen += self.on_the_way.len() as u32;
        self.on_the_way.clear();
    }

    fn judge(&mut self, now: Instant) {
        let shortest = self.shortest.get().unwrap_or_default();
        if now > self.usual.1 {
            self.usual.0 = Duration::ZERO;
        }
        let took = self.took(now);
        let queue = took.unwrap_or_default().saturating_sub(shortest);
        let queue = queue.saturating_sub(self.usual.0);
        self.queue = queue;
        // Their effect has to be seen before the next change.
        let since = now.duration_since(self.changed);
        let has_paused = |pause: Duration| since >= pause + shortest + queue;
        if queue > LONG {
            if self.made(now) <= LEAST {
                // The queue is not because of us, and we cannot send less.
                if let Some((_, at)) = &mut self.room {
                    *at = now;
                }
            } else if self.in_vain >= IN_VAIN && has_paused(PAUSE) {
                let usual = (self.usual.0 + queue).min(LONGEST_USUAL);
                (self.usual, self.in_vain) = ((usual, now + FORGET), 0);
            } else if has_paused(PAUSE) || self.has_grown {
                let is_again = |(_, at): (Rate, Instant)| now.duration_since(at) < MEMORY;
                self.in_vain = match self.room.is_some_and(is_again) {
                    true => self.in_vain + 1,
                    false => 1,
                };
                let came = self.came(PAUSE, now);
                self.room = Some((came, now));
                // The queue has to become shorter too.
                let share = 0.9 - queue.as_secs_f64().min(0.3);
                let rate = self.rate.times(0.85).min(came.times(share));
                self.set(rate.max(LEAST), now);
                self.step = FIRST_STEP;
            }
            return;
        }
        if self
            .room
            .is_some_and(|(_, at)| now.duration_since(at) > FORGET)
        {
            self.room = None;
            self.set(self.rate.max(self.most.times(FIRST)), now);
        }
        let came = self.came(PAUSE, now).min(self.rate);
        let (more, pause) = match self.room {
            None if came >= self.rate.times(0.87) => (0.3, PAUSE / 2),
            // Perhaps this is all the network can take.
            None => (0.1, PAUSE / 2),
            Some((room, _)) if self.rate < room.times(0.92) => (0.15, PAUSE),
            Some(_) if self.step < LAST_STEP => (self.step, LONG_PAUSE),
            // It has become better.
            Some(_) => (LAST_STEP, PAUSE),
        };
        // If the picture does not need that much, we learn nothing.
        let is_used = came >= self.rate.times(0.8);
        if took.is_some() && queue < SHORT && is_used && has_paused(pause) {
            if let Some((room, _)) = &mut self.room {
                *room = came.max(*room);
                self.step = (self.step * 1.5).min(LAST_STEP);
            }
            self.set(self.rate.times(1.0 + more).min(self.most), now);
        }
    }

    fn set(&mut self, rate: Rate, now: Instant) {
        self.has_grown = rate >= self.rate;
        (self.rate, self.changed) = (rate, now);
    }

    /// How long even the fastest of the last shots was on its way. `None` if
    /// there were too few to say.
    fn took(&self, now: Instant) -> Option<Duration> {
        let large = f64::from(self.rate.0) / 8.0 * LARGE.as_secs_f64();
        let (mut least, mut count, mut bytes) = (Duration::MAX, 0, 0.0);
        let mut is_enough = false;
        for seen in self.lately.iter().rev() {
            if is_enough && now.duration_since(seen.at) > PAUSE * 2 / 5 {
                break;
            }
            least = least.min(seen.took);
            count += 1;
            bytes += seen.shot.bytes as f64;
            is_enough = count >= MANY || count >= FEW && bytes >= large;
        }
        is_enough.then_some(least)
    }

    /// What the encoder has really made in the last second.
    fn made(&self, now: Instant) -> Rate {
        let seen = self.lately.iter().map(|seen| &seen.shot);
        let shots = seen.chain(&self.on_the_way);
        let lately = shots.filter(|shot| now.duration_since(shot.made) <= Duration::from_secs(1));
        let bytes: f64 = lately.map(|shot| shot.bytes as f64).sum();
        Rate((bytes * 8.0) as u32)
    }

    /// What has come through lately.
    fn came(&self, lately: Duration, now: Instant) -> Rate {
        let shortest = self.shortest.get().unwrap_or_default();
        let mut seen = self.lately.iter().rev().peekable();
        let (mut bytes, mut since) = (0.0, now);
        while let Some(Seen { at, shot, .. }) =
            seen.next_if(|seen| now.duration_since(seen.at) <= lately)
        {
            bytes += shot.bytes as f64;
            since = (shot.sent.start + shortest).min(*at);
        }
        // The first one had to wait for the one before.
        if let Some(before) = seen.peek() {
            since = since.max(before.at);
        }
        let time = now.duration_since(since).max(lately / 2);
        Rate((bytes * 8.0 / time.as_secs_f64()) as u32)
    }
}

/// Those of graphics cards need seconds to come to the rate that they are
/// told, and make twice as much in the meantime.
struct Obedience {
    /// Tell it to make only so much of what we want.
    share: f64,
    judged: Instant,
    /// So many shots since then had to wait for the ones before.
    excessive: u32,
}

impl Obedience {
    fn new(now: Instant) -> Obedience {
        Obedience {
            share: 1.0,
            judged: now,
            excessive: 0,
        }
    }

    fn made(&mut self, is_excessive: bool, now: Instant) {
        self.excessive += u32::from(is_excessive);
        if now.duration_since(self.judged) >= Duration::from_secs(1) {
            // A few may have been quite another picture.
            let share = match self.excessive {
                0..8 => self.share + 0.03,
                8.. => self.share * 0.85,
            };
            self.share = share.clamp(0.4, 1.0);
            (self.judged, self.excessive) = (now, 0);
        }
    }
}

impl Rate {
    pub(super) fn times(self, share: f64) -> Rate {
        Rate((f64::from(self.0) * share) as u32)
    }

    fn time_for(self, bytes: f64) -> Duration {
        let seconds = bytes * 8.0 / f64::from(self.0.max(1));
        Duration::try_from_secs_f64(seconds).unwrap_or(Duration::MAX)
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
    const PACKET: usize = 1_200;

    /// A network that lets through so many bits in a second. The rest waits,
    /// and so do the voices behind it.
    struct Way {
        pace: Pace,
        capacity: u32,
        round_trip: Duration,
        /// Up to so much on top of it, each time another.
        jitter: Duration,
        /// How much more the encoder makes than it is told, until it listens.
        excess: f64,
        /// The encoder does what it was told so long ago.
        slowness: Duration,
        /// The picture can be so simple that it does not need more.
        needs: f64,
        told: VecDeque<(Instant, Rate)>,
        now: Instant,
        free_at: Instant,
        /// When we will hear that they were seen.
        coming: VecDeque<Instant>,
        seen: u32,
        dice: u32,
        /// Of the last run.
        skipped: u32,
        longest: Duration,
        bytes: usize,
        waits: Vec<Duration>,
    }

    impl Way {
        fn new(most: u32, capacity: u32) -> Way {
            let now = Instant::now();
            Way {
                pace: Pace::new(Rate(most), now),
                capacity,
                round_trip: Duration::from_millis(40),
                jitter: Duration::ZERO,
                excess: 1.0,
                slowness: Duration::ZERO,
                needs: f64::INFINITY,
                told: VecDeque::new(),
                now,
                free_at: now,
                coming: VecDeque::new(),
                seen: 0,
                dice: 7,
                skipped: 0,
                longest: Duration::ZERO,
                bytes: 0,
                waits: vec![],
            }
        }

        /// The picture moves all the time, so the encoder uses all it has.
        fn run(&mut self, seconds: u32) -> &Way {
            (self.skipped, self.longest, self.bytes) = (0, Duration::ZERO, 0);
            self.waits.clear();
            for n in 0..seconds * 60 {
                self.run_one(n);
            }
            self.waits.sort();
            self
        }

        fn run_one(&mut self, n: u32) {
            self.now += FRAME;
            while self.coming.front().is_some_and(|at| *at <= self.now) {
                self.coming.pop_front();
                self.seen += 1;
                self.pace.seen(self.seen, self.now);
            }
            self.told.push_back((self.now, self.pace.told()));
            if self.pace.opens(self.now).is_none_or(|at| at > self.now) {
                self.skipped += 1;
                return;
            }
            while self.told.len() > 1 && self.told[1].0 + self.slowness <= self.now {
                self.told.pop_front();
            }
            // Now and then a picture is quite another one.
            let size = if n % 300 == 150 { 5.0 } else { 1.0 };
            let bits = (f64::from(self.told[0].1.0) * self.excess).min(self.needs);
            let bytes = bits / 480.0 * size;
            self.send(bytes as usize);
        }

        fn send(&mut self, bytes: usize) {
            self.bytes += bytes;
            let Range { start, end } = self.pace.sent(bytes, self.now);
            for n in 0..bytes.div_ceil(PACKET) {
                let at = start + (end - start).mul_f64((n * PACKET) as f64 / bytes as f64);
                let takes = (bytes - n * PACKET).min(PACKET) as f64 * 8.0;
                let takes = Duration::from_secs_f64(takes / f64::from(self.capacity));
                self.waits.push(self.free_at.saturating_duration_since(at));
                self.free_at = self.free_at.max(at) + takes;
            }
            self.dice = self.dice.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let late = self.jitter * (self.dice >> 16 & 0xFF) / 255;
            let seen_at = self.free_at + self.round_trip + late;
            let seen_at = seen_at.max(self.coming.back().copied().unwrap_or(seen_at));
            self.coming.push_back(seen_at);
            self.longest = self.longest.max(seen_at - self.now);
        }

        fn megabits(&self) -> f64 {
            f64::from(self.pace.rate().0) / 1e6
        }

        /// So long a voice waits behind the picture, but for a few in a
        /// hundred.
        fn wait(&self) -> Duration {
            self.waits[self.waits.len() * 95 / 100]
        }
    }

    #[test]
    fn good_network_gets_the_best_picture() {
        let mut way = Way::new(15_000_000, 100_000_000);
        assert_eq!(way.run(4).skipped, 0);
        assert_eq!(way.pace.rate(), Rate(15_000_000));
        assert_eq!(way.run(60).skipped, 0);
        assert_eq!(way.pace.rate(), Rate(15_000_000));
    }

    /// There, nobody else has to be careful.
    #[test]
    fn good_network_gets_it_at_once() {
        let mut way = Way::new(15_000_000, 100_000_000);
        way.run(5);
        let end = way.pace.sent(30_000, way.now).end;
        assert!(end - way.now < Duration::from_millis(12));
    }

    #[test]
    fn slow_network_gets_as_much_as_it_can_take() {
        for capacity in [2, 4, 8, 12] {
            let mut way = Way::new(15_000_000, capacity * 1_000_000);
            way.run(10);
            way.run(60);
            let share = way.bytes as f64 * 8.0 / 60e6 / f64::from(capacity);
            assert!((0.75..1.0).contains(&share), "{share} of {capacity}");
            assert!(way.skipped < 60 * 5, "{} skipped", way.skipped);
            let longest = way.longest;
            assert!(longest < Duration::from_millis(400), "{longest:?}");
        }
    }

    #[test]
    fn voices_do_not_wait_long_behind_the_picture() {
        for capacity in [2, 4, 8, 12, 30] {
            let mut way = Way::new(15_000_000, capacity * 1_000_000);
            way.run(5);
            way.run(60);
            let (wait, longest) = (way.wait(), way.waits[way.waits.len() - 1]);
            // A queue is one only when it is longer than LONG.
            assert!(wait < LONG + FRAME, "{capacity}: {wait:?}");
            let usual = way.waits[way.waits.len() / 2];
            assert!(usual < Duration::from_millis(5), "{capacity}: {usual:?}");
            assert!(longest < LONG * 4, "{capacity}: {longest:?}");
        }
    }

    #[test]
    fn beginning_is_careful() {
        for capacity in [3, 4, 8, 12] {
            let mut way = Way::new(15_000_000, capacity * 1_000_000);
            way.run(5);
            let longest = way.waits[way.waits.len() - 1];
            assert!(
                longest < Duration::from_millis(130),
                "{capacity}: {longest:?}"
            );
        }
    }

    /// Then nobody knows whether the network could take more.
    #[test]
    fn simple_picture_proves_nothing() {
        for needs in (3_000_000..7_500_000).step_by(100_000) {
            let mut way = Way::new(15_000_000, 8_000_000);
            way.run(10);
            way.needs = f64::from(needs);
            way.run(60);
            // It was allowed before, or the picture has come close to it.
            let most = Rate(needs).times(1.7).max(Rate(9_000_000));
            assert!(way.pace.rate() < most, "{needs}: {:?}", way.pace.rate());
            way.needs = f64::INFINITY;
            way.run(5);
            let longest = way.waits[way.waits.len() - 1];
            assert!(longest < Duration::from_millis(180), "{needs}: {longest:?}");
        }
    }

    /// Either the network cannot take more, and we shall see a queue soon, or
    /// this encoder is always a little behind.
    #[test]
    fn rate_that_is_not_quite_used_grows_carefully() {
        let mut way = Way::new(15_000_000, 100_000_000);
        way.excess = 0.83;
        let begin = way.now;
        while way.pace.rate() == Rate(3_750_000) && way.now - begin < PAUSE * 4 {
            way.run_one(0);
        }
        assert!(way.pace.rate() < Rate(4_200_000), "{:?}", way.pace.rate());
        way.run(10);
        assert_eq!(way.pace.rate(), Rate(15_000_000));
    }

    /// Otherwise a text would stay small for ever.
    #[test]
    fn simple_picture_gets_better_again() {
        let mut way = Way::new(15_000_000, 1_000_000);
        way.run(20);
        assert!(way.megabits() < 1.5, "{}", way.megabits());
        (way.capacity, way.needs) = (50_000_000, 200_000.0);
        way.run(40);
        assert!(way.megabits() > 3.0, "{}", way.megabits());
    }

    /// Those of graphics cards are like that.
    #[test]
    fn encoder_that_does_not_listen_is_kept_short() {
        for capacity in [3, 8, 100] {
            let mut way = Way::new(15_000_000, capacity * 1_000_000);
            way.excess = 1.6;
            way.slowness = Duration::from_millis(1_500);
            way.run(20);
            way.run(60);
            let wait = way.wait();
            assert!(wait < LONG + FRAME, "{capacity}: {wait:?}");
            assert!(
                way.skipped < 60 * 60 / 8,
                "{capacity}: {} skipped",
                way.skipped
            );
            let share = way.megabits() / f64::from(capacity.min(15));
            assert!(share > 0.5, "{share} of {capacity}");
            let has_learned = way.pace.told() < way.pace.rate();
            assert_eq!(has_learned, capacity < 100);
        }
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
        way.run(20);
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

    /// Less from us does not make it any better.
    #[test]
    fn very_uneven_network_is_not_given_up() {
        for jitter in [80, 100, 150] {
            let mut way = Way::new(15_000_000, 60_000_000);
            way.jitter = Duration::from_millis(jitter);
            way.run(60);
            way.run(60);
            let megabits = way.bytes as f64 * 8.0 / 60e6;
            assert!(megabits > 3.0, "{jitter}: {megabits}");
        }
    }

    #[test]
    fn far_friend_is_not_a_slow_one() {
        let mut way = Way::new(15_000_000, 60_000_000);
        way.round_trip = Duration::from_millis(350);
        way.run(60);
        assert_eq!(way.run(10).skipped, 0);
        assert!(way.megabits() > 12.0, "{}", way.megabits());
    }

    #[test]
    fn only_what_came_in_that_time_counts() {
        let begin = Instant::now();
        let mut pace = Pace::new(Rate(10_000_000), begin);
        let at = |n: u32| begin + Duration::from_millis(10) * n;
        for n in 1..=100 {
            pace.sent(5_000, at(n));
            if n > 10 {
                pace.seen(n - 10, at(n));
            }
            if n > 60 {
                let came = pace.came(PAUSE, at(n));
                assert!((3_900_000..4_100_000).contains(&came.0), "{n}: {came:?}");
            }
        }
    }

    /// Someone types a text: a small shot now and then.
    struct Text {
        pace: Pace,
        now: Instant,
        count: u32,
    }

    impl Text {
        /// The network is good, and it has been found out already.
        fn new() -> Text {
            let mut now = Instant::now();
            let mut pace = Pace::new(Rate(11_000_000), now);
            let mut count = 0;
            while pace.rate() < Rate(11_000_000) {
                pace.sent(pace.rate().0 as usize / 480, now);
                count += 1;
                now += FRAME;
                pace.seen(count, now + Duration::from_millis(20));
            }
            now += Duration::from_millis(30);
            Text { pace, now, count }
        }

        fn send(&mut self, bytes: usize, late: u64) {
            let end = self.pace.sent(bytes, self.now).end;
            self.count += 1;
            let seen_at = end + Duration::from_millis(20 + late);
            self.pace.seen(self.count, seen_at);
            self.now += Duration::from_millis(250);
        }
    }

    #[test]
    fn one_late_letter_is_no_queue() {
        for bytes in [2_000, 20_000] {
            let mut text = Text::new();
            for n in 0..40 {
                text.send(bytes, if n == 20 { 80 } else { 0 });
                assert_eq!(text.pace.rate(), Rate(11_000_000), "{bytes}, {n}");
            }
        }
    }

    /// It is small already, so the others in the queue would not notice.
    #[test]
    fn text_is_not_made_ugly_in_vain() {
        let mut text = Text::new();
        for n in 0..240 {
            text.send(2_000, if n < 10 { 0 } else { 80 });
        }
        assert_eq!(text.pace.rate(), Rate(11_000_000));
    }

    /// It took as long as it had to on a line of 15 megabits, and that is
    /// more than we need.
    #[test]
    fn another_window_is_large_but_no_queue() {
        let mut text = Text::new();
        for n in 0..20 {
            match n {
                10 => text.send(250_000, 75),
                _ => text.send(2_000, 0),
            }
        }
        let rate = text.pace.rate();
        assert!(rate > Rate(8_000_000), "{rate:?}");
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
        assert_eq!(pace.told(), rate);
        assert_eq!(pace.opens(now), Some(now));
    }

    /// They will never see what they could not decode, only what comes after
    /// it.
    #[test]
    fn viewer_who_begins_anew_is_not_waited_for() {
        let mut now = Instant::now();
        let mut pace = Pace::new(Rate(10_000_000), now);
        for _ in 0..200 {
            now += FRAME;
            if pace.opens(now) == Some(now) {
                pace.sent(5_000, now);
            }
        }
        assert_eq!(pace.opens(now), None);
        pace.begin_anew();
        assert_eq!(pace.opens(now), Some(now));
        let rate = pace.rate();
        for _ in 0..200 {
            now += FRAME;
            pace.sent(5_000, now);
            pace.seen(pace.seen + 1, now + Duration::from_millis(20));
            assert!(pace.rate() >= rate);
        }
        assert_eq!(pace.opens(now), Some(now));
    }

    #[test]
    fn silent_viewer_gets_no_more() {
        let mut now = Instant::now();
        let mut pace = Pace::new(Rate(10_000_000), now);
        let mut sent = 0;
        for _ in 0..600 {
            now += FRAME;
            if pace.opens(now) == Some(now) {
                pace.sent(5_000, now);
                sent += 1;
            }
        }
        assert!((3..=120).contains(&sent), "{sent}");
        assert_eq!(pace.opens(now), None);
        // One word is enough to go on.
        pace.seen(sent, now);
        assert_eq!(pace.opens(now + FRAME), Some(now + FRAME));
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
            pace.opens(now);
        }
        assert!(pace.rate() <= Rate(10_000_000));
        assert!(pace.rate() >= Rate(100_000));
    }
}
