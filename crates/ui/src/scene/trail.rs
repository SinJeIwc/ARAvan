//! The strip of land across which a camel carries a file.

use gpui_kit::prelude::*;
use gpui_kit::{App, Hsla, Pixels, Window, canvas, div, linear_color_stop, linear_gradient, rgb};

use super::camel::{Pose, camel};
use super::easel::{Easel, blend};
use super::place::noise;
use super::{Hour, Place, ROAD, Scene};
use crate::look::dp;

/// In pixels of the mockup, like all the measures here.
const HEIGHT: f32 = 64.;
const MARGIN: f32 = 28.;
const CAMEL: f32 = 38.;
const COAT: u32 = 0xfff3dc;

#[derive(IntoElement)]
pub struct Trail {
    pub place: Place,
    pub hour: Hour,
    /// How much of the way is behind, from 0 to 1.
    pub done: f32,
    /// How far the camel is in its step, in radians. Zero is standing.
    pub step: f32,
    /// How high it is over the ground.
    pub hop: f32,
    pub rug: Hsla,
    /// Without it the land lies over a picture.
    pub sky: bool,
    /// Its upper corners, or the lower ones of the land if there is no sky.
    pub round: Pixels,
}

impl Trail {
    /// Where the camel is on a strip of this width.
    fn at(&self, width: f32) -> f32 {
        let way = (width - 2. * MARGIN).max(0.);
        (MARGIN + way * self.share()).min(width)
    }

    fn share(&self) -> f32 {
        let done = if self.done.is_finite() { self.done } else { 0. };
        done.clamp(0., 1.)
    }

    fn paint(&self, scene: &Scene, easel: &mut Easel) {
        let width = easel.width * HEIGHT;
        let ground = |x: f32| HEIGHT - 13. - 7. * noise(1, f64::from(x) / 70. + 3.) as f32;
        let hill = blend(scene.colour(ROAD), rgb(0x140a28), 0.45);
        let round = match self.sky {
            true => 0.,
            false => easel.pixels(f32::from(self.round)) * HEIGHT,
        };
        let floor = |x: f32| {
            let into = (round - x.min(width - x)).clamp(0., round);
            let bottom = HEIGHT - round + (round * round - into * into).sqrt();
            bottom.max(ground(x))
        };
        let at = self.at(width);
        // From edge to edge, although the camel cannot come that close to them.
        let behind = width * self.share();
        for (end, colour) in [(width, hill), (behind, blend(hill, rgb(0xfff0d2), 0.12))] {
            easel.shape(colour, |pen| {
                pen.start(0., floor(0.) / HEIGHT);
                let steps = (end / 4.).ceil().max(1.) as usize;
                for step in 0..=steps {
                    let x = end * step as f32 / steps as f32;
                    pen.line(x / HEIGHT, ground(x) / HEIGHT);
                }
                const STEPS: usize = 8;
                let corner = (0..=STEPS).map(|step| round * step as f32 / STEPS as f32);
                let right = corner.clone().map(|x| width - x).filter(|x| *x < end);
                for x in std::iter::once(end).chain(right).chain(corner.rev()) {
                    pen.line(x.min(end) / HEIGHT, floor(x.min(end)) / HEIGHT);
                }
            });
        }
        let pose = Pose {
            x: at / HEIGHT,
            y: (ground(at) + 2. - self.hop) / HEIGHT,
            width: CAMEL / HEIGHT,
            step: self.step,
            tilt: 0.,
            facing: 1.,
            chew: 0.,
            blink: false,
            body: rgb(COAT).into(),
            rug: Some(self.rug),
            load: true,
        };
        camel(&pose, easel);
    }
}

impl RenderOnce for Trail {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let scene = Scene::new(self.place, self.hour);
        let [_, top, _, bottom] = scene.sky();
        let sky = linear_gradient(
            180.,
            linear_color_stop(top, 0.),
            linear_color_stop(bottom, 1.),
        );
        div()
            .flex_none()
            .w_full()
            .h(dp(HEIGHT))
            .when(self.sky, |strip| strip.rounded_t(self.round).bg(sky))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        if let Some(mut easel) = Easel::new(bounds, window) {
                            self.paint(&scene, &mut easel);
                        }
                    },
                )
                .size_full(),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Context, TestAppContext, px, size, white};

    use super::*;

    struct Trails;

    impl Render for Trails {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let mut trails = vec![];
            for place in Place::ALL {
                for hour in Hour::ALL {
                    for done in [-1., 0., 1., 2., f32::NAN, f32::INFINITY] {
                        for sky in [true, false] {
                            trails.push(Trail {
                                sky,
                                ..trail(place, hour, done)
                            });
                        }
                    }
                }
            }
            div().size_full().children(trails)
        }
    }

    fn trail(place: Place, hour: Hour, done: f32) -> Trail {
        Trail {
            place,
            hour,
            done,
            step: 1e9,
            hop: 9.,
            rug: white(),
            sky: true,
            round: px(10.),
        }
    }

    #[gpui_kit::test]
    fn every_trail_can_be_painted(cx: &mut TestAppContext) {
        cx.update(crate::look::init);
        for width in [1., 40., 380.] {
            cx.open_window(size(px(width), px(8000.)), |_, _| Trails);
            cx.run_until_parked();
        }
    }

    #[test]
    fn camel_never_leaves_the_strip() {
        let at = |done| trail(Place::Sea, Hour::Day, done).at(380.);
        assert_eq!([-1., 0., 0.5, 1., 2.].map(at), [28., 28., 190., 352., 352.]);
        assert_eq!([f32::NAN, f32::INFINITY].map(at), [28., 28.]);
        assert_eq!(trail(Place::Sea, Hour::Day, 1.).at(10.), 10.);
    }
}
