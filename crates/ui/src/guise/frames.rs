//! What is drawn around a picture. Its middle is in the middle of the easel
//! and it is as high as the easel. The picture itself is under the frame, so
//! whatever is behind it has a hole.

use std::f64::consts::TAU;

use gpui_kit::{Hsla, black, rgb, white};

use super::Frame;
use crate::scene::{Easel, Pen, Pose, blend, camels, chance};

/// Of the picture.
const RADIUS: f32 = 0.5;
/// How far a frame may go from the middle, in radiuses.
pub const REACH: f32 = 1.62;

/// An angle that has been growing at this speed since the beginning. Counted so
/// that it does not start to jump after a week.
fn turned(time: f64, speed: f64) -> f32 {
    (time * speed).rem_euclid(TAU) as f32
}

/// Radiuses from the middle.
fn at(x: f32, y: f32) -> [f32; 2] {
    [0.5 + x * RADIUS, 0.5 + y * RADIUS]
}

fn around(angle: f32, far: f32) -> [f32; 2] {
    at(angle.cos() * far, angle.sin() * far)
}

/// The same line twice should have the same number of corners.
fn corners(count: usize) -> impl Iterator<Item = f32> {
    (0..count).map(move |k| k as f32 / count as f32 * TAU as f32)
}

/// A line that comes back to its start.
fn closed(pen: &mut Pen, mut points: impl Iterator<Item = [f32; 2]>) {
    let Some([x, y]) = points.next() else {
        return;
    };
    pen.start(x, y);
    points.for_each(|[x, y]| pen.line(x, y));
    pen.line(x, y);
}

/// An ellipse with such halves, turned and moved from the middle.
struct Oval {
    middle: [f32; 2],
    wide: f32,
    high: f32,
    turn: f32,
}

impl Oval {
    fn at(&self, x: f32, y: f32) -> [f32; 2] {
        let (sin, cos) = self.turn.sin_cos();
        let (x, y) = (x * self.wide, y * self.high);
        at(
            self.middle[0] + x * cos - y * sin,
            self.middle[1] + x * sin + y * cos,
        )
    }

    fn draw(&self, pen: &mut Pen) {
        // Such curves cannot be told from an ellipse.
        const BEND: f32 = 0.5523;
        let [x, y] = self.at(1., 0.);
        pen.start(x, y);
        for (x, y) in [(1., 0.), (0., 1.), (-1., 0.), (0., -1.)] {
            let next = (-y, x);
            pen.cubic(
                self.at(x + BEND * next.0, y + BEND * next.1),
                self.at(next.0 + BEND * x, next.1 + BEND * y),
                self.at(next.0, next.1),
            );
        }
    }
}

pub fn paint(frame: Frame, colours: [Hsla; 2], time: f64, easel: &mut Easel) {
    match frame {
        Frame::None => {}
        Frame::Caravan => caravan(colours, time, easel),
        Frame::Fire => fire(colours, time, easel),
        Frame::Orbit => orbit(colours, time, easel),
        Frame::Aurora => aurora(colours, time, easel),
        Frame::Snow => snow(colours, time, easel),
        Frame::Petals => petals(colours, time, easel),
        Frame::Pixels => pixels(colours, time, easel),
    }
}

/// Four camels go round and round.
fn caravan([coat, rug]: [Hsla; 2], time: f64, easel: &mut Easel) {
    let road = Oval {
        middle: [0., 0.],
        wide: 1.1,
        high: 1.1,
        turn: 0.,
    };
    easel.stroke(0.05 * RADIUS, rug.opacity(0.5), |pen| road.draw(pen));
    let poses = [0., 1., 2., 3.].map(|k| {
        let turn = turned(time, 0.5) + k * TAU as f32 / 4.;
        let [x, y] = at(turn.sin() * 1.08, -turn.cos() * 1.08);
        Pose {
            x,
            y,
            width: 0.52 * RADIUS,
            step: turned(time, 6.) + 2. * k,
            tilt: turn,
            facing: 1.,
            chew: 0.,
            blink: false,
            body: coat,
            rug: Some(rug),
            load: false,
        }
    });
    camels(&poses, easel);
}

fn fire([inner, outer]: [Hsla; 2], time: f64, easel: &mut Easel) {
    for (colour, high, late) in [(outer.opacity(0.75), 1.42, 0.), (inner, 1.24, 2.1)] {
        let far = |angle: f32| {
            // The flames are higher at the top.
            let up = 0.45 + 0.55 * (-angle.sin()).max(0.);
            let tongues = (angle * 9. + turned(time, 7.) + late).sin()
                * (angle * 5. - turned(time, 5.2) + late).sin();
            1. + (high - 1.) * up * (0.35 + 0.9 * (0.5 + 0.5 * tongues))
        };
        // The edge of the picture is soft, so the hole is a little smaller.
        let hole = 1. - easel.pixels(0.6) / RADIUS;
        easel.shape(colour, |pen| {
            closed(pen, corners(72).map(|angle| around(angle, far(angle))));
            closed(pen, corners(48).map(|angle| around(-angle, hole)));
        });
    }
}

