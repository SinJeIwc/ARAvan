//! As people drew them on rocks two thousand years ago.

use super::sketch::Sketch;
use super::{SQUARE, ease, turn};
use crate::scene::badge::Mood;

const OCHRE: u32 = 0x7c2616;
const ROCK: u32 = 0xeab676;

const LEGS: [(&str, [f32; 2], f32); 4] = [
    ("M132 292L116 414", [132., 292.], 1.),
    ("M168 300L176 414", [168., 300.], -1.),
    ("M300 300L292 414", [300., 300.], -1.),
    ("M336 288L352 414", [336., 288.], 1.),
];
const BODY: &str = "M118 268L152 236L176 158L212 236L244 238L276 152L312 238C334 262 350 250 356 214\
    L364 146L388 112L448 126L444 148L400 156C400 220 392 274 344 304C280 322 190 324 128 304Z";
const TAIL_AND_EARS: &str = "M118 270C92 276 80 300 84 330M382 116L374 88M398 112L402 86";
const SUN: &str = "M112 130C112 144.4 100.4 156 86 156C71.6 156 60 144.4 60 130\
    C60 115.6 71.6 104 86 104C108.1 104 126 121.9 126 144";

pub fn draw(mood: &Mood, _: bool, sketch: &mut Sketch) {
    // The light of a fire makes them walk.
    let body = |[x, y]: [f32; 2]| {
        let head = ease(x, 330., 380.) * ease(y, 260., 200.);
        [x, y + 5. * mood.bob + 7. * mood.lag * head]
    };
    sketch.fill(ROCK, SQUARE, |spot| spot);
    for (leg, hip, side) in LEGS {
        let step = |spot| turn(spot, hip, 0.14 * side * mood.sway);
        sketch.rough_line(28., OCHRE, leg, step);
    }
    sketch.rough_fill(OCHRE, BODY, body);
    sketch.rough_line(18., OCHRE, BODY, body);
    sketch.rough_line(15., OCHRE, TAIL_AND_EARS, body);
    let sun = |spot| turn(spot, [88., 130.], 0.25 * mood.sway);
    sketch.rough_line(13., OCHRE, SUN, sun);
}
