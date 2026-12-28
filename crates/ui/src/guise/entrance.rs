//! What is seen when a friend enters a voice room. Every spark is counted
//! anew from the time and its number, so nothing is kept between frames.

use std::f32::consts::{PI, TAU};

use gpui_kit::{Bounds, ContentMask, Hsla, Pixels, Window, px, rgb, size, white};

use super::Entrance;
use crate::scene::{Easel, Pose, camels, chance};

/// Everything is over by then, in seconds.
pub const LENGTH: f32 = 2.6;

/// A friend enters something so large, in points.
#[derive(Clone, Copy)]
struct Room {
    width: f32,
    height: f32,
}

struct Spark {
    at: [f32; 2],
    radius: f32,
    colour: Hsla,
    /// Where it was a moment ago, if it leaves a trail.
    trail: Option<[f32; 2]>,
}

/// Something that was thrown.
struct Throw {
    from: [f32; 2],
    speed: [f32; 2],
    falls: f32,
    drag: f32,
}

impl Throw {
    fn at(&self, time: f32) -> ([f32; 2], [f32; 2]) {
        let slowed = (-self.drag * time).exp();
        let along = |from: f32, speed: f32, pull: f32| {
            let last = pull / self.drag;
            let speed = speed - last;
            let place = from + speed * (1. - slowed) / self.drag + last * time;
            (place, speed * slowed + last)
        };
        let (x, across) = along(self.from[0], self.speed[0], 0.);
        let (y, down) = along(self.from[1], self.speed[1], self.falls);
        ([x, y], [across, down])
    }
}

/// Accidental numbers of one spark.
struct Dice {
    seed: u16,
    spark: usize,
}

impl Dice {
    fn throw(&self, n: usize) -> f32 {
        chance(self.seed, self.spark * 8 + n)
    }

    fn between(&self, n: usize, from: f32, to: f32) -> f32 {
        from + (to - from) * self.throw(n)
    }
}

fn dice(seed: u16, count: usize) -> impl Iterator<Item = Dice> {
    (0..count).map(move |spark| Dice { seed, spark })
}

/// A ball of sparks that flies apart.
fn burst(
    from: [f32; 2],
    (count, speed): (usize, f32),
    colours: [Hsla; 2],
    seed: u16,
    time: f32,
) -> Vec<Spark> {
    let sparks = dice(seed, count).filter_map(|dice| {
        let age = time / dice.between(0, 0.9, 1.4);
        if !(0. ..1.).contains(&age) {
            return None;
        }
        let angle = dice.spark as f32 / count as f32 * TAU + dice.between(1, 0., 0.2);
        let speed = speed * dice.between(2, 0.55, 1.05);
        let throw = Throw {
            from,
            speed: [angle.cos() * speed, angle.sin() * speed],
            falls: 90.,
            drag: 1.9,
        };
        let (at, speed) = throw.at(time);
        Some(Spark {
            at,
            radius: dice.between(3, 0.8, 1.8),
            colour: colours[dice.spark % 2].opacity(((1. - age) * 2.2).min(1.)),
            trail: Some([at[0] - speed[0] * 0.05, at[1] - speed[1] * 0.05]),
        })
    });
    sparks.collect()
}

