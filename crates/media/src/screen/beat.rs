//! So many pictures in a second and not more. They come unevenly, so one may
//! go a little early if the last one was late. Otherwise every small delay
//! would cost a picture.

use std::time::{Duration, Instant};

pub struct Beat {
    next: Instant,
}

impl Beat {
    pub fn new(now: Instant) -> Beat {
        Beat { next: now }
    }

    /// When the next picture may go.
    pub fn next(&self) -> Instant {
        self.next
    }

    /// One goes now.
    pub fn strike(&mut self, fps: u32, now: Instant) {
        let pause = Duration::from_secs(1) / fps.max(1);
        self.next = (self.next + pause).max(now + pause / 2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many pictures of a source go through in ten seconds, if those that
    /// are too early do not wait. Each comes up to `late` after its time.
    fn count(source: u32, fps: u32, late: Duration) -> usize {
        let start = Instant::now();
        let mut beat = Beat::new(start);
        let mut dice = 7_u32;
        let mut times = (0..source * 10).map(|n| {
            dice = dice.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let late = late * (dice >> 16 & 0xFF) / 255;
            start + Duration::from_secs(1) / source * n + late
        });
        let mut goes = |now| {
            let goes = now >= beat.next();
            if goes {
                beat.strike(fps, now);
            }
            goes
        };
        times.by_ref().filter(|now| goes(*now)).count()
    }

    #[test]
    fn uneven_pictures_all_go_through() {
        for late in [0, 1, 4, 8].map(Duration::from_millis) {
            let count = count(60, 60, late);
            assert!(count >= 585, "{count} of 600 with {late:?}");
        }
    }

    #[test]
    fn fast_screen_is_slowed_down() {
        for (source, fps) in [(144, 60), (75, 60), (240, 60), (60, 30), (60, 8), (144, 4)] {
            for late in [0, 3].map(Duration::from_millis) {
                let count = count(source, fps, late);
                let best = fps as usize * 10;
                let range = best * 9 / 10..=best + 2;
                assert!(range.contains(&count), "{count} of {best} from {source}");
            }
        }
    }
}
