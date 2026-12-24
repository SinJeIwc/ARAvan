//! How large the pictures are and how often they come.

use super::pace::Rate;

/// What is more important when the network is slow.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Look {
    /// Sixty pictures in a second, for games and films. They become smaller.
    #[default]
    Smooth,
    /// Every letter can be read. The pictures come less often.
    Sharp,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Format {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

/// From the best one to the one for the worst network.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Formats {
    look: Look,
    all: Vec<Format>,
    chosen: usize,
}

/// Codecs of graphics cards go no further.
pub const LONGEST_SIDE: u32 = 4096;

const SHORTEST_SIDE: u32 = 16;

impl Formats {
    /// `lines` says how large a picture may be: 1440 means as many pixels as
    /// 2560x1440 has, in any shape.
    pub fn new(look: Look, lines: u32, width: u32, height: u32) -> Formats {
        let (wide, high) = (f64::from(width.max(1)), f64::from(height.max(1)));
        let largest = f64::from(lines) * f64::from(lines) * 16.0 / 9.0;
        let scale = (largest / wide / high)
            .sqrt()
            .min(f64::from(LONGEST_SIDE) / wide.max(high))
            .min(1.0);
        let format = |share: f64, fps| {
            let even = |side: f64| ((side * scale * share) as u32 & !1).max(SHORTEST_SIDE);
            Format {
                width: even(wide),
                height: even(high),
                fps,
            }
        };
        let all = match look {
            Look::Smooth => {
                let mut all = vec![format(1.0, 60)];
                let smaller = [0.75, 0.5, 0.375, 0.25].map(|share| format(share, 60));
                all.extend(smaller.into_iter().filter(Format::is_worth_it));
                let smallest = all[all.len() - 1];
                all.extend([30, 15].map(|fps| Format { fps, ..smallest }));
                all
            }
            Look::Sharp => [30, 15, 8, 4].map(|fps| format(1.0, fps)).to_vec(),
        };
        Formats {
            look,
            all,
            chosen: 0,
        }
    }

    pub fn chosen(&self) -> Format {
        self.all[self.chosen]
    }

    /// With more it does not get any better.
    pub fn most(&self) -> Rate {
        self.needs(0)
    }

    /// For a picture without visible flaws in which everything moves.
    fn needs(&self, number: usize) -> Rate {
        let bits = match self.look {
            Look::Smooth => 0.07,
            Look::Sharp => 0.1,
        };
        let Format { width, height, fps } = self.all[number];
        let pixels = f64::from(width) * f64::from(height) * f64::from(fps);
        Rate((pixels * bits) as u32)
    }

    /// Returns whether it is another one now.
    pub fn choose(&mut self, rate: Rate) -> bool {
        let before = self.chosen;
        while self.chosen + 1 < self.all.len() && rate < self.needs(self.chosen).times(0.4) {
            self.chosen += 1;
        }
        // Not at once back, or it would go to and fro.
        while self.chosen > 0 && rate >= self.needs(self.chosen - 1).times(0.7) {
            self.chosen -= 1;
        }
        self.chosen != before
    }
}

impl Format {
    /// There is not much to see on a smaller one.
    fn is_worth_it(&self) -> bool {
        self.width * self.height >= 320 * 180
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn best(look: Look, lines: u32, width: u32, height: u32) -> (u32, u32, u32) {
        let Format { width, height, fps } = Formats::new(look, lines, width, height).chosen();
        (width, height, fps)
    }

    #[test]
    fn picture_keeps_its_shape() {
        use Look::*;
        assert_eq!(best(Smooth, 1440, 2560, 1440), (2560, 1440, 60));
        assert_eq!(best(Sharp, 1440, 2560, 1440), (2560, 1440, 30));
        // Never larger than it is.
        assert_eq!(best(Smooth, 2160, 1920, 1080), (1920, 1080, 60));
        assert_eq!(best(Smooth, 1080, 3840, 2160), (1920, 1080, 60));
        // A screen on its side has as many pixels.
        assert_eq!(best(Smooth, 1080, 1080, 1920), (1080, 1920, 60));
        assert_eq!(best(Smooth, 1080, 3440, 1440), (2224, 930, 60));
        assert_eq!(best(Smooth, 2160, 7680, 1440), (4096, 768, 60));
        // A window can be of any size.
        assert_eq!(best(Smooth, 1440, 801, 333), (800, 332, 60));
        assert_eq!(best(Smooth, 1440, 7, 3), (16, 16, 60));
        assert_eq!(best(Smooth, 0, 640, 480), (16, 16, 60));
    }

    #[test]
    fn best_picture_needs_as_much_as_we_have_promised() {
        let most = |look, lines, height| {
            let rate = Formats::new(look, lines, height * 16 / 9, height).most();
            f64::from(rate.0) / 1e6
        };
        assert!((14.0..17.0).contains(&most(Look::Smooth, 1440, 1440)));
        assert!((8.0..10.0).contains(&most(Look::Smooth, 1440, 1080)));
        assert!((30.0..40.0).contains(&most(Look::Smooth, 2160, 2160)));
        assert!((10.0..14.0).contains(&most(Look::Sharp, 1440, 1440)));
    }

    #[test]
    fn slow_network_makes_it_smaller_or_slower() {
        for look in [Look::Smooth, Look::Sharp] {
            let mut formats = Formats::new(look, 1440, 2560, 1440);
            let best = formats.chosen();
            assert!(!formats.choose(formats.most()));
            assert!(formats.choose(Rate(2_000_000)));
            let slow = formats.chosen();
            match look {
                Look::Smooth => assert!(slow.width <= 1280 && slow.fps == 60, "{slow:?}"),
                Look::Sharp => assert!(slow.width == 2560 && slow.fps <= 15, "{slow:?}"),
            }
            assert!(formats.choose(Rate(1)));
            let worst = formats.chosen();
            assert!(worst.width * worst.fps < slow.width * slow.fps);
            assert!(!formats.choose(Rate(0)));
            assert!(formats.choose(Rate(u32::MAX)));
            assert_eq!(formats.chosen(), best);
        }
    }

    /// Every change costs the viewer a moment, so they must not go to and fro.
    #[test]
    fn small_changes_of_the_network_do_not_matter() {
        for look in [Look::Smooth, Look::Sharp] {
            for start in (300_000..16_000_000).step_by(100_000) {
                let mut formats = Formats::new(look, 1440, 2560, 1440);
                formats.choose(Rate(start));
                let changes = [start * 9 / 10, start, start * 11 / 10, start]
                    .into_iter()
                    .filter(|rate| formats.choose(Rate(*rate)));
                assert!(changes.count() <= 1, "{look:?} at {start}");
            }
        }
    }
}
