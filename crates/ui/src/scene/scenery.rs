//! What lies on the ground of a place and what stands on it. To add something
//! to a place, give its layer a line in [`growth`].

use gpui_kit::{Hsla, rgb};

use super::easel::{Easel, blend};
use super::place::{Shape, hash};
use super::{FOOT, Place, ROAD, Scene};

/// Shadows, snow and the light on the water. They follow from the shape of the
/// ground, so a new place gets them by itself.
pub(super) fn relief(
    scene: &Scene,
    place: Place,
    layer: usize,
    share: f32,
    time: f64,
    easel: &mut Easel,
) {
    let ground = Ground {
        scene,
        layer,
        share,
    };
    match *place.land().shape(layer) {
        Shape::Dune(seed, width) => ground.dunes(seed, width, easel),
        Shape::Peaks(seed, width) => ground.peaks(seed, width, easel),
        Shape::Water | Shape::Waves => ground.water(time, easel),
        Shape::Hill(..) | Shape::Flat(..) | Shape::Island => {}
    }
}

pub(super) fn growth(
    scene: &Scene,
    place: Place,
    layer: usize,
    share: f32,
    time: f64,
    easel: &mut Easel,
) {
    if share < 0.02 {
        return;
    }
    let ground = Ground {
        scene,
        layer,
        share,
    };
    match (place, layer) {
        (Place::Dunes, 2) => ground.palms(time, easel),
        (Place::Peaks, 2) => ground.firs(0.03, 1., easel),
        (Place::Forest, 1) => ground.firs(0.022, 1., easel),
        (Place::Forest, 2) => ground.firs(0.04, 1., easel),
        (Place::Forest, 4) => ground.firs(0.12, 0.45, easel),
        (Place::Sea, 2) => ground.boats(time, easel),
        (Place::Steppe, 2) => ground.yurts(time, easel),
        _ => {}
    }
}

struct Ground<'a> {
    scene: &'a Scene,
    layer: usize,
    /// How much of the place there is on the way to it.
    share: f32,
}

