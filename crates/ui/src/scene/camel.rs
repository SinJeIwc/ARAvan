//! One camel, drawn on a sheet of 373 by 373 where its feet are at 275, 452.

use std::f32::consts::{FRAC_PI_2, PI};

use gpui_kit::{Hsla, rgb};

use super::easel::{Easel, Pen};
use super::outline::{Spot, trace};

const SHEET: f32 = 373.;
const FEET: [f32; 2] = [275., 452.];
const INK: u32 = 0x1c1230;

const BODY: &str = "M92 298C92 262 100 238 112 216C125 191 142 177 163 177C189 177 201 203 212 222\
    C223 203 235 177 261 177C290 177 303 208 313 238C319 256 328 268 341 268\
    C357 268 362 250 362 226V166C362 139 380 122 405 122H424C449 122 465 137 465 158\
    C465 179 450 192 430 192C421 192 418 195 418 201V262C418 332 387 374 330 374H170\
    C120 372 92 340 92 298Z";
const EAR: &str = "M372 132C366 116 368 104 374 98C386 102 394 112 396 126Z";
const RUG: &str = "M170 180C196 180 202 206 212 222C221 206 230 184 248 178L272 330\
    C240 342 190 342 156 330Z";

/// A box on its hump and the ribbon around it.
const LOAD: &str = "M166 64H262C271 64 278 71 278 80V166C278 175 271 182 262 182H166\
    C157 182 150 175 150 166V80C150 71 157 64 166 64Z";
const RIBBON: &str = "M204 64H224V182H204Z";

/// Measures are in heights of the window.
pub(crate) struct Pose {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    /// How far it is in its step, in radians. Zero is standing.
    pub step: f32,
    /// The slope of the ground, in radians.
    pub tilt: f32,
    /// 1 looks to the right and -1 to the left.
    pub facing: f32,
    /// How open the mouth is, from 0 to 1.
    pub chew: f32,
    pub blink: bool,
    pub body: Hsla,
    pub rug: Option<Hsla>,
    /// Somebody's file.
    pub load: bool,
}

struct Sheet<'a> {
    pose: &'a Pose,
    scale: f32,
    /// The body goes up and down with the steps.
    bob: f32,
}

impl Sheet<'_> {
    fn at(&self, [x, y]: Spot) -> Spot {
        let (sin, cos) = self.pose.tilt.sin_cos();
        let x = (x - FEET[0]) * self.scale * self.pose.facing;
        let y = (y + self.bob - FEET[1]) * self.scale;
        [
            self.pose.x + x * cos - y * sin,
            self.pose.y + x * sin + y * cos,
        ]
    }

    fn start(&self, pen: &mut Pen, x: f32, y: f32) {
        let [x, y] = self.at([x, y]);
        pen.start(x, y);
    }

    fn line(&self, pen: &mut Pen, x: f32, y: f32) {
        let [x, y] = self.at([x, y]);
        pen.line(x, y);
    }
}

pub(super) fn camel(pose: &Pose, easel: &mut Easel) {
    camels(std::slice::from_ref(pose), easel);
}

/// Several of one herd: they have the coat and the rug of the first one. Every
/// path costs, so all of them together are drawn with as few as one.
pub(crate) fn camels(herd: &[Pose], easel: &mut Easel) {
    let Some(&Pose {
        body, rug, width, ..
    }) = herd.first()
    else {
        return;
    };
    let scale = width / SHEET;
    let sheets = herd.iter().map(|pose| Sheet {
        pose,
        scale,
        bob: 5. * (2. * pose.step).sin(),
    });
    let sheets: Vec<_> = sheets.collect();
    easel.stroke(31. * scale, body, |pen| {
        for pose in herd {
            let bob = 0.;
            let legs = Sheet { pose, scale, bob };
            let lifts = if pose.step == 0. { 0. } else { 18. };
            for (x, phase) in [
                (142., 0.),
                (184., PI),
                (316., FRAC_PI_2),
                (356., 3. * FRAC_PI_2),
            ] {
                let (sin, cos) = (pose.step + phase).sin_cos();
                legs.start(pen, x, 340.);
                legs.line(pen, x + 12. * sin, 390.);
                legs.line(pen, x + 30. * sin, 438. - lifts * cos.max(0.));
            }
        }
    });
    let mut wear = |outline: &'static str, colour, on: fn(&Pose) -> bool| {
        let sheets = sheets.iter().filter(|sheet| on(sheet.pose));
        easel.shape(colour, |pen| {
            sheets.for_each(|sheet| trace(outline, pen, |spot| sheet.at(spot)));
        });
    };
    wear(BODY, body, |_| true);
    wear(EAR, body, |_| true);
    if let Some(rug) = rug {
        wear(RUG, rug, |_| true);
    }
    wear(LOAD, rgb(0xe9a24b).into(), |pose| pose.load);
    wear(RIBBON, rgb(0xfff4df).into(), |pose| pose.load);
    let ink = Hsla::from(rgb(INK)).opacity(body.a);
    for sheet in &sheets {
        if sheet.pose.blink {
            easel.stroke(8. * scale, ink, |pen| {
                sheet.start(pen, 403., 152.);
                sheet.line(pen, 425., 152.);
            });
        } else {
            let [x, y] = sheet.at([414., 150.]);
            easel.dot(x, y, 11. * scale, ink);
        }
        let chew = sheet.pose.chew;
        if chew > 0.02 {
            easel.stroke(9. * scale, ink, |pen| {
                sheet.start(pen, 436., 169. + 6. * chew);
                sheet.line(pen, 460., 167. + 6. * chew);
            });
        }
    }
}
