//! A speech bubble with two humps; its tail is the leg.

use super::sketch::Sketch;
use super::{SQUARE, ease, turn};
use crate::scene::badge::Mood;

const COAT: u32 = 0xfff3dc;
const GROUND: u32 = 0xff5a2c;

const BODY: &str = "M88 298C88 260 98 234 111 212C125 188 142 174 163 174C190 174 202 202 213 222\
    C224 202 236 174 262 174C292 174 305 206 315 236C321 254 328 264 340 264\
    C355 264 359 248 359 226L359 168C359 137 379 118 406 118L424 118C452 118 470 135 470 158\
    C470 182 453 196 431 196L428 196C423 196 421 199 421 204L421 262C421 334 388 378 330 378\
    L200 378L146 430C136 439 119 432 119 417L119 370C99 353 88 330 88 298Z";
const EAR: &str = "M371 130C364 112 366 99 373 92C387 97 397 108 399 124Z";

pub fn draw(mood: &Mood, small: bool, sketch: &mut Sketch) {
    let place = |spot| {
        // It holds on to what it stands on and nods with a long neck.
        let head = turn(spot, [380., 290.], 0.09 * mood.sway);
        let neck = ease(spot[0], 330., 372.) * ease(spot[1], 300., 230.);
        let [x, y] = [0, 1].map(|i| spot[i] + (head[i] - spot[i]) * neck);
        let up = ease(y, 380., 170.);
        [
            x - 21. + 5. * mood.lag * up,
            y - 12. + 6. * mood.bob * up * (1. - neck),
        ]
    };
    // Its lip hangs a little when it chews.
    let lip = |[x, y]: [f32; 2]| {
        let loose = ease(x, 425., 460.) * ease(y, 150., 185.);
        let [dx, dy] = mood.chew;
        place([x + 7. * dx * loose, y + 14. * dy * loose])
    };
    let ear = |spot| {
        place(turn(
            spot,
            [385., 126.],
            0.45 * (mood.ears[0] + mood.ears[1]),
        ))
    };
    sketch.fill(GROUND, SQUARE, |spot| spot);
    sketch.fill(COAT, BODY, lip);
    sketch.fill(COAT, EAR, ear);
    let eye = if small { 15. } else { 10. };
    let open = 1. - 0.85 * mood.blink;
    sketch.oval(GROUND, [414., 151.], [eye, eye * open], place);
}
