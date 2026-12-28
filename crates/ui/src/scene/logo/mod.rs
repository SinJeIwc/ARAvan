//! The logos of the program, a camel each. `docs/design/logo` has the
//! originals. To add one, add it to [`Logo`] and draw it in a file of its own;
//! its icon for the tray is in `apps/desktop/icon/tray`.

mod bubble;
mod face;
mod humps;
mod line;
mod loaf;
mod phones;
mod rock;
mod sketch;
mod sunset;

use gpui_kit::rgb;
use serde::{Deserialize, Serialize};

use self::sketch::{Shape, Sketch};
use super::badge::Mood;
use super::easel::Easel;
use super::outline::Spot;

/// Every logo is drawn on a sheet so wide and so high.
const SHEET: f32 = 512.;

const SQUARE: &str = "M256 0C76 0 0 76 0 256C0 436 76 512 256 512C436 512 512 436 512 256\
    C512 76 436 0 256 0Z";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Logo {
    /// Has seen everything and is surprised at nothing.
    #[default]
    Face,
    Bubble,
    Phones,
    Humps,
    Line,
    Sunset,
    Loaf,
    Rock,
}

impl Logo {
    pub const ALL: [Logo; 8] = [
        Logo::Face,
        Logo::Bubble,
        Logo::Phones,
        Logo::Humps,
        Logo::Line,
        Logo::Sunset,
        Logo::Loaf,
        Logo::Rock,
    ];

    fn sketch(self, mood: &Mood, small: bool) -> Vec<Shape> {
        let mut sketch = Sketch::default();
        let draw = match self {
            Logo::Face => face::draw,
            Logo::Bubble => bubble::draw,
            Logo::Phones => phones::draw,
            Logo::Humps => humps::draw,
            Logo::Line => line::draw,
            Logo::Sunset => sunset::draw,
            Logo::Loaf => loaf::draw,
            Logo::Rock => rock::draw,
        };
        draw(mood, small, &mut sketch);
        sketch.shapes
    }

    /// It fills the easel, which is as wide as it is high. Fine lines would
    /// only blur on something as small as a letter, so it can do without them.
    pub(super) fn paint(self, mood: &Mood, small: bool, easel: &mut Easel) {
        for shape in self.sketch(mood, small) {
            let colour = rgb(shape.colour).into();
            let draw = |pen: &mut _| shape.trace(pen, |[x, y]| [x / SHEET, y / SHEET]);
            match shape.line {
                Some(width) => easel.stroke(width / SHEET, colour, draw),
                None => easel.shape(colour, draw),
            }
        }
    }
}

/// Turns around a point.
fn turn([x, y]: Spot, [cx, cy]: Spot, angle: f32) -> Spot {
    let (sin, cos) = angle.sin_cos();
    let (x, y) = (x - cx, y - cy);
    [cx + x * cos - y * sin, cy + x * sin + y * cos]
}

/// How much of a move there is at `at`: nothing up to `from`, all of it from
/// `to` on.
fn ease(at: f32, from: f32, to: f32) -> f32 {
    let part = ((at - from) / (to - from)).clamp(0., 1.);
    part * part * (3. - 2. * part)
}

/// How far the square goes up and down from its middle at `x`.
fn reach(x: f32) -> f32 {
    let half = SHEET / 2.;
    let x = half - (x.clamp(0., SHEET) - half).abs();
    // A quarter of the square, from the top to the side.
    let (mut from, mut to) = (0_f32, 1_f32);
    for _ in 0..14 {
        let t = (from + to) / 2.;
        let left = 1. - t;
        let across = 256. * left.powi(3) + 228. * left * left * t;
        if across > x { from = t } else { to = t }
    }
    let t = (from + to) / 2.;
    half - (228. * (1. - t) * t * t + 256. * t.powi(3))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::Motion;

    #[test]
    fn square_is_as_wide_as_it_is_drawn() {
        assert!((reach(256.) - 256.).abs() < 0.1);
        assert!(reach(0.) < 2. && reach(512.) < 2.);
        // The middle of its corner.
        assert!((reach(60.5) - 195.5).abs() < 0.5);
        assert!((reach(451.5) - 195.5).abs() < 0.5);
    }

    #[test]
    fn every_logo_stays_inside_the_square() {
        let life = (0..150).map(|glance| Mood::at(f64::from(glance) * 0.73, Motion::All));
        for mood in life.chain([Mood::default()]) {
            for logo in Logo::ALL {
                for small in [false, true] {
                    for shape in logo.sketch(&mood, small) {
                        let half = shape.line.unwrap_or(0.) / 2.;
                        for [x, y] in shape.spots() {
                            let far = (y - 256.).abs() + half;
                            assert!(far <= reach(x) + 2., "{logo:?} at {x} {y}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn every_logo_lives() {
        for logo in Logo::ALL {
            let spots = |time| {
                let mood = Mood::at(time, Motion::All);
                let shapes = logo.sketch(&mood, false);
                let spots: Vec<_> = shapes.iter().flat_map(Shape::spots).collect();
                spots
            };
            assert_ne!(spots(0.), spots(0.7), "{logo:?}");
        }
    }
}