fn sparks(
    entrance: Entrance,
    room: Room,
    [own, other]: [Hsla; 2],
    seed: u16,
    time: f32,
) -> Vec<Spark> {
    let Room { width, height } = room;
    match entrance {
        Entrance::Quiet | Entrance::Camel => vec![],
        Entrance::Sparks => {
            let sparks = dice(seed, 46).filter_map(|dice| {
                let time = time - dice.between(0, 0., 0.35);
                let age = time / dice.between(1, 0.9, 1.7);
                if !(0. ..1.).contains(&age) {
                    return None;
                }
                let throw = Throw {
                    from: [width * dice.between(2, 0.15, 0.85), height],
                    speed: [dice.between(3, -35., 35.), dice.between(4, -340., -120.)],
                    falls: 130.,
                    drag: 0.6,
                };
                let colour = if dice.spark % 3 == 0 { other } else { own };
                Some(Spark {
                    at: throw.at(time).0,
                    radius: dice.between(5, 1.4, 3.8) * (1. - age),
                    colour: colour.opacity(((1. - age) * 2.2).min(1.)),
                    trail: None,
                })
            });
            sparks.collect()
        }
        Entrance::Salute => {
            let gold = [own, rgb(0xffe9b0).into()];
            let silver = [other, white()];
            let balls = [
                (0.28, 0.35, 0., gold),
                (0.74, 0.26, 0.22, silver),
                (0.5, 0.55, 0.46, gold),
            ];
            let balls = balls.into_iter().zip(0..);
            let balls = balls.flat_map(|((x, y, late, colours), n)| {
                let (from, seed) = ([width * x, height * y], seed.wrapping_add(n));
                burst(from, (34, 190.), colours, seed, time - late)
            });
            balls.collect()
        }
        Entrance::Bolt => {
            let middle = [width / 2., height / 2.];
            burst(middle, (24, 230.), [white(), other], seed, time - 0.06)
        }
        Entrance::Blizzard => {
            let flakes = dice(seed, 90).filter_map(|dice| {
                let age = time / dice.between(0, 1.5, 2.);
                if !(0. ..1.).contains(&age) {
                    return None;
                }
                let far = width * dice.between(1, 0.35, 0.75) * (1. - age * age);
                let angle = dice.throw(2) * TAU + 7. * age;
                Some(Spark {
                    at: [
                        width / 2. + angle.cos() * far,
                        height / 2. + angle.sin() * far * 0.62,
                    ],
                    radius: dice.between(3, 1.2, 3.8),
                    colour: white().opacity((age * PI).sin()),
                    trail: None,
                })
            });
            flakes.collect()
        }
    }
}

/// Lightning from above the tile to its middle.
fn zigzag(room: Room, seed: u16) -> Vec<[f32; 2]> {
    let (middle, end) = (room.width / 2., room.height / 2. + 14.);
    let side = |n, far: f32| (chance(seed, n) - 0.5) * far;
    let mut way = vec![[middle + side(0, 50.), -30.]];
    for n in 1.. {
        let [x, y] = way[way.len() - 1];
        if y >= end {
            break;
        }
        let down = 10. + 13. * chance(seed, 100 + n);
        way.push([x * 0.6 + middle * 0.4 + side(n, 44.), y + down]);
    }
    way
}

fn lightning(room: Room, colour: Hsla, seed: u16, time: f32, round: f32, easel: &mut Easel) {
    for (late, seed) in [(0., seed), (0.13, seed.wrapping_add(1))] {
        let age = (time - late) / 0.32;
        if !(0. ..1.).contains(&age) {
            continue;
        }
        let left = 1. - age;
        // One flash is enough, more of them hurt the eyes.
        if late == 0. {
            let light = white().opacity(left * 0.5);
            easel.slab([0., 0.], [room.width, room.height], round, light);
        }
        for (width, colour) in [(9., colour), (3., white())] {
            easel.stroke(width, colour.opacity((left * 1.6).min(1.)), |pen| {
                let way = zigzag(room, seed);
                pen.start(way[0][0], way[0][1]);
                way[1..].iter().for_each(|[x, y]| pen.line(*x, *y));
            });
        }
    }
}

