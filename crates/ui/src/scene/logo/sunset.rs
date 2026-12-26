//! A piece of the landscape behind the window.

use super::sketch::Sketch;
use super::{SQUARE, turn};
use crate::scene::badge::Mood;

const CAMEL: u32 = 0x2b1033;
const SKY: u32 = 0xff7a3a;
const SUN: u32 = 0xffd77a;
const FAR: u32 = 0xd8432a;
const NEAR: u32 = 0x8f2436;

const FAR_SAND: &str = "M-10 356C80 300 150 312 230 344C320 380 420 340 530 300V530H-10Z";
const NEAR_SAND: &str = "M-10 420C90 376 190 384 290 410C380 434 450 420 530 396V530H-10Z";
/// Where it grows from, and whether it steps with the first one.
const LEGS: [(&str, [f32; 2], f32); 4] = [
    ("M150 330L140 448", [150., 330.], 1.),
    ("M196 340L206 446", [196., 340.], -1.),
    ("M306 340L296 446", [306., 340.], -1.),
    ("M352 330L366 446", [352., 330.], 1.),
];
const BODY: &str = "M92 288C92 254 100 232 112 212C125 189 142 175 163 175C189 175 201 203 212 222\
    C223 203 235 175 261 175C290 175 303 208 313 238C319 256 328 266 341 266\
    C357 266 362 250 362 226L362 166C362 139 380 122 405 122L424 122C449 122 467 137 467 158\
    C467 179 450 192 430 192C421 192 418 195 418 201L418 262C418 330 388 358 330 358L170 358\
    C120 356 92 330 92 288Z";
const EAR: &str = "M372 132C366 116 368 104 374 96C386 100 395 112 397 126Z";
const TAIL: &str = "M96 268C78 280 72 306 76 336C84 334 90 326 92 314Z";

pub fn draw(mood: &Mood, _: bool, sketch: &mut Sketch) {
    let place = |[x, y]: [f32; 2]| [24. + 0.86 * x, 12. + 0.86 * y];
    let body = |[x, y]: [f32; 2]| place([x, y + 7. * mood.bob]);
    let tail = |spot| body(turn(spot, [94., 272.], 0.3 * mood.lag));
    let ear = |spot| {
        let angle = 0.4 * (mood.ears[0] + mood.ears[1]);
        body(turn(spot, [385., 128.], angle))
    };
    sketch.fill(SKY, SQUARE, |spot| spot);
    sketch.oval(SUN, [256., 236.], [150., 150.], |spot| spot);
    sketch.cut(FAR, FAR_SAND, |spot| spot);
    sketch.cut(NEAR, NEAR_SAND, |spot| spot);
    for (leg, hip, side) in LEGS {
        let step = |spot| place(turn(spot, hip, 0.16 * side * mood.sway));
        sketch.line(0.86 * 25., CAMEL, leg, step);
    }
    sketch.fill(CAMEL, BODY, body);
    sketch.fill(CAMEL, EAR, ear);
    sketch.fill(CAMEL, TAIL, tail);
}