impl Ground<'_> {
    fn at(&self, x: f32) -> f32 {
        self.scene.ground(self.layer, x)
    }

    fn colour(&self) -> Hsla {
        self.scene.colour(self.layer)
    }

    fn shade(&self, with: u32, part: f32) -> Hsla {
        blend(self.colour(), rgb(with), part).opacity(self.share)
    }

    /// Things made by people, in the light of this hour and in this haze.
    fn painted(&self, colour: u32) -> Hsla {
        let lit = self.scene.lit(colour);
        blend(lit, self.colour(), 0.12).opacity(self.share)
    }

    /// Everything that repeats after `width`: the number and the left edge.
    fn repeated(&self, seed: f64, width: f64, easel: &Easel) -> impl Iterator<Item = (f64, f32)> {
        let passed = self.scene.passed(self.layer);
        let first = (passed / width + seed).floor() - 1.;
        let last = ((f64::from(easel.width) + passed) / width + seed).ceil() + 1.;
        let count = (last - first) as usize + 1;
        (0..count).map(move |i| {
            let k = first + i as f64;
            (k, ((k - seed) * width - passed) as f32)
        })
    }

    /// Things that stand about, not too evenly: where, and an accidental
    /// number of each.
    fn scattered(&self, seed: f64, width: f64, easel: &Easel) -> impl Iterator<Item = (f64, f32)> {
        self.repeated(0., width, easel).map(move |(k, left)| {
            let luck = hash(seed, k) as f32;
            (k, left + (0.2 + 0.6 * luck) * width as f32)
        })
    }

    fn dunes(&self, seed: f64, width: f64, easel: &mut Easel) {
        let (width_, foot) = (width as f32, self.scene.foot(self.layer) as f32);
        let dunes: Vec<_> = self.repeated(seed, width, easel).collect();
        easel.shape(self.shade(0x140a28, 0.22), |pen| {
            for (_, left) in dunes {
                let at = |part: f32| left + part * width_;
                let (x, y) = (at(0.62), self.at(at(0.62)));
                pen.start(x, y);
                for x in (1..=19).map(|i| at(0.62 + 0.02 * i as f32)) {
                    pen.line(x, self.at(x));
                }
                pen.cubic(
                    [at(0.93), foot + 0.05],
                    [at(0.66), foot + 0.03],
                    [at(0.5), foot + 0.13],
                );
                pen.cubic([at(0.62), foot], [at(0.52), y + 0.045], [x, y]);
            }
        });
    }

    fn peaks(&self, seed: f64, width: f64, easel: &mut Easel) {
        let (width_, foot) = (width as f32, self.scene.foot(self.layer) as f32);
        let peaks: Vec<_> = self.repeated(seed, width, easel).collect();
        let peaks = || peaks.iter().filter(|(k, _)| k.rem_euclid(2.) == 0.);
        easel.shape(self.shade(0x140a28, 0.17), |pen| {
            for (_, left) in peaks() {
                let at = |part: f32| left + part * width_;
                let (x, y) = (at(0.), self.at(at(0.)));
                let down = |part: f32| y + (foot - y) * part;
                pen.start(x, y);
                for x in (1..=10).map(|i| at(0.1 * i as f32)) {
                    pen.line(x, self.at(x));
                }
                pen.line(at(0.8), 1.);
                pen.line(at(-0.25), 1.);
                pen.line(at(0.12), down(0.55));
                pen.line(at(-0.06), down(0.32));
            }
        });
        easel.shape(self.shade(0xfffcf6, 0.62), |pen| {
            for (_, left) in peaks() {
                let at = |part: f32| left + part * width_;
                let side = |part: f32| self.at(at(part));
                pen.start(at(0.), side(0.) - 0.002);
                for part in [0.12, 0.24, 0.34] {
                    pen.line(at(part), side(part) - 0.001);
                }
                pen.line(at(0.2), side(0.34) - 0.012);
                pen.line(at(0.1), side(0.34) + 0.012);
                pen.line(at(-0.02), side(0.3) - 0.01);
                pen.line(at(-0.14), side(-0.3) + 0.01);
                for part in [-0.32, -0.22, -0.11] {
                    pen.line(at(part), side(part) - 0.001);
                }
            }
        });
    }

    fn water(&self, time: f64, easel: &mut Easel) {
        const GLINTS: usize = 26;
        let (top, bottom) = (FOOT[0] as f32 + 0.004, self.scene.foot(ROAD) as f32 - 0.05);
        let sun = self.scene.sun();
        for k in 0..GLINTS {
            let near = (k as f32 + 0.5) / GLINTS as f32;
            let i = k as f64;
            let drift = time * 0.006 * (hash(4., i) - 0.5);
            let x = (hash(31. + self.layer as f64, i) * 1.3 + drift).rem_euclid(1.2) - 0.1;
            let (x, y) = (x as f32 * easel.width, top + (bottom - top) * near);
            let long = (0.03 + 0.09 * hash(41., i) as f32) * (0.6 + near) * easel.width;
            let middle = x + long / 2.;
            if y < self.at(middle) {
                continue;
            }
            let light = 0.35 + 0.25 * (time * 1.2 + i).sin() as f32;
            // Under the sun the water shines with it.
            let aside = (middle - sun.x * easel.width).abs() / (0.12 + 0.2 * near);
            let shine = (1. - aside).max(0.);
            let colour = blend(self.shade(0xfff6e2, 0.2), sun.halo, 0.8 * shine);
            let colour = colour.opacity((light + 0.4 * shine).min(1.) * self.share);
            easel.bar(x, y, long, easel.pixels(1.6), colour);
        }
    }

    /// `often` is which part of them there is.
    fn firs(&self, height: f32, often: f64, easel: &mut Easel) {
        let seed = 17. + self.layer as f64;
        let trees: Vec<_> = self
            .scattered(seed, f64::from(height) * 0.55, easel)
            .filter(|(k, _)| hash(3., *k) < often)
            .collect();
        easel.shape(self.shade(0x080e1e, 0.12), |pen| {
            for (k, x) in trees {
                let tall = height * (0.6 + 0.7 * hash(19., k) as f32);
                let foot = self.at(x) + 0.1 * tall;
                for storey in (0..4).map(|storey| 0.21 * storey as f32) {
                    let (y, half) = (foot - tall * storey, 0.21 * tall * (1. - storey));
                    pen.start(x - half, y);
                    pen.line(x, y - 0.38 * tall);
                    pen.line(x + half, y);
                    pen.line(x - half, y);
                }
            }
        });
    }

    fn palms(&self, time: f64, easel: &mut Easel) {
        let palms: Vec<_> = self.scattered(61., 1.7, easel).collect();
        let colour = self.shade(0x18281e, 0.7);
        // A place with one palm looks forgotten, two are an oasis.
        let palms = palms.iter().flat_map(|(k, x)| {
            let lean = if hash(62., *k) < 0.5 { -1. } else { 1. };
            [
                (*k, *x, 0.05, lean),
                (k + 0.5, x - 0.016 * lean, 0.036, -lean),
            ]
        });
        for (k, x, size, lean) in palms {
            let foot = self.at(x) + 0.003;
            let (top, crown) = (foot - size, x + 0.28 * size * lean);
            easel.stroke(0.075 * size, colour, |pen| {
                pen.start(x, foot);
                pen.curve([x + 0.1 * size * lean, foot - 0.6 * size], [crown, top]);
            });
            easel.shape(colour, |pen| {
                for leaf in 0..7 {
                    let sway = 0.05 * (time * 0.7 + f64::from(leaf) + k).sin() as f32;
                    let angle = -3.05 + 0.49 * leaf as f32 + sway;
                    let (sin, cos) = angle.sin_cos();
                    let tip = [
                        crown + 0.66 * size * cos,
                        top + size * (0.22 * sin + 0.2 * cos.abs() + 0.02),
                    ];
                    let over = [crown + 0.42 * size * cos, top + size * (0.62 * sin - 0.02)];
                    let under = [crown + 0.36 * size * cos, top + size * (0.36 * sin + 0.02)];
                    pen.start(crown, top);
                    pen.curve(over, tip);
                    pen.curve(under, [crown, top]);
                }
            });
        }
    }

    fn boats(&self, time: f64, easel: &mut Easel) {
        let boats: Vec<_> = self.scattered(71., 1.1, easel).collect();
        for (k, x) in boats {
            let luck = hash(71., k);
            let size = 0.03;
            let x = x + 0.025 * (time * 0.05 + luck).sin() as f32;
            let y = self.at(x) - 0.012 + 0.002 * (time * 0.9 + luck * 9.).sin() as f32;
            let sail = |pen: &mut super::easel::Pen, side: f32, tall: f32, wide: f32| {
                let mast = x + 0.04 * size * side;
                pen.start(mast, y - tall * size);
                pen.curve(
                    [mast + 0.95 * wide * size * side, y - 0.45 * tall * size],
                    [mast + 0.85 * wide * size * side, y - 0.2 * size],
                );
                pen.line(mast, y - 0.2 * size);
            };
            easel.shape(self.painted(0xfffaf0), |pen| sail(pen, 1., 1.55, 1.));
            easel.shape(self.painted(0xf2dfc4), |pen| sail(pen, -1., 1.2, 0.6));
            easel.shape(self.painted(0xc5402f), |pen| {
                pen.start(x - 0.7 * size, y - 0.1 * size);
                pen.line(x + 0.95 * size, y - 0.1 * size);
                pen.curve(
                    [x + 0.75 * size, y + 0.22 * size],
                    [x + 0.45 * size, y + 0.22 * size],
                );
                pen.line(x - 0.35 * size, y + 0.22 * size);
                pen.curve(
                    [x - 0.6 * size, y + 0.16 * size],
                    [x - 0.7 * size, y - 0.1 * size],
                );
            });
        }
    }

    fn yurts(&self, time: f64, easel: &mut Easel) {
        let yurts: Vec<_> = self.scattered(51., 0.42, easel).collect();
        let dark = self.scene.stars();
        for (k, x) in yurts {
            let luck = hash(51., k);
            let size = 0.026 + 0.01 * luck as f32;
            let y = self.at(x) + 0.1 * size;
            let at = |dx: f32, dy: f32| [x + dx * size, y - dy * size];
            self.smoke(at(0., 1.3), size, time * 0.12 + luck, easel);
            easel.shape(self.painted(0xfff4e2), |pen| {
                let [left, foot] = at(-1., 0.);
                pen.start(left, foot);
                pen.line(at(-0.95, 0.)[0], at(0., 0.62)[1]);
                pen.curve(at(-0.4, 1.2), at(0., 1.25));
                pen.curve(at(0.4, 1.2), at(0.95, 0.62));
                pen.line(at(1., 0.)[0], foot);
            });
            // The shadow on the side away from the sun.
            easel.shape(self.painted(0x3a2848).opacity(0.16 * self.share), |pen| {
                let [middle, top] = at(0.25, 1.2);
                pen.start(middle, top);
                pen.curve(at(0.6, 1.05), at(0.95, 0.62));
                pen.line(at(1., 0.)[0], y);
                pen.line(at(0.4, 0.)[0], y);
                pen.curve(at(0.55, 0.6), [middle, top]);
            });
            let red = self.painted(0xc5402f);
            let [left, top] = at(-0.96, 0.7);
            easel.bar(left, top, 1.92 * size, 0.12 * size, red);
            // In the dark somebody is at home.
            let [left, top] = at(-0.18, 0.5);
            let home = Hsla::from(rgb(0xffb14d)).opacity(self.share);
            if dark > 0.1 {
                let light = home.opacity(0.5 * dark);
                easel.glow(x, y - 0.25 * size, 0.2 * size, &[(4., light)]);
            }
            easel.bar(left, top, 0.36 * size, 0.5 * size, blend(red, home, dark));
        }
    }

    fn smoke(&self, from: [f32; 2], size: f32, time: f64, easel: &mut Easel) {
        for puff in 0..4 {
            let gone = (time + f64::from(puff) / 4.).rem_euclid(1.) as f32;
            let side = 0.3 * (gone * 5. + from[0] * 40.).sin() + 0.8 * gone;
            let colour = self
                .painted(0xfffaf0)
                .opacity(0.3 * (1. - gone) * self.share);
            let (x, y) = (from[0] + side * size, from[1] - 2.4 * gone * size);
            easel.dot(x, y, (0.12 + 0.28 * gone) * size, colour);
        }
    }
}