fn ride(room: Room, rug: Hsla, time: f32, easel: &mut Easel) {
    let age = time / 1.7;
    if !(0. ..1.).contains(&age) {
        return;
    }
    let x = -50. + (room.width + 100.) * age;
    let dust = Hsla::from(rgb(0xffe9c6));
    for n in 1..9 {
        let n = n as f32;
        let puff = (age * 9. + n * 0.37).fract();
        let (x, y) = (x - 26. - n * 7., room.height - 8. - puff * 12.);
        easel.dot(x, y, 2. + puff * 7., dust.opacity((1. - puff) * 0.5));
    }
    let camel = Pose {
        x,
        y: room.height - 5. - (age * 21.).sin().abs() * 8.,
        width: (room.height * 0.62).min(78.),
        step: age * 42.,
        tilt: 0.,
        facing: 1.,
        chew: 0.,
        blink: false,
        body: rgb(0xfff3dc).into(),
        rug: Some(rug),
        load: false,
    };
    camels(&[camel], easel);
}

/// `round` is how round the corners of that place are.
pub fn paint(
    entrance: Entrance,
    colours: [Hsla; 2],
    seed: u16,
    time: f32,
    (place, round): (Bounds<Pixels>, Pixels),
    window: &mut Window,
) {
    // One height of the easel is one point.
    let point = (f32::from(window.rem_size()) / 15.).max(1.);
    let room = Room {
        width: f32::from(place.size.width) / point,
        height: f32::from(place.size.height) / point,
    };
    let round = f32::from(round) / point;
    let sheet = Bounds::new(place.origin, size(px(point), px(point)));
    if entrance == Entrance::Camel {
        let mask = Some(ContentMask { bounds: place });
        return window.with_content_mask(mask, |window| {
            if let Some(mut easel) = Easel::new(sheet, window) {
                ride(room, colours[0], time, &mut easel);
            }
        });
    }
    let Some(mut easel) = Easel::new(sheet, window) else {
        return;
    };
    if entrance == Entrance::Bolt {
        lightning(room, colours[1], seed, time, round, &mut easel);
    }
    for spark in sparks(entrance, room, colours, seed, time) {
        let ([x, y], colour) = (spark.at, spark.colour);
        easel.dot(x, y, spark.radius, colour);
        let Some(end) = spark.trail else {
            continue;
        };
        for step in 1..5 {
            let back = step as f32 / 4.;
            let (x, y) = (x + (end[0] - x) * back, y + (end[1] - y) * back);
            let (radius, colour) = (1. - 0.5 * back, colour.opacity(1. - 0.7 * back));
            easel.dot(x, y, spark.radius * radius, colour);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entrance_ends() {
        let colours = [rgb(0xff0000).into(), rgb(0x0000ff).into()];
        for (width, height) in [(250., 240.), (250., 34.), (120., 90.), (0., 0.)] {
            let room = Room { width, height };
            for entrance in Entrance::ALL {
                for seed in [0, 7, u16::MAX - 2] {
                    let seen = |time| sparks(entrance, room, colours, seed, time);
                    for step in 0..60 {
                        for spark in seen(step as f32 * LENGTH / 60.) {
                            let [x, y] = spark.at;
                            assert!(x.is_finite() && y.is_finite(), "{entrance:?}");
                            assert!((0. ..=1.).contains(&spark.colour.a));
                            assert!(spark.radius >= 0.);
                        }
                    }
                    assert!(seen(LENGTH).is_empty(), "{entrance:?}");
                    let half = seen(0.5).len();
                    let still = matches!(entrance, Entrance::Quiet | Entrance::Camel);
                    assert_eq!(half == 0, still, "{entrance:?}: {half}");
                }
            }
            let way = zigzag(room, 3);
            assert!(way.len() < 60 && way.iter().flatten().all(|at| at.is_finite()));
        }
    }

    #[test]
    fn sparks_fall_back() {
        let throw = Throw {
            from: [0., 100.],
            speed: [30., -200.],
            falls: 130.,
            drag: 0.6,
        };
        assert_eq!(throw.at(0.), ([0., 100.], [30., -200.]));
        let (highest, _) = throw.at(1.);
        assert!(highest[0] > 0. && highest[1] < 10.);
        assert!(throw.at(4.).0[1] > highest[1]);
    }
}
