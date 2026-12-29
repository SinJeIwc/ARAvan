//! A garland of lamps. A camel can bring a box with photos, and they fly out of
//! it and hang on the string.

use std::f32::consts::PI;

use gpui_kit::prelude::*;
use gpui_kit::{App, Hsla, Window, canvas, rgb};

use super::camel::{Pose, camels};
use super::easel::Easel;
use super::{Hour, LAYERS, Place, Scene};

/// How many seconds the camel is on its way.
const COMES: f32 = 1.5;
/// By then every photo is in its place.
const OVER: f32 = 4.;
/// How long the lamps light up one after another.
const LIGHTS: f32 = 0.6;
const LAMPS: usize = 13;
const LIGHT: u32 = 0xffd682;
const PAPER: u32 = 0xfffdf8;
/// They were taken in different places at different hours.
const PHOTOS: [(Place, Hour); 5] = [
    (Place::Peaks, Hour::Morning),
    (Place::Forest, Hour::Evening),
    (Place::Sea, Hour::Day),
    (Place::Steppe, Hour::Evening),
    (Place::Dunes, Hour::Morning),
];
/// The width of a photo in its heights.
const SHAPE: f32 = 1.4;

#[derive(IntoElement)]
pub struct Garland {
    seconds: f32,
    /// Of the camel, if there is one.
    rug: Option<Hsla>,
}

impl Garland {
    /// It hangs there already. Its lamps glimmer as the time goes.
    pub fn new(seconds: f32) -> Garland {
        let rug = None;
        Garland { seconds, rug }
    }

    /// So many seconds ago the camel has set off. `None` if nothing moves, and
    /// then it has come long ago.
    pub fn brought(seconds: Option<f32>, rug: Hsla) -> Garland {
        Garland {
            seconds: seconds.unwrap_or(OVER),
            rug: Some(rug),
        }
    }

    /// For how long the box has been open.
    fn open(&self) -> f32 {
        match self.rug {
            Some(_) => (self.seconds - COMES).max(0.),
            None => OVER,
        }
    }

    /// The string from its left end to its right one.
    fn string(&self, part: f32, width: f32) -> [f32; 2] {
        let sway = 0.011 * (0.9 * self.seconds + 5. * part).sin();
        [part * width, 0.1 + 0.13 * (PI * part).sin() + sway]
    }

    fn paint(&self, easel: &mut Easel) {
        let wide = easel.width;
        let lit = (self.open() / LIGHTS).min(1.);
        if lit > 0. {
            let thread = Hsla::from(rgb(0xfff4df)).opacity(0.7);
            easel.stroke(easel.pixels(1.5), thread, |pen| {
                let [x, y] = self.string(0., wide);
                pen.start(x, y);
                for k in 1..=40 {
                    let [x, y] = self.string(lit * k as f32 / 40., wide);
                    pen.line(x, y);
                }
            });
        }
        for k in 0..LAMPS {
            let part = (k as f32 + 0.5) / LAMPS as f32;
            if part <= lit {
                let [x, y] = self.string(part, wide);
                let bright = 0.75 + 0.25 * (2.3 * self.seconds + 1.9 * k as f32).sin();
                self.lamp(x, y + easel.pixels(3.), bright, easel);
            }
        }
        if let Some(rug) = self.rug {
            self.herd(rug, easel);
        }
    }

    fn lamp(&self, x: f32, y: f32, bright: f32, easel: &mut Easel) {
        let light = Hsla::from(rgb(LIGHT));
        let radius = easel.pixels(2.8);
        easel.glow(x, y, radius, &[(4., light.opacity(0.5 * bright))]);
        easel.dot(x, y, radius, light.opacity(bright));
    }

