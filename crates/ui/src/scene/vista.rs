//! Small landscapes on the buttons that choose between them.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, Hsla, Pixels, Window, canvas, white};

use super::easel::Easel;
use super::picture::SMALL_WIDTH;
use super::veil::{Veil, Words, deep};
use super::{Backdrop, Hour, LAYERS, Landscape, Picture, Place, Scene, paint, view};
use crate::look::contrast::{contrast, over};

/// How well the name of a place must be read, the way WCAG counts it.
const NAME: f32 = 4.5;
/// How high the name with its margins is, in pixels.
const NAME_HEIGHT: f32 = 30.;

/// It stands still: there may be a dozen of them.
#[derive(IntoElement)]
pub struct Vista {
    view: View,
    named: bool,
    written: Option<Rc<Cell<Pixels>>>,
    lettered: Option<Pixels>,
    sun: bool,
    high_sun: Option<f32>,
}

enum View {
    Scene(Scene),
    Picture(Arc<Picture>),
    /// Perhaps the very same that is outside the window.
    Living(Entity<Landscape>),
}

impl Vista {
    pub fn new(place: Place, hour: Hour) -> Vista {
        Vista::of(View::Scene(Scene::new(place, hour)))
    }

    pub fn picture(picture: Arc<Picture>) -> Vista {
        Vista::of(View::Picture(picture))
    }

    pub fn outside(cx: &App) -> Option<Vista> {
        view::outside(cx).map(Vista::living)
    }

    /// Whoever shows it has to be drawn anew when the landscape is.
    pub fn living(landscape: Entity<Landscape>) -> Vista {
        Vista::of(View::Living(landscape))
    }

    fn of(view: View) -> Vista {
        Vista {
            view,
            named: false,
            written: None,
            lettered: None,
            sun: true,
            high_sun: None,
        }
    }

    /// White letters will be written at the top.
    pub fn named(mut self) -> Vista {
        self.named = true;
        self.high_sun(0.86)
    }

    /// White letters will be written from its left edge to there. Whoever puts
    /// them on it knows where they end only when everything has its place, but
    /// that is before anything is painted.
    pub fn written(mut self, end: Rc<Cell<Pixels>>) -> Vista {
        self.written = Some(end);
        self
    }

    /// White letters will be written at the bottom, so high together with
    /// their margins.
    pub fn lettered(mut self, high: Pixels) -> Vista {
        self.lettered = Some(high);
        self
    }

    /// Where the sun is when it stands high, from the left edge to the right
    /// one: it must not hide under what lies there.
    pub fn high_sun(mut self, x: f32) -> Vista {
        self.high_sun = Some(x);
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
            move |bounds, (), window, cx| {
                let Some(mut easel) = Easel::new(bounds, window) else {
                    return;
                };
                let words = self.written.map(|end| {
                    let wide = end.get() - bounds.left();
                    Words::until(easel.pixels(wide.into()))
                });
                let words = words.or_else(|| {
                    let high = easel.pixels(self.lettered?.into());
                    Some(Words::below((1. - high).max(0.), easel.width))
                });
                match &self.view {
                    View::Living(landscape) => {
                        landscape.read(cx).paint_in_small(words, &mut easel);
                    }
                    View::Scene(scene) => {
                        let veil = Veil::over(scene, words);
                        paint::sky(scene, 0., &mut easel);
                        if self.named {
                            paint_the_shade(scene, &mut easel);
                        }
                        if self.sun {
                            let mut sun = scene.sun();
                            sun.x = self.high_sun.filter(|_| sun.y < 0.5).unwrap_or(sun.x);
                            paint::sun(&sun, scene, &veil, &mut easel);
                        }
                        paint::land(scene, 0..LAYERS, 0., &mut easel);
                        veil.paint(&mut easel);
                    }
                    View::Picture(picture) => {
                        easel.picture(&picture.small, SMALL_WIDTH);
                        Veil::over(&picture.seen(easel.width), words).paint(&mut easel);
                        if self.named {
                            paint_the_shade(&picture.seen(easel.width), &mut easel);
                        }
                    }
                }
            },
        )
        .size_full()
    }
}

fn paint_the_shade(view: &dyn Backdrop, easel: &mut Easel) {
    let name = easel.pixels(NAME_HEIGHT).min(1.);
    let shade = shade(view, name);
    let (wide, end) = ([0., easel.width], (name * 1.6).min(1.));
    easel.patch(wide, [0., name], shade, shade);
    easel.patch(wide, [name, end], shade, shade.opacity(0.));
}

/// As dark as it takes to read white letters over what is above that height.
fn shade(view: &dyn Backdrop, down: f32) -> Hsla {
    let colour = deep(view.tone(0.));
    let heights = (0..=10).map(|part| down * part as f32 / 10.);
    let behind: Vec<_> = heights.flat_map(|y| view.behind(y, [y, y])).collect();
    let is_read = |shade: &Hsla| {
        let mut behind = behind.iter();
        behind.all(|behind| contrast(white(), over(*shade, *behind)) >= NAME + 0.1)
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
        for (name, picture) in super::super::picture::tests::worst() {
            let seen = picture.seen(2.);
            let shade = shade(&seen, 0.4);
            for behind in seen.behind(0.2, [0., 0.4]) {
                let read = contrast(white(), over(shade, behind));
                assert!(read >= NAME, "{name}: {read}");
            }
        }
    }
}
