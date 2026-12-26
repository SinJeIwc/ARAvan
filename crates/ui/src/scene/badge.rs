//! The logo and the name. They live a little: the camel shifts from foot to
//! foot, blinks and chews, and now and then light runs over the letters.

use std::f32::consts::{PI, TAU};

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::h_flex;
use gpui_kit::prelude::*;
use gpui_kit::{
    Canvas, Context, Entity, FontWeight, Hsla, Subscription, TextAlign, Window, canvas, div, point,
};

use super::easel::{Easel, blend};
use super::{Landscape, Logo};
use crate::look::{self, dp};
use crate::motion::Motion;
use crate::words;

/// It has no clock of its own and moves in the frames of the landscape:
/// otherwise the window would be drawn twice as often.
pub struct Badge {
    landscape: Entity<Landscape>,
    size: Size,
    _moving: Subscription,
    #[cfg(test)]
    pub(crate) drawn: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Size {
    Small,
    Large,
}

impl Badge {
    /// For the corner of the window.
    pub fn small(landscape: Entity<Landscape>, cx: &mut Context<Self>) -> Badge {
        Self::new(landscape, Size::Small, cx)
    }

    /// For the first screen.
    pub fn large(landscape: Entity<Landscape>, cx: &mut Context<Self>) -> Badge {
        Self::new(landscape, Size::Large, cx)
    }

    fn new(landscape: Entity<Landscape>, size: Size, cx: &mut Context<Self>) -> Badge {
        Badge {
            _moving: cx.observe(&landscape, |_, _, cx| cx.notify()),
            landscape,
            size,
            #[cfg(test)]
            drawn: 0,
        }
    }
}

impl Render for Badge {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.drawn += 1;
        }
        let landscape = self.landscape.read(cx);
        let mood = Mood::at(landscape.time(), landscape.motion(cx));
        let accent = look::air(cx).accent;
        let small = self.size == Size::Small;
        let (camel_size, text, gap) = match self.size {
            Size::Small => (28., 16., 10.),
            Size::Large => (84., 46., 22.),
        };
        let camel = picture(look::taste(cx).logo, mood, small);
        let camel = camel.flex_none().size(dp(camel_size));
        h_flex()
            .id("badge")
            .test_support()
            .aria_label(words::APP)
            .flex_none()
            .gap(dp(gap))
            .text_size(dp(text))
            .line_height(dp(text * 1.3))
            .font_weight(FontWeight::BOLD)
            .child(camel)
            .child(letters(mood, accent))
    }
}

/// The logo as it is when nothing happens.
pub fn still(logo: Logo) -> impl IntoElement {
    picture(logo, Mood::default(), false).size_full()
}

fn picture(logo: Logo, mood: Mood, small: bool) -> Canvas<()> {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            if let Some(mut easel) = Easel::new(bounds, window) {
                logo.paint(&mood, small, &mut easel);
            }
        },
    )
}

/// The name, letter by letter.
fn letters(mood: Mood, accent: Hsla) -> impl IntoElement {
    let paint = canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            let style = window.text_style();
            let size = style.font_size.to_pixels(window.rem_size());
            let system = window.text_system().clone();
            let run = |length| style.to_run(length);
            let whole = system.shape_line(words::APP.into(), size, &[run(words::APP.len())], None);
            for (at, letter) in words::APP.char_indices() {
                let x = whole.x_for_index(at);
                let light = mood.light(x / whole.width());
                let mut run = run(letter.len_utf8());
                run.color = blend(run.color, accent, light);
                let letter = system.shape_line(letter.to_string().into(), size, &[run], None);
                let origin = bounds.origin + point(x, size * (-0.09 * light));
                let height = bounds.size.height;
                // If a letter cannot be drawn, the others still can.
                let _ = letter.paint(origin, height, TextAlign::Left, None, window, cx);
            }
        },
    );
    div()
        .relative()
        // It only holds the place.
        .child(div().invisible().child(words::APP))
        .child(paint.absolute().inset_0())
}

/// What the camel is doing at the moment. Everything is from -1 to 1, and zero
/// is at rest.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Mood {
    pub sway: f32,
    pub bob: f32,
    /// The crest is late for every move.
    pub lag: f32,
    pub blink: f32,
    /// To the side and down.
    pub chew: [f32; 2],
    pub ears: [f32; 2],
    /// How far the light has run over the letters.
    shine: Option<f32>,
}