    /// The camel and what was in its box.
    fn herd(&self, rug: Hsla, easel: &mut Easel) {
        let (wide, open) = (easel.width, self.open());
        let width = easel.pixels(76.).min(0.5);
        let stands = 0.87 * wide;
        let left = 1. - (self.seconds / COMES).min(1.);
        let x = stands - (stands + width) * left * left;
        let hop = match open < 0.35 {
            true => 0.07 * (PI * open / 0.35).sin(),
            false => 0.,
        };
        let camel = Pose {
            x,
            y: 0.93 - hop,
            width,
            // By the way that is left, so that it stops on all its feet.
            step: 14. * (x - stands),
            tilt: 0.,
            facing: 1.,
            chew: 0.,
            blink: self.seconds % 3.7 < 0.12,
            body: Scene::new(Place::Dunes, Hour::Night).coat(),
            rug: Some(rug),
            load: true,
        };
        camels(&[camel], easel);
        for (k, (place, hour)) in PHOTOS.into_iter().enumerate() {
            let k = k as f32;
            let come = ((open - 0.12 - 0.11 * k) / 0.75).clamp(0., 1.);
            if come == 0. {
                continue;
            }
            let come = 1. - (1. - come).powi(3);
            let [hangs, under] = self.string(0.09 + 0.155 * k, wide);
            let from = [x - 0.16 * width, 0.93 - 0.72 * width];
            let flight = |from: f32, to: f32| from + (to - from) * come;
            let side = if k % 2. == 0. { -3. } else { 3. };
            let sheet = Sheet {
                middle: [
                    flight(from[0], hangs),
                    flight(from[1], under + 0.2) - 0.16 * (PI * come).sin(),
                ],
                high: 0.266 * flight(0.2, 1.),
                turn: side * (1. - come) + 0.05 * (1.1 * self.seconds + k).sin() * come,
            };
            sheet.paint(&Scene::new(place, hour), easel);
        }
    }
}

/// A photo in a white frame, turned as it hangs or flies.
struct Sheet {
    middle: [f32; 2],
    high: f32,
    turn: f32,
}

impl Sheet {
    /// Both are counted in heights of the photo from its upper left corner.
    fn at(&self, x: f32, y: f32) -> [f32; 2] {
        let (x, y) = ((x - SHAPE / 2.) * self.high, (y - 0.5) * self.high);
        let (sin, cos) = self.turn.sin_cos();
        [
            self.middle[0] + x * cos - y * sin,
            self.middle[1] + x * sin + y * cos,
        ]
    }

    fn fill(&self, colour: Hsla, easel: &mut Easel, corners: impl IntoIterator<Item = [f32; 2]>) {
        let mut corners = corners.into_iter().map(|[x, y]| self.at(x, y));
        easel.shape(colour, |pen| {
            if let Some([x, y]) = corners.next() {
                pen.start(x, y);
            }
            corners.for_each(|[x, y]| pen.line(x, y));
        });
    }

    fn paint(&self, scene: &Scene, easel: &mut Easel) {
        const RIM: f32 = 0.09;
        const SLICES: usize = 9;
        const POINTS: usize = 16;
        let block = |[left, right]: [f32; 2], [top, bottom]: [f32; 2]| {
            [[left, top], [right, top], [right, bottom], [left, bottom]]
        };
        let frame = block([-RIM, SHAPE + RIM], [-RIM, 1.26]);
        self.fill(Hsla::from(rgb(PAPER)), easel, frame);
        for slice in 0..SLICES {
            let [top, bottom] = [slice, slice + 1].map(|k| k as f32 / SLICES as f32);
            let colour = scene.sky_at((top + bottom) / 2.);
            // Everything below it is painted over by the next one.
            self.fill(colour, easel, block([0., SHAPE], [top, 1.]));
        }
        let sun = scene.sun();
        let [x, y] = self.at(sun.x * SHAPE, sun.y);
        easel.dot(x, y, 2. * sun.radius * self.high, sun.disc);
        for layer in 0..LAYERS {
            let hills = (0..=POINTS).map(|k| {
                let x = SHAPE * k as f32 / POINTS as f32;
                [x, scene.ground(layer, x).clamp(0., 1.)]
            });
            let hills = hills.chain([[SHAPE, 1.], [0., 1.]]);
            self.fill(scene.colour(layer), easel, hills);
        }
    }
}

impl RenderOnce for Garland {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                if let Some(mut easel) = Easel::new(bounds, window) {
                    self.paint(&mut easel);
                }
            },
        )
        .size_full()
    }
}
