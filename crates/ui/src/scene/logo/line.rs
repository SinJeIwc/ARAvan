//! As if drawn without lifting the hand.

use super::sketch::Sketch;
use super::{SQUARE, ease};
use crate::scene::badge::Mood;

const LINE: u32 = 0xfff3dc;
const GROUND: u32 = 0x0f7a5f;

const CAMEL: &str = "M100 408V292C100 224 118 174 152 174C190 174 188 232 212 232\
    C236 232 234 174 272 174C312 174 306 274 340 274C370 274 366 236 366 196V166\
    C366 138 384 124 420 130";
const BELLY: &str = "M322 408V338H104";

pub fn draw(mood: &Mood, _: bool, sketch: &mut Sketch) {
    let place = |[x, y]: [f32; 2]| {
        let up = ease(y, 400., 170.);
        let head = ease(x, 330., 400.);
        [
            x + 9. * mood.sway * up,
            y + 8. * mood.bob * up + (9. * mood.lag + 12. * mood.chew[1]) * head * up,
        ]
    };
    sketch.fill(GROUND, SQUARE, |spot| spot);
    for part in [CAMEL, BELLY] {
        sketch.line(42., LINE, part, place);
    }
}
