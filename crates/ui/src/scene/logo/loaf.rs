//! Lies like a loaf of bread and sleeps.

use super::sketch::Sketch;
use super::{SQUARE, ease, turn};
use crate::scene::badge::Mood;

const HEAD: u32 = 0xffe2b3;
const GROUND: u32 = 0x1f6f8b;
const BODY: u32 = 0xe59a55;

const LOAF: &str = "M44 388C44 300 62 176 104 122C130 88 172 92 196 126C214 152 226 178 236 206\
    H276C286 178 298 152 316 126C340 92 382 88 408 122C450 176 468 300 468 388\
    C468 424 446 440 408 440H104C66 440 44 424 44 388Z";
const FACE: &str = "M256 118C286 118 310 134 320 160C340 146 366 144 384 156\
    C378 180 356 194 330 192C338 212 336 230 328 246C348 268 362 300 362 334\
    C362 390 316 422 256 422C196 422 150 390 150 334C150 300 164 268 184 246\
    C176 230 174 212 182 192C156 194 134 180 128 156C146 144 172 146 192 160\
    C202 134 226 118 256 118Z";
const EYES: &str = "M196 214C204 226 222 226 230 214M282 214C290 226 308 226 316 214";
const NOSTRILS: &str = "M224 300L232 310M288 300L280 310";
const MOUTH: &str = "M256 322V344M206 352C222 374 246 368 256 346C266 368 290 374 306 352";

pub fn draw(mood: &Mood, small: bool, sketch: &mut Sketch) {
    // Asleep one only breathes.
    let body = |[x, y]: [f32; 2]| [x, y + 12. * mood.bob * ease(y, 430., 110.)];
    let head = |[x, y]: [f32; 2]| [36. + 0.86 * x, 76. + 0.86 * y + 7. * mood.bob];
    let ears = |[x, y]: [f32; 2]| {
        let ear = usize::from(x < 256.);
        let far = ease((x - 256.).abs(), 64., 96.) * ease(y, 200., 180.);
        let root = if x < 256. { [190., 176.] } else { [322., 176.] };
        head(turn([x, y], root, 0.5 * mood.ears[ear] * far))
    };
    let mouth = |[x, y]: [f32; 2]| {
        let [dx, dy] = mood.chew;
        head([x + 9. * dx, y + 7. * dy])
    };
    sketch.fill(GROUND, SQUARE, |spot| spot);
    sketch.fill(BODY, LOAF, body);
    sketch.fill(HEAD, FACE, ears);
    sketch.line(0.86 * 16., GROUND, FACE, ears);
    let line = 0.86 * if small { 22. } else { 13. };
    sketch.line(line, GROUND, EYES, head);
    if !small {
        sketch.line(line, GROUND, NOSTRILS, head);
    }
    sketch.line(line, GROUND, MOUTH, mouth);
}
