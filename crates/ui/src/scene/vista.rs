//! Small landscapes on the buttons that choose between them.

use gpui_kit::prelude::*;
use gpui_kit::{App, Hsla, Pixels, Window, canvas, white};

use super::easel::Easel;
use super::veil::{Veil, deep};
use super::{Hour, LAYERS, Place, Scene, paint};
use crate::look::contrast::{contrast, over};

/// How well the name of a place must be read, the way WCAG counts it.
const NAME: f32 = 4.5;
/// How high the name with its margins is, in pixels.
const NAME_HEIGHT: f32 = 30.;

/// It stands still: there may be a dozen of them.
#[derive(IntoElement)]
pub struct Vista {
    scene: Scene,
    named: bool,
    sun: bool,
}

impl Vista {
    pub fn new(place: Place, hour: Hour) -> Vista {
        Vista {
            scene: Scene::new(place, hour),
            named: false,
            sun: true,
        }
    }

    /// White letters will be written at the top.
    pub fn named(mut self) -> Vista {
        self.named = true;
        self
    }

    /// For a strip of several: there is only one sun.
    pub fn sunless(mut self) -> Vista {
        self.sun = false;
        self
    }
}

impl RenderOnce for Vista {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let Some(mut easel) = Easel::new(bounds, window) else {
                    return;
                };
                paint::sky(&self.scene, 0., &mut easel);
                if self.named {
                    let name = easel.pixels(NAME_HEIGHT).min(1.);
                    let shade = shade(&self.scene, name);
                    let (wide, end) = ([0., easel.width], (name * 1.6).min(1.));
                    easel.patch(wide, [0., name], shade, shade);
                    easel.patch(wide, [name, end], shade, shade.opacity(0.));
                }
                if self.sun {
                    let mut sun = self.scene.sun();
                    if self.named && sun.y < 0.5 {
                        // Not under the name.
                        sun.x = 0.86;
                    }
                    let veil = Veil::over(&self.scene, None);
                    paint::sun(&sun, &self.scene, &veil, &mut easel);
                }
                paint::land(&self.scene, 0..LAYERS, 0., &mut easel);
            },
        )
        .size_full()
    }
}

/// As dark as it takes to read white letters over the sky down to there.
fn shade(scene: &Scene, down: f32) -> Hsla {
    let colour = deep(scene.sky()[0]);
    let is_read = |shade: &Hsla| {
        let mut heights = (0..=10).map(|part| down * part as f32 / 10.);
        heights.all(|y| contrast(white(), over(*shade, scene.sky_at(y))) >= NAME + 0.1)
    };
    let mut shades = (0..=50).map(|part| colour.opacity(part as f32 / 50.));
    shades.find(is_read).unwrap_or(colour)
}

/// Nothing can be cut round here, so the corners are painted over with what
/// is around.
pub fn round_corners(radius: Pixels, around: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let Some(mut easel) = Easel::new(bounds, window) else {
                return;
            };
            let radius = easel.pixels(radius.into()).min(easel.width / 2.).min(0.5);
            // Half a pixel of the picture would shine through otherwise.
            let spare = easel.pixels(1.);
            let width = easel.width;
            for (x, y, right, down) in [
                (0., 0., 1., 1.),
                (width, 0., -1., 1.),
                (0., 1., 1., -1.),
                (width, 1., -1., -1.),
            ] {
                easel.shape(around, |pen| {
                    let at = |along: f32, across: f32| [x + right * along, y + down * across];
                    let line = |pen: &mut super::easel::Pen, [x, y]: [f32; 2]| pen.line(x, y);
                    // Such a curve cannot be told from an arc.
                    let bend = radius * (1. - 0.5523);
                    let [from_x, from_y] = at(-spare, -spare);
                    pen.start(from_x, from_y);
                    line(pen, at(radius, -spare));
                    line(pen, at(radius, 0.));
                    pen.cubic(at(bend, 0.), at(0., bend), at(0., radius));
                    line(pen, at(-spare, radius));
                });
            }
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_of_every_place_is_read() {
        for place in Place::ALL {
            for hour in Hour::ALL {
                let scene = Scene::new(place, hour);
                let shade = shade(&scene, 0.4);
                assert!(shade.a < 0.6, "{place:?} {hour:?}: only the name is seen");
                for y in [0., 0.1, 0.2, 0.3, 0.4] {
                    let read = contrast(white(), over(shade, scene.sky_at(y)));
                    assert!(read >= NAME, "{place:?} {hour:?} {y}: {read}");
                }
            }
        }
    }
}
