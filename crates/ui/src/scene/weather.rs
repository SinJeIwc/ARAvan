//! What falls from the sky or flies over the ground.

use std::f32::consts::TAU;

use super::Weather;
use super::place::hash;

/// Seconds until it snows in full.
const SETTLE: f32 = 1.2;

pub(super) struct Fall {
    weather: Weather,
    bits: Vec<Drop>,
    time: f32,
    strength: f32,
    stopping: bool,
    /// For the next accidental number.
    luck: u32,
}

struct Drop {
    x: f32,
    y: f32,
    /// From the farthest, 0.35, to the nearest, 1.
    near: f32,
    phase: f32,
}

/// One flake or drop. The place is a share of the window.
pub(super) struct Bit {
    pub x: f32,
    pub y: f32,
    pub light: f32,
    pub look: Look,
}

/// Measures are in pixels.
pub(super) enum Look {
    Flake(f32),
    Streak(f32),
    Firefly(f32),
    Ember(f32),
    Petal { long: f32, wide: f32, turn: f32 },
}

impl Weather {
    fn amount(self) -> usize {
        match self {
            Weather::Clear => 0,
            Weather::Snow => 170,
            Weather::Rain => 150,
            Weather::Fireflies | Weather::Petals => 26,
            Weather::Embers => 40,
        }
    }

    /// There are only a few of them in a window of any size.
    pub(super) fn is_sparse(self) -> bool {
        self.amount() <= 40
    }
}

impl Fall {
    pub fn new(weather: Weather) -> Fall {
        let bit = |i: usize| {
            let number = |k: f64| hash(k, i as f64) as f32;
            Drop {
                x: number(91.),
                y: number(92.),
                near: 0.35 + 0.65 * number(93.),
                phase: number(94.) * TAU,
            }
        };
        Fall {
            weather,
            bits: (0..weather.amount()).map(bit).collect(),
            time: 0.,
            strength: 0.,
            stopping: false,
            luck: 0,
        }
    }

    pub fn weather(&self) -> Weather {
        self.weather
    }

    pub fn strength(&self) -> f32 {
        self.strength
    }

    pub fn stop(&mut self) {
        self.stopping = true;
    }

    pub fn go_on(&mut self) {
        self.stopping = false;
    }

    pub fn is_over(&self) -> bool {
        self.stopping && self.strength <= 0.
    }

    pub fn is_settled(&self) -> bool {
        !self.stopping && self.strength >= 1.
    }

    /// For those who do not want to see it come and go.
    pub fn settle(&mut self) {
        self.strength = if self.stopping { 0. } else { 1. };
    }

    pub fn advance(&mut self, seconds: f32) {
        let step = seconds / SETTLE;
        self.strength = match self.stopping {
            true => (self.strength - step).max(0.),
            false => (self.strength + step).min(1.),
        };
        // The sines below lose their smoothness in large numbers.
        self.time = (self.time + seconds) % (1000. * TAU);
        let time = self.time;
        for bit in &mut self.bits {
            let (near, phase) = (bit.near, bit.phase);
            let (dx, dy) = match self.weather {
                Weather::Clear => (0., 0.),
                Weather::Snow => (0.006 + 0.008 * (time * 0.6 + phase).sin(), 0.045 * near),
                Weather::Rain => (-0.05 * near, 1.25 * near),
                Weather::Fireflies => (
                    0.004 * (time * 0.13 * near + phase).cos(),
                    0.008 * (time * 0.2 + phase).cos(),
                ),
                Weather::Petals => (0.02 + 0.015 * (time + phase).sin(), 0.05 * near),
                Weather::Embers => (0.012 * (time * 1.4 + phase).sin(), -0.06 * near),
            };
            bit.x += dx * seconds;
            bit.y += dy * seconds;
            // Embers burn out halfway to the top.
            let top = match self.weather {
                Weather::Embers => 0.35,
                _ => -0.05,
            };
            if bit.y > 1.05 || bit.y < top {
                bit.y = if dy > 0. { -0.03 } else { 1.05 };
                self.luck = self.luck.wrapping_add(1);
                bit.x = hash(95., f64::from(self.luck % 100_000)) as f32;
            }
            if !(-0.05..=1.05).contains(&bit.x) {
                bit.x = if dx > 0. { -0.05 } else { 1.05 };
            }
        }
    }

    pub fn bits(&self) -> impl Iterator<Item = Bit> {
        self.bits.iter().map(|bit| self.show(bit))
    }

    fn show(&self, bit: &Drop) -> Bit {
        let Drop { x, y, near, phase } = *bit;
        let time = self.time;
        let (y, light, look) = match self.weather {
            Weather::Clear | Weather::Snow => {
                let look = Look::Flake(0.8 + 2.1 * near * near);
                (y, 0.35 + 0.55 * near, look)
            }
            Weather::Rain => (y, 0.16 + 0.3 * near, Look::Streak(15. * near)),
            Weather::Fireflies => {
                let blink = (time * 1.1 * near + phase).sin().max(0.);
                // They keep to the ground.
                let y = 0.5 + 0.46 * y.clamp(0., 1.);
                (y, blink * blink, Look::Firefly(1.7 * near))
            }
            Weather::Petals => {
                let flutter = 0.4 + 0.6 * (time * 1.3 + phase).sin().abs();
                let look = Look::Petal {
                    long: 5.5 * near,
                    wide: 2.8 * near * flutter,
                    turn: time * near + phase,
                };
                (y, 0.55 + 0.4 * near, look)
            }
            Weather::Embers => {
                let fading = ((y - 0.35) * 2.5).clamp(0., 1.);
                let flicker = 0.6 + 0.4 * (time * 5. + phase).sin();
                (y, 0.95 * fading * flicker, Look::Ember(0.7 + 1.3 * near))
            }
        };
        Bit { x, y, light, look }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1. / 30.;

    #[test]
    fn weather_never_runs_out() {
        for weather in Weather::ALL {
            let mut fall = Fall::new(weather);
            let much = fall.bits().count();
            for _ in 0..10 * 60 * 30 {
                fall.advance(FRAME);
                for bit in fall.bits() {
                    let inside = -0.05..=1.06;
                    let here = inside.contains(&bit.x) && inside.contains(&bit.y);
                    assert!(here, "{weather:?} {} {}", bit.x, bit.y);
                }
            }
            assert_eq!(fall.bits().count(), much, "{weather:?}");
        }
    }

    #[test]
    fn weather_has_a_limit() {
        for weather in Weather::ALL {
            let many = Fall::new(weather).bits().count();
            assert!(many <= 170, "{weather:?} {many}");
            assert_eq!(many == 0, weather == Weather::Clear);
        }
    }

    #[test]
    fn weather_comes_and_goes_softly() {
        let mut fall = Fall::new(Weather::Snow);
        assert_eq!(fall.strength(), 0.);
        fall.advance(0.1);
        assert!(fall.strength() < 0.3);
        (0..60).for_each(|_| fall.advance(FRAME));
        assert_eq!(fall.strength(), 1.);
        fall.stop();
        assert!(!fall.is_over());
        (0..60).for_each(|_| fall.advance(FRAME));
        assert!(fall.is_over());
    }
}