fn orbit(colours: [Hsla; 2], time: f64, easel: &mut Easel) {
    const FAR: f32 = 1.42;
    for k in 0..3 {
        let colour = colours[k % 2];
        let ring = Oval {
            middle: [0., 0.],
            wide: FAR,
            high: FAR * 0.36,
            turn: k as f32 * TAU as f32 / 6. + turned(time, 0.12),
        };
        easel.stroke(0.05 * RADIUS, colour.opacity(0.55), |pen| ring.draw(pen));
        let angle = turned(time, 1.7 + 0.35 * k as f64) + 2. * k as f32;
        let [x, y] = ring.at(angle.cos(), angle.sin());
        easel.dot(x, y, 0.11 * RADIUS, colour);
    }
}

fn aurora(colours: [Hsla; 2], time: f64, easel: &mut Easel) {
    const WIDTH: f32 = 0.12;
    for line in 0..4 {
        let n = line as f32;
        let far = |angle: f32| {
            let far = 1.1
                + 0.09 * n
                + 0.09 * (3. * angle + turned(time, 1. + 0.25 * f64::from(n)) + n).sin()
                + 0.06 * (5. * angle - turned(time, 1.4)).sin();
            // Under the picture it could not be seen.
            far.max(1. + WIDTH / 2.)
        };
        let colour = colours[line % 2].opacity(0.8 - 0.16 * n);
        easel.stroke(WIDTH * RADIUS, colour, |pen| {
            closed(pen, corners(60).map(|angle| around(angle, far(angle))));
        });
    }
}

fn snow([_, tint]: [Hsla; 2], time: f64, easel: &mut Easel) {
    let cap = |pen: &mut Pen| {
        let [x, y] = at(-0.86, -0.5);
        pen.start(x, y);
        for (by, to) in [
            ((-0.8, -1.16), (-0.1, -1.2)),
            ((0.66, -1.22), (0.88, -0.46)),
            ((0.72, -0.42), (0.62, -0.62)),
            ((0.44, -0.5), (0.3, -0.76)),
            ((0., -0.62), (-0.24, -0.8)),
            ((-0.44, -0.5), (-0.6, -0.66)),
            ((-0.7, -0.4), (-0.86, -0.5)),
        ] {
            pen.curve(at(by.0, by.1), at(to.0, to.1));
        }
    };
    // White alone would be lost on a light sheet.
    easel.stroke(0.08 * RADIUS, blend(tint, black(), 0.1), cap);
    easel.shape(blend(white(), tint, 0.1), cap);
    let flake = blend(white(), tint, 0.4);
    for k in 0..12 {
        let speed = 0.16 + 0.1 * f64::from(chance(3, k));
        let down = (time * speed + f64::from(chance(4, k))).fract() as f32;
        let sway = 0.06 * (turned(time, 1.) + k as f32).sin();
        let [x, y] = at(2.9 * chance(5, k) - 1.45 + sway, 2.9 * down - 1.45);
        let seen = (down * TAU as f32 / 2.).sin();
        let size = 0.035 + 0.04 * chance(6, k);
        easel.dot(x, y, size * RADIUS, flake.opacity(seen));
    }
}

fn petals(colours: [Hsla; 2], time: f64, easel: &mut Easel) {
    const COUNT: usize = 14;
    let swing = 0.1 * turned(time, 0.5).sin();
    let place = |k: usize| k as f32 / COUNT as f32 * TAU as f32 + swing;
    for (own, colour) in colours.into_iter().enumerate() {
        easel.shape(colour, |pen| {
            for k in (0..COUNT).filter(|k| usize::from(k % 3 == 0) == own) {
                let (sin, cos) = place(k).sin_cos();
                let petal = Oval {
                    middle: [1.1 * sin, -1.1 * cos],
                    wide: 0.2,
                    high: 0.1,
                    turn: place(k) + 0.7 + 0.22 * (turned(time, 1.3) + k as f32).sin(),
                };
                petal.draw(pen);
            }
        });
    }
    let heart = rgb(0xfff7e2).into();
    for k in (0..COUNT).step_by(3) {
        let (sin, cos) = (place(k) + 0.12).sin_cos();
        let [x, y] = at(1.1 * sin, -1.1 * cos);
        easel.dot(x, y, 0.065 * RADIUS, heart);
    }
}

fn pixels(colours: [Hsla; 2], time: f64, easel: &mut Easel) {
    const COUNT: usize = 26;
    const LIT: usize = 9;
    const SIDE: f32 = 0.15;
    let step = (time * 9.).rem_euclid(COUNT as f64) as usize;
    for (k, angle) in corners(COUNT).enumerate() {
        let on = (k * 7 + step) % COUNT;
        let light = if on < LIT {
            1. - 0.09 * on as f32
        } else {
            0.22
        };
        let snap = |far: f32| ((far * 1.13 / SIDE).round() - 0.5) * SIDE;
        let [x, y] = at(snap(angle.cos()), snap(angle.sin()));
        let side = 0.92 * SIDE * RADIUS;
        easel.bar(x, y, side, side, colours[k % 2].opacity(light));
    }
}
