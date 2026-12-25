//! The camel that has seen everything and is surprised at nothing. The sheet
//! is 512 by 512; `docs/design/logo` has the original and the other ideas.

use gpui_kit::{Hsla, rgb};

use super::badge::Mood;
use super::easel::Easel;
use super::outline::{Spot, trace};

const SHEET: f32 = 512.;
const COAT: u32 = 0xffe2b3;
const INK: u32 = 0x5a2136;

const SQUARE: &str = "M256 0C76 0 0 76 0 256C0 436 76 512 256 512C436 512 512 436 512 256\
    C512 76 436 0 256 0Z";

/// The right half has a mirrored twin.
struct Drawing {
    crest: &'static str,
    half: &'static str,
    eye: &'static str,
    /// Where the eyelid is.
    lid: f32,
    lashes: &'static str,
    nostril: &'static str,
    mouth: &'static str,
    line: f32,
    /// How large the head is on the sheet, and how much lower it sits.
    size: f32,
    lower: f32,
    /// How far it goes when it shifts from foot to foot.
    reach: f32,
}

const LARGE: Drawing = Drawing {
    crest: "M212 104C196 84 200 60 222 50C222 64 230 70 238 72C240 52 256 40 278 42\
        C270 52 272 62 280 68C294 60 310 66 316 80C302 80 298 90 302 104Z",
    half: "M250 82C278 82 300 90 314 106C322 115 326 125 328 136C350 116 382 110 408 120\
        C402 152 372 172 336 170C358 182 368 200 366 220C364 238 354 249 340 253\
        C339 270 345 285 356 300C376 326 386 350 380 380C370 428 316 450 250 450Z",
    eye: "M280 200H352C352 226 338 240 317 240C296 240 280 224 280 200Z",
    lid: 200.,
    lashes: "M352 200L378 192M350 213L374 215",
    nostril: "M286 312C296 316 304 326 306 338",
    mouth: "M256 336V366M186 382C206 408 242 402 256 368C270 402 306 408 326 376",
    line: 14.,
    size: 1.,
    lower: 0.,
    reach: 1.,
};

/// Fine lines would only blur on something as small as a letter.
const SMALL: Drawing = Drawing {
    crest: "M214 104C196 78 208 48 240 50C262 34 300 44 306 76C312 88 306 100 300 104Z",
    half: "M250 82C278 82 300 90 314 106C322 115 326 125 328 136C350 112 388 104 416 118\
        C410 156 376 176 338 172C358 184 368 200 366 220C364 238 354 249 340 253\
        C339 270 345 285 356 300C376 326 386 350 380 380C370 428 316 450 250 450Z",
    eye: "M274 196H356C356 230 340 246 315 246C290 246 274 230 274 196Z",
    lid: 196.,
    lashes: "",
    nostril: "",
    mouth: "M256 330V368M182 378C204 410 242 404 256 370C270 404 308 410 330 378",
    line: 24.,
    size: 1.12,
    lower: 10.,
    reach: 1.8,
};

/// Turns around a point.
fn turn([x, y]: Spot, [cx, cy]: Spot, angle: f32) -> Spot {
    let (sin, cos) = angle.sin_cos();
    let (x, y) = (x - cx, y - cy);
    [cx + x * cos - y * sin, cy + x * sin + y * cos]
}

/// It fills the easel, which is as wide as it is high.
pub(super) fn paint(mood: &Mood, small: bool, easel: &mut Easel) {
    let head = if small { &SMALL } else { &LARGE };
    let (coat, ink) = (Hsla::from(rgb(COAT)), Hsla::from(rgb(INK)));
    easel.shape(ink, |pen| {
        trace(SQUARE, pen, |[x, y]| [x / SHEET, y / SHEET]);
    });

    let place = |spot: Spot| {
        let [x, y] = turn(spot, [256., 470.], 0.05 * head.reach * mood.sway);
        let x = x + 9. * head.reach * mood.sway;
        let y = y + 8. * head.reach * mood.bob;
        [
            0.5 + (x - 256.) * head.size / SHEET,
            0.5 + ((y - 248.) * head.size - 8. + head.lower) / SHEET,
        ]
    };
    // Camels chew sideways.
    let jaw = |[x, y]: Spot| {
        let loose = ((y - 290.) / 90.).clamp(0., 1.);
        let [dx, dy] = mood.chew;
        [x + 20. * dx * loose, y + 12. * dy * loose]
    };
    let mirror = |[x, y]: Spot, left: bool| if left { [SHEET - x, y] } else { [x, y] };

    easel.shape(coat, |pen| {
        let lags = |spot| turn(spot, [256., 104.], -0.16 * mood.lag);
        trace(head.crest, pen, |spot| place(lags(spot)));
    });
    for left in [false, true] {
        let ear = |spot: Spot| match spot[0] >= 350. && spot[1] <= 178. {
            true => turn(spot, [332., 152.], 0.5 * mood.ears[usize::from(left)]),
            false => spot,
        };
        let side = |spot| place(jaw(mirror(spot, left)));
        easel.shape(coat, |pen| {
            trace(head.half, pen, |spot| side(ear(spot)));
        });
        easel.shape(ink, |pen| {
            let open = 1. - 0.8 * mood.blink;
            trace(head.eye, pen, |[x, y]| {
                side([x, head.lid + (y - head.lid) * open])
            });
        });
        for (outline, colour, line) in [(head.lashes, coat, 9.), (head.nostril, ink, 13.)] {
            easel.stroke(line / SHEET, colour, |pen| trace(outline, pen, side));
        }
    }
    easel.stroke(head.line / SHEET, ink, |pen| {
        trace(head.mouth, pen, |spot| place(jaw(spot)));
    });
}