impl Mood {
    pub fn at(time: f64, motion: Motion) -> Mood {
        if motion == Motion::Still {
            return Mood::default();
        }
        let step = (time.rem_euclid(STEP) / STEP) as f32 * TAU;
        let pace = motion.pace();
        let mut mood = Mood {
            sway: pace * step.sin(),
            bob: pace * (0.5 - 0.5 * (2. * step).cos()),
            lag: pace * (step - 0.9).sin(),
            blink: during(time, BLINK).map_or(0., |(done, _)| (done * PI).sin()),
            ..Mood::default()
        };
        if motion == Motion::Calm {
            return mood;
        }
        if let Some((done, _)) = during(time, CHEW) {
            let (strength, angle) = ((done * PI).sin(), done * 5. * TAU);
            mood.chew = [angle.sin(), 0.5 - 0.5 * angle.cos()].map(|move_| strength * move_);
        }
        if let Some((done, times)) = during(time, EAR) {
            mood.ears[times.rem_euclid(2) as usize] = (done * PI).sin() * (done * 3. * PI).sin();
        }
        mood.shine = during(time, SHINE).map(|(done, _)| done);
        mood
    }

    /// How much light falls on what is there, from 0 on the left to 1.
    pub fn light(&self, at: f32) -> f32 {
        // It comes from out of sight and leaves for there.
        self.shine.map_or(0., |done| {
            (-((at + 0.35 - 1.7 * done) / 0.16).powi(2)).exp()
        })
    }
}

/// Seconds for a step with the left foot and one with the right.
const STEP: f64 = 3.2;

/// Something that happens now and then. In seconds.
struct Habit {
    every: f64,
    after: f64,
    lasts: f64,
}

const BLINK: Habit = Habit {
    every: 4.7,
    after: 1.5,
    lasts: 0.2,
};
const EAR: Habit = Habit {
    every: 7.3,
    after: 3.,
    lasts: 0.6,
};
const SHINE: Habit = Habit {
    every: 9.,
    after: 2.,
    lasts: 1.7,
};
const CHEW: Habit = Habit {
    every: 17.,
    after: 6.,
    lasts: 3.4,
};

/// How much of it is done, if it is happening, and how many times it has been.
fn during(time: f64, habit: Habit) -> Option<(f32, i64)> {
    let time = time - habit.after;
    let done = time.rem_euclid(habit.every) / habit.lasts;
    (done < 1.).then(|| (done as f32, time.div_euclid(habit.every) as i64))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f64 = 1. / 30.;

    /// Two minutes of its life.
    fn life(motion: Motion) -> impl Iterator<Item = Mood> {
        (0..3600).map(move |frame| Mood::at(f64::from(frame) * FRAME, motion))
    }

    #[test]
    fn badge_lives() {
        let most =
            |what: fn(&Mood) -> f32| life(Motion::All).map(|mood| what(&mood)).fold(0., f32::max);
        assert!(most(|mood| mood.sway) > 0.9);
        assert!(most(|mood| -mood.sway) > 0.9);
        assert!(most(|mood| mood.blink) > 0.9);
        assert!(most(|mood| mood.chew[0].abs()) > 0.5);
        assert!(most(|mood| mood.ears[0].abs()) > 0.5);
        assert!(most(|mood| mood.ears[1].abs()) > 0.5);
        for letter in 0..=5 {
            let at = letter as f32 / 5.;
            let lit = life(Motion::All)
                .map(|mood| mood.light(at))
                .fold(0., f32::max);
            assert!(lit > 0.9, "{letter}: {lit}");
        }
        // Most of the time it only stands and looks at you.
        let quiet = life(Motion::All).filter(|mood| {
            mood.blink == 0.
                && mood.chew == [0.; 2]
                && mood.ears == [0.; 2]
                && mood.light(0.5) < 0.01
        });
        assert!(quiet.count() > 1800);
    }

    #[test]
    fn badge_never_jerks() {
        let moods: Vec<_> = life(Motion::All).collect();
        for pair in moods.windows(2) {
            let [a, b] = pair else { unreachable!() };
            assert!((a.sway - b.sway).abs() < 0.1);
            assert!((a.bob - b.bob).abs() < 0.2);
            assert!((a.chew[0] - b.chew[0]).abs() < 0.4);
            assert!((a.light(0.5) - b.light(0.5)).abs() < 0.35);
        }
    }

    #[test]
    fn still_badge_stands() {
        assert!(life(Motion::Still).all(|mood| mood == Mood::default()));
        assert_eq!(Mood::default().light(0.5), 0.);
    }

    #[test]
    fn calm_badge_only_blinks_and_breathes() {
        for mood in life(Motion::Calm) {
            assert!(mood.sway.abs() <= 0.31 && mood.light(0.5) < 0.01);
            assert_eq!(mood.chew, [0.; 2]);
        }
        assert!(life(Motion::Calm).any(|mood| mood.blink > 0.9));
    }
}
