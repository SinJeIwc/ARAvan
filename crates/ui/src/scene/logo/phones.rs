//! In headphones: he is in a voice room already.

use super::sketch::Sketch;
use super::{SQUARE, ease, turn};
use crate::scene::badge::Mood;

const COAT: u32 = 0xffd9a0;
const GROUND: u32 = 0x23306b;
const PHONES: u32 = 0xff5a2c;

const BODY: &str = "M92 530C96 430 112 340 136 282C122 236 134 178 180 146\
    C208 126 246 120 282 130C332 140 384 166 418 192C448 212 460 238 452 262\
    C449 273 441 281 430 284C440 296 436 312 422 320C394 336 350 340 316 338\
    C296 358 288 384 292 420C296 460 310 500 332 530Z";
const EAR: &str = "M176 150C160 130 166 104 188 94C190 106 196 110 204 110\
    C206 90 224 78 246 82C238 92 240 100 248 106C262 98 278 104 284 118L280 140Z";
const BAND: &str = "M196 236C172 180 184 128 214 96";
const CUP: &str = "M194 196H202C225.2 196 244 214.8 244 238V266C244 289.2 225.2 308 202 308H194\
    C170.8 308 152 289.2 152 266V238C152 214.8 170.8 196 194 196Z";
const PAD: &str = "M198 222C210.2 222 220 231.8 220 244V260C220 272.2 210.2 282 198 282\
    C185.8 282 176 272.2 176 260V244C176 231.8 185.8 222 198 222Z";
const ARM: &str = "M212 300C238 352 300 372 372 356";
const EYE: &str = "M284 188H346C344 210 332 222 314 222C296 222 284 208 284 188Z";
const LASHES: &str = "M344 190L364 180M340 204L358 204";
const NOSTRIL: &str = "M414 222C424 224 430 232 430 240";
const MOUTH: &str = "M428 284C396 294 366 290 344 274";

pub fn draw(mood: &Mood, small: bool, sketch: &mut Sketch) {
    // It nods to the music.
    let place = |spot: [f32; 2]| {
        let free = ease(spot[1], 470., 300.);
        let [x, y] = turn(spot, [230., 400.], 0.07 * mood.sway * free);
        [x, y + 9. * mood.bob * free]
    };
    let jaw = |[x, y]: [f32; 2]| {
        let loose = ease(x, 330., 400.) * ease(y, 270., 300.);
        let [dx, dy] = mood.chew;
        place([x + 8. * dx * loose, y + 9. * dy * loose])
    };
    let ear = |spot| {
        place(turn(
            spot,
            [230., 146.],
            0.12 * (mood.ears[0] - mood.ears[1]),
        ))
    };
    let lid = |[x, y]: [f32; 2]| place([x, 188. + (y - 188.) * (1. - 0.8 * mood.blink)]);
    let line = if small { 1.8 } else { 1. };
    sketch.fill(GROUND, SQUARE, |spot| spot);
    sketch.cut(COAT, BODY, jaw);
    sketch.fill(COAT, EAR, ear);
    sketch.line(30., PHONES, BAND, place);
    sketch.fill(PHONES, CUP, place);
    sketch.fill(GROUND, PAD, place);
    sketch.line(15. * line, PHONES, ARM, place);
    sketch.oval(PHONES, [386., 350.], [22., 16.], place);
    sketch.fill(GROUND, EYE, lid);
    if !small {
        sketch.line(8., GROUND, LASHES, place);
        sketch.line(11., GROUND, NOSTRIL, place);
    }
    sketch.line(11. * line, GROUND, MOUTH, jaw);
}
