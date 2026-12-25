//! One camel, drawn on a sheet of 373 by 373 where its feet are at 275, 452.

use std::f32::consts::{FRAC_PI_2, PI};

use gpui_kit::{Hsla, rgb};

use super::easel::{Easel, Pen};

const SHEET: f32 = 373.;
const FEET: [f32; 2] = [275., 452.];
const INK: u32 = 0x1c1230;

/// Measures are in heights of the window.
pub(super) struct Pose {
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
}

struct Sheet<'a> {
    pose: &'a Pose,
    scale: f32,
    /// The body goes up and down with the steps.
    bob: f32,
}

impl Sheet<'_> {
    fn at(&self, x: f32, y: f32) -> [f32; 2] {
        let (sin, cos) = self.pose.tilt.sin_cos();
        let x = (x - FEET[0]) * self.scale * self.pose.facing;
        let y = (y + self.bob - FEET[1]) * self.scale;
        [
            self.pose.x + x * cos - y * sin,
            self.pose.y + x * sin + y * cos,
        ]
    }

    fn start(&self, pen: &mut Pen, x: f32, y: f32) {
        let [x, y] = self.at(x, y);
        pen.start(x, y);
    }

    fn line(&self, pen: &mut Pen, x: f32, y: f32) {
        let [x, y] = self.at(x, y);
        pen.line(x, y);
    }

    fn curves(&self, pen: &mut Pen, curves: &[[f32; 6]]) {
        for &[ax, ay, bx, by, x, y] in curves {
            pen.cubic(self.at(ax, ay), self.at(bx, by), self.at(x, y));
        }
    }
}

pub(super) fn camel(pose: &Pose, easel: &mut Easel) {
    let scale = pose.width / SHEET;
    let legs = Sheet {
        pose,
        scale,
        bob: 0.,
    };
    let lifts = if pose.step == 0. { 0. } else { 18. };
    easel.stroke(31. * scale, pose.body, |pen| {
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
    });
    let sheet = Sheet {
        pose,
        scale,
        bob: 5. * (2. * pose.step).sin(),
    };
    easel.shape(pose.body, |pen| {
        sheet.start(pen, 92., 298.);
        sheet.curves(
            pen,
            &[
                [92., 262., 100., 238., 112., 216.],
                [125., 191., 142., 177., 163., 177.],
                [189., 177., 201., 203., 212., 222.],
                [223., 203., 235., 177., 261., 177.],
                [290., 177., 303., 208., 313., 238.],
                [319., 256., 328., 268., 341., 268.],
                [357., 268., 362., 250., 362., 226.],
            ],
        );
        sheet.line(pen, 362., 166.);
        sheet.curves(pen, &[[362., 139., 380., 122., 405., 122.]]);
        sheet.line(pen, 424., 122.);
        sheet.curves(
            pen,
            &[
                [449., 122., 465., 137., 465., 158.],
                [465., 179., 450., 192., 430., 192.],
                [421., 192., 418., 195., 418., 201.],
            ],
        );
        sheet.line(pen, 418., 262.);
        sheet.curves(pen, &[[418., 332., 387., 374., 330., 374.]]);
        sheet.line(pen, 170., 374.);
        sheet.curves(pen, &[[120., 372., 92., 340., 92., 298.]]);
    });
    easel.shape(pose.body, |pen| {
        sheet.start(pen, 372., 132.);
        sheet.curves(pen, &[[366., 116., 368., 104., 374., 98.]]);
        sheet.curves(pen, &[[386., 102., 394., 112., 396., 126.]]);
    });
    if let Some(rug) = pose.rug {
        easel.shape(rug, |pen| {
            sheet.start(pen, 170., 180.);
            sheet.curves(
                pen,
                &[
                    [196., 180., 202., 206., 212., 222.],
                    [221., 206., 230., 184., 248., 178.],
                ],
            );
            sheet.line(pen, 272., 330.);
            sheet.curves(pen, &[[240., 342., 190., 342., 156., 330.]]);
        });
    }
    let ink = Hsla::from(rgb(INK)).opacity(pose.body.a);
    if pose.blink {
        easel.stroke(8. * scale, ink, |pen| {
            sheet.start(pen, 403., 152.);
            sheet.line(pen, 425., 152.);
        });
    } else {
        let [x, y] = sheet.at(414., 150.);
        easel.dot(x, y, 11. * scale, ink);
    }
    if pose.chew > 0.02 {
        easel.stroke(9. * scale, ink, |pen| {
            sheet.start(pen, 436., 169. + 6. * pose.chew);
            sheet.line(pen, 460., 167. + 6. * pose.chew);
        });
    }
}
