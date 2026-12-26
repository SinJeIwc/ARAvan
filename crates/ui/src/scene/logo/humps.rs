//! Nothing but two humps and a look.

use super::sketch::Sketch;
use super::{SQUARE, ease};
use crate::scene::badge::Mood;

const COAT: u32 = 0xffb21a;
const GROUND: u32 = 0x1d1440;

const BODY: &str = "M70 530V300C70 178 118 108 178 108C220 108 244 140 256 184\
    C268 140 292 108 334 108C394 108 442 178 442 300V530Z";
const EYES: [&str; 2] = [
    "M146 282H226C226 318 210 338 186 338C162 338 146 318 146 282Z",
    "M286 282H366C366 318 350 338 326 338C302 338 286 318 286 282Z",
];
const MOUTH: &str = "M256 376V398M208 408C222 426 246 422 256 400C266 422 290 426 304 408";

pub fn draw(mood: &Mood, small: bool, sketch: &mut Sketch) {
    // One hump goes up when the other goes down.
    let humps = |[x, y]: [f32; 2]| {
        let up = ease(y, 300., 110.);
        let side = ease(x, 200., 312.) * 2. - 1.;
        [x + 7. * mood.lag * up, y + 11. * mood.sway * side * up]
    };
    let mouth = |[x, y]: [f32; 2]| {
        let [dx, dy] = mood.chew;
        [x + 10. * dx, y + 6. * dy]
    };
    sketch.fill(GROUND, SQUARE, |spot| spot);
    sketch.cut(COAT, BODY, humps);
    let open = 1. - 0.85 * mood.blink;
    let lid = |[x, y]: [f32; 2]| [x, 282. + (y - 282.) * open];
    for (eye, x) in EYES.into_iter().zip([204., 344.]) {
        sketch.fill(GROUND, eye, lid);
        // It looks around without turning its head.
        let light = if small { 17. } else { 13. };
        let x = x - 9. + 11. * mood.lag;
        sketch.oval(COAT, [x, 301.], [light, light], lid);
    }
    sketch.line(if small { 22. } else { 13. }, GROUND, MOUTH, mouth);
}
