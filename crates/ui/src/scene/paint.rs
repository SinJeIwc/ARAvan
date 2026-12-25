//! Paints a [`Scene`] from the sky down to the ground under the feet.

use gpui_kit::{Hsla, hsla, rgb};

use super::easel::{Easel, blend};
use super::place::hash;
use super::veil::Veil;
use super::weather::{Bit, Fall, Look};
use super::{LAYERS, Scene, Sun, scenery};

/// Where the colours of the sky lie, from the top to the horizon.
pub(super) const SKY: [f32; 4] = [0., 0.327, 0.636, 0.86];
const STARS: usize = 110;
/// How far apart the points of the ground are, in pixels.
const STEP: f32 = 6.;

pub(super) fn sky(scene: &Scene, time: f64, easel: &mut Easel) {
    let colours = scene.sky();
    for band in 0..SKY.len() - 1 {
        easel.band(SKY[band], SKY[band + 1], colours[band], colours[band + 1]);
    }
    stars(scene.stars(), time, easel);
}

/// Rain does not come from a clear sky.
pub(super) fn clouds(strength: f32, scene: &Scene, easel: &mut Easel) {
    let grey = blend(scene.sky()[1], rgb(0x59606e), 0.6);
    let (top, bottom) = (grey.opacity(0.75 * strength), grey.opacity(0.35 * strength));
    easel.band(0., SKY[3], top, bottom);
}

fn stars(brightness: f32, time: f64, easel: &mut Easel) {
    if brightness < 0.02 {
        return;
    }
    // A small picture with as many would look like snow.
    let few = (easel.width / easel.pixels(1.).powi(2) / 700.) as usize;
    for i in 0..STARS.min(few) {
        let i = i as f64;
        let twinkle = 0.55 + 0.45 * (time * (0.6 + hash(7., i)) + i).sin();
        let light = brightness * (twinkle * (0.25 + 0.7 * hash(8., i))) as f32;
        let (x, y) = (hash(5., i) as f32, hash(6., i).powf(1.6) as f32);
        let radius = easel.pixels((0.5 + 1.1 * hash(9., i)) as f32);
        easel.dot(
            x * easel.width,
            y * 0.6,
            radius,
            hsla(0.125, 1., 0.96, light),
        );
    }
}

pub(super) fn sun(sun: &Sun, scene: &Scene, veil: &Veil, easel: &mut Easel) {
    // On a tall screen it would take up half the sky.
    let radius = sun.radius.min(easel.pixels(900. * sun.radius));
    // In a narrow window it would hide behind the edge.
    let x = (sun.x * easel.width).max(easel.pixels(60.).min(easel.width / 2.));
    let rays = [(4.5, 0.18), (2.2, 0.24), (0.8, 0.34)];
    let bright = 1. - 0.8 * veil.written(x, sun.y);
    let rays = rays.map(|(far, light)| (far, sun.halo.opacity(light * bright)));
    easel.glow(x, sun.y, radius, &rays);
    easel.dot(
        x,
        sun.y,
        radius,
        veil.dimmed(x, sun.y, sun.disc, scene.sky_at(sun.y)),
    );
    // At night it is the moon.
    let stain = sun.halo.opacity(0.7 * (scene.stars() - 0.5).max(0.));
    for (dx, dy, size) in [(-0.35, -0.2, 0.24), (0.25, 0.35, 0.17), (0.3, -0.35, 0.11)] {
        easel.dot(x + dx * radius, sun.y + dy * radius, size * radius, stain);
    }
}

/// The layers from the first of `layers` to the last, with all that grows on
/// them.
pub(super) fn land(scene: &Scene, layers: std::ops::Range<usize>, time: f64, easel: &mut Easel) {
    debug_assert!(layers.end <= LAYERS);
    for layer in layers {
        let step = easel.pixels(STEP);
        let points = (easel.width / step).ceil() as usize + 1;
        let end = easel.width + step;
        easel.shape(scene.colour(layer), |pen| {
            pen.start(-step, 1.01);
            for x in (0..=points).map(|i| (i as f32 - 1.) * step) {
                pen.line(x, scene.ground(layer, x));
            }
            pen.line(end, 1.01);
        });
        for (place, share) in scene.shown() {
            scenery::relief(scene, place, layer, share, time, easel);
        }
        for (place, share) in scene.shown() {
            // Two forests at once look like a thicket, so one goes first.
            let share = (share * 2. - 1.).max(0.);
            scenery::growth(scene, place, layer, share, time, easel);
        }
    }
}

pub(super) fn fall(fall: &Fall, easel: &mut Easel) {
    // In a small window there would be a blizzard instead of snow.
    let room = (easel.width / easel.pixels(7.)) as usize;
    let few = fall.weather().is_sparse();
    let bits = fall.bits().take(if few { usize::MAX } else { room });
    for bit in bits {
        paint_bit(&bit, fall.strength(), easel);
    }
}

fn paint_bit(bit: &Bit, strength: f32, easel: &mut Easel) {
    let (x, y) = (bit.x * easel.width, bit.y);
    let light = strength * bit.light;
    let colour = |rgb_: u32| Hsla::from(rgb(rgb_)).opacity(light);
    match bit.look {
        Look::Flake(radius) => easel.dot(x, y, easel.pixels(radius), colour(0xffffff)),
        Look::Streak(length) => {
            let (dx, dy) = (easel.pixels(0.16 * length), easel.pixels(length));
            easel.stroke(easel.pixels(1.2), colour(0xcde2ff), |pen| {
                pen.start(x, y);
                pen.line(x + dx, y - dy);
            });
        }
        Look::Firefly(radius) => {
            let radius = easel.pixels(radius);
            easel.glow(x, y, radius, &[(3.2, colour(0xffe88c).opacity(0.75))]);
            easel.dot(x, y, radius, colour(0xfff3bd));
        }
        Look::Ember(radius) => {
            let radius = easel.pixels(radius);
            easel.glow(x, y, radius, &[(2.4, colour(0xff8c3c).opacity(0.6))]);
            easel.dot(x, y, radius, colour(0xffc06a));
        }
        Look::Petal { long, wide, turn } => {
            let (sin, cos) = turn.sin_cos();
            let (long, wide) = (easel.pixels(long), easel.pixels(wide));
            let at = |along: f32, across: f32| {
                let (along, across) = (along * long, across * wide);
                [
                    x + along * cos - across * sin,
                    y + along * sin + across * cos,
                ]
            };
            easel.shape(colour(0xffb8cf), |pen| {
                let tip = at(-1., 0.);
                pen.start(tip[0], tip[1]);
                pen.curve(at(0.1, 1.9), at(1., 0.));
                pen.curve(at(0.1, -1.9), tip);
            });
        }
    }
}
