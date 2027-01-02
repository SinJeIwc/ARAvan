//! The landscape as a view of its own: it redraws only itself and rests when
//! nobody looks.

use std::sync::Arc;
use std::time::{Duration, Instant};

use aravan_protocol::UserId;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, Context, Entity, Global, Hsla, Pixels, ShapedLine, Subscription, Task, TextAlign,
    WeakEntity, Window, canvas, point, px, white,
};

use super::camel::{Pose, camel};
use super::caravan::{Camel, Caravan, LARGEST, Walker};
use super::easel::Easel;
use super::veil::{Veil, Words, deep, enough};
use super::weather::Fall;
use super::{Backdrop, Hour, LAYERS, Picture, Place, ROAD, Scene, Weather, paint};
use crate::look::{BAR, GAP};
use crate::motion::Motion;

/// A timer and not the frames of the screen: at 240 Hz those cost five times
/// as much and look the same.
const FRAME: Duration = Duration::from_micros(33_400);
/// A window without the focus may still be looked at, but not for long.
const PATIENCE: Duration = Duration::from_secs(5);
/// More than any change takes.
const LONG: f32 = 60.;
/// How tall the letters of a name over a camel are, in pixels.
const NAMING: f32 = 11.;
/// How much room the name takes around its letters, in pixels.
const AROUND: f32 = 5.;
/// The crest of a camel over its feet, and how far the name floats over the
/// crest, both in widths of the camel.
const CREST: f32 = 0.95;
const OVER: f32 = 0.2;
/// How far the words are kept from the feet, in pixels.
const FEET: f32 = 6.;

pub struct Landscape {
    scene: Scene,
    /// Instead of the scene and of those who walk there.
    picture: Option<Arc<Picture>>,
    /// The weather and what is left of the last one.
    falls: Vec<Fall>,
    /// `None` is as the place has it.
    weather: Option<Weather>,
    caravan: Caravan,
    /// Only the camels, over nothing at all. That is the strip over a game:
    /// whatever is behind it belongs to somebody else, so the scene is not
    /// painted and the names carry their own plates.
    bare: bool,
    road: Option<Bounds<Pixels>>,
    /// Where the name of the voice room is.
    hall: Option<Bounds<Pixels>>,
    /// And that of what is in the middle of the window, if it lies right here.
    title: Option<Bounds<Pixels>>,
    /// Which way the camels look, from -1 to 1.
    facing: f32,
    motion: Motion,
    /// Seconds it has been moving.
    time: f64,
    before: Instant,
    /// When the person turned to another window.
    left: Option<Instant>,
    clock: Option<Task<()>>,
    _watching: Subscription,
    #[cfg(test)]
    pub(crate) drawn: usize,
}

impl Landscape {
    pub fn new(place: Place, hour: Hour, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let now = cx.background_executor().now();
        let mut landscape = Landscape {
            scene: Scene::new(place, hour),
            picture: None,
            falls: Vec::new(),
            weather: None,
            caravan: Caravan::default(),
            bare: false,
            road: None,
            hall: None,
            title: None,
            facing: 1.,
            motion: Motion::default(),
            time: 0.,
            before: now,
            left: (!window.is_window_active()).then_some(now),
            clock: None,
            _watching: cx.observe_window_activation(window, |this, window, cx| {
                let now = cx.background_executor().now();
                this.left = (!window.is_window_active()).then_some(now);
                this.wake(cx);
            }),
            #[cfg(test)]
            drawn: 0,
        };
        landscape.changed(cx);
        landscape
    }

    /// The same camels with nothing around them: no sky, no land, no
    /// weather. This is what goes over a game, where everything behind the
    /// window belongs to somebody else. The place still decides where the
    /// road lies, it is simply never painted.
    pub fn strip(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Landscape {
            bare: true,
            ..Landscape::new(Place::Sea, Hour::Day, window, cx)
        }
    }

    /// The channel that is opened lies below the last one, so the road goes
    /// `forward`, or above it.
    pub fn go(&mut self, place: Place, forward: bool, cx: &mut Context<Self>) {
        self.scene.go(place, forward);
        self.changed(cx);
    }

    pub fn turn_to(&mut self, hour: Hour, cx: &mut Context<Self>) {
        self.scene.turn_to(hour);
        self.changed(cx);
    }

    pub fn weather(&mut self, weather: Option<Weather>, cx: &mut Context<Self>) {
        self.weather = weather;
        self.changed(cx);
    }

    pub fn hang(&mut self, picture: Option<Arc<Picture>>, cx: &mut Context<Self>) {
        if self.picture.as_ref().map(Arc::as_ptr) != picture.as_ref().map(Arc::as_ptr) {
            self.picture = picture;
            cx.notify();
            self.changed(cx);
        }
    }

    fn falling(&self) -> Weather {
        let natural = match self.picture {
            Some(_) => Weather::Clear,
            None => self.scene.place().weather(),
        };
        self.weather.unwrap_or(natural)
    }

    /// Who is online.
    pub fn walk(&mut self, walkers: Vec<Walker>, cx: &mut Context<Self>) {
        self.caravan.walk(walkers);
        cx.notify();
        self.changed(cx);
    }

    /// This friend has just done something.
    pub fn hop(&mut self, friend: UserId, cx: &mut Context<Self>) {
        if self.motion.allowed(cx) != Motion::Still {
            self.caravan.hop(friend);
            self.wake(cx);
        }
    }

    /// These friends are typing.
    pub fn chew(&mut self, friends: Vec<UserId>, cx: &mut Context<Self>) {
        self.caravan.chew(&friends);
        self.changed(cx);
    }

    /// Where the caravan has room in a window of this height. Above and below it
    /// there are words.
    pub fn road(&mut self, road: Bounds<Pixels>, height: Pixels, cx: &mut Context<Self>) {
        if self.road != Some(road) {
            let feet = [road.top() + px(1.1 * LARGEST), road.bottom() - px(FEET)];
            self.scene.make_room(feet.map(|feet| feet / height));
            let (left, width) = (f32::from(road.left()), f32::from(road.size.width));
            if !self.caravan.is_road(left, width) {
                self.caravan.road(left, width);
                self.caravan.arrive();
            }
            self.road = Some(road);
            cx.notify();
        }
    }

    /// There is no group on the screen, and nobody walks here.
    pub fn empty(&mut self, cx: &mut Context<Self>) {
        self.caravan = Caravan::default();
        (self.road, self.hall, self.title) = (None, None, None);
        cx.notify();
        self.changed(cx);
    }

    pub fn hall(&mut self, hall: Option<Bounds<Pixels>>, cx: &mut Context<Self>) {
        if self.hall != hall {
            self.hall = hall;
            cx.notify();
        }
    }

    pub fn title(&mut self, title: Option<Bounds<Pixels>>, cx: &mut Context<Self>) {
        if self.title != title {
            self.title = title;
            cx.notify();
        }
    }

    /// How loud friends speak, from 0 to 1. They jump a little and chew. It is
    /// not worth waking a window that nobody looks at.
    pub fn speak(&mut self, friends: &[(UserId, f32)], cx: &App) {
        match self.motion.allowed(cx) {
            Motion::Still => self.caravan.speak(&[]),
            _ => self.caravan.speak(friends),
        }
    }

    fn words(&self, rem: Pixels, easel: &Easel) -> Option<Words> {
        let road = self.road?;
        let heights = |pixels: Pixels| easel.pixels(pixels.into());
        let names = [self.title, self.hall].into_iter().flatten();
        Some(Words {
            bar: heights(BAR.to_pixels(rem)),
            column: heights(road.right() + GAP.to_pixels(rem)),
            road: [road.top(), road.bottom()].map(heights),
            // Without a sheet nothing hides the edge.
            fade: self.title.map_or(0., |_| 0.16),
            hall: names.reduce(|one, other| one.union(&other)).map(|names| {
                let left = names.left() - GAP.to_pixels(rem);
                [left, names.bottom()].map(heights)
            }),
        })
    }

    #[cfg(test)]
    pub(crate) fn caravan(&self) -> &Caravan {
        &self.caravan
    }

    #[cfg(test)]
    pub(crate) fn has_road(&self) -> bool {
        self.road.is_some()
    }

    /// The road and all the camels from head to feet, in pixels of a window of
    /// this height.
    #[cfg(test)]
    pub(crate) fn on_the_road(&self, height: f32) -> ([f32; 2], Vec<[f32; 2]>) {
        let road = self.road.unwrap();
        let size = self.caravan.size();
        let camels = self.caravan.camels.iter().map(|camel| {
            let feet = self.scene.ground(ROAD, camel.x / height) * height + 0.06 * size;
            [feet - 0.95 * size, feet]
        });
        let road = [road.top(), road.bottom()].map(f32::from);
        (road, camels.collect())
    }

    /// Seconds it has been moving.
    pub(crate) fn time(&self) -> f64 {
        self.time
    }

    /// It is drawn over and over, so other things may move with it.
    pub(crate) fn is_moving(&self) -> bool {
        self.clock.is_some()
    }

    pub(crate) fn motion(&self, cx: &App) -> Motion {
        self.motion.allowed(cx)
    }

    /// The place, the hour, the weather and the pace that have been asked for.
    #[cfg(test)]
    pub(crate) fn order(&self, cx: &App) -> (Place, Hour, Weather, Motion) {
        (
            self.scene.place(),
            self.scene.hour(),
            self.falling(),
            self.motion(cx),
        )
    }

    pub fn pace(&mut self, motion: Motion, cx: &mut Context<Self>) {
        self.motion = motion;
        self.changed(cx);
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.change_the_weather();
        if self.motion.allowed(cx) == Motion::Still {
            self.caravan.chew(&[]);
            self.caravan.speak(&[]);
            // Whatever is still changing after that would be drawn for ever:
            // the window looks here whenever it is drawn itself.
            if self.is_changing() {
                self.scene.advance(LONG, 0.);
                self.falls.iter_mut().for_each(Fall::settle);
                self.falls.retain(|fall| !fall.is_over());
                self.caravan.stand();
                cx.notify();
            }
        }
        self.wake(cx);
    }

    fn change_the_weather(&mut self) {
        let weather = self.falling();
        for fall in &mut self.falls {
            match fall.weather() == weather {
                true => fall.go_on(),
                false => fall.stop(),
            }
        }
        let falls = |fall: &Fall| fall.weather() == weather;
        if weather != Weather::Clear && !self.falls.iter().any(falls) {
            self.falls.push(Fall::new(weather));
        }
    }

    fn is_changing(&self) -> bool {
        self.scene.is_changing()
            || self.caravan.is_changing()
            || !self.falls.iter().all(Fall::is_settled)
    }

    fn moves(&self, cx: &Context<Self>) -> bool {
        let now = cx.background_executor().now();
        let looked_at = self.left.is_none_or(|left| now < left + PATIENCE);
        self.is_changing() || looked_at && self.motion.allowed(cx) != Motion::Still
    }

    fn wake(&mut self, cx: &mut Context<Self>) {
        if self.clock.is_some() || !self.moves(cx) {
            return;
        }
        self.before = cx.background_executor().now();
        self.clock = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(FRAME).await;
                if !this.update(cx, Self::step).unwrap_or(false) {
                    return;
                }
            }
        }));
    }

    /// Returns whether to go on.
    fn step(&mut self, cx: &mut Context<Self>) -> bool {
        let now = cx.background_executor().now();
        // After the computer has slept, the caravan has not gone any further.
        let passed = (now - self.before).min(FRAME * 4).as_secs_f32();
        self.before = now;
        self.time += f64::from(passed);
        let pace = self.motion.allowed(cx).pace();
        self.scene.advance(passed, pace);
        self.caravan.advance(passed, pace * self.scene.hurry());
        let turn = 8. * passed;
        self.facing += (self.scene.heading() - self.facing).clamp(-turn, turn);
        // Snow that stands in the air looks broken, so it is only slower.
        let slower = 0.5 + 0.5 * pace;
        self.falls
            .iter_mut()
            .for_each(|fall| fall.advance(passed * slower));
        self.falls.retain(|fall| !fall.is_over());
        cx.notify();
        let goes_on = self.moves(cx);
        if !goes_on {
            self.clock = None;
        }
        goes_on
    }
}

/// What is outside the only window, for those who show it in small.
struct Outside(WeakEntity<Landscape>);

impl Global for Outside {}

pub fn look_out(landscape: &Entity<Landscape>, cx: &mut App) {
    cx.set_global(Outside(landscape.downgrade()));
}

pub(super) fn outside(cx: &App) -> Option<Entity<Landscape>> {
    cx.try_global::<Outside>()?.0.upgrade()
}

impl Landscape {
    /// The same view through a smaller window, and nobody walks there. It moves
    /// because the whole window is drawn anew when this landscape is.
    pub(super) fn paint_in_small(&self, words: Option<Words>, easel: &mut Easel) {
        match &self.picture {
            Some(picture) => paint_a_picture(picture, words, easel),
            None => {
                let scene = self.scene.deserted();
                let veil = Veil::over(&scene, words);
                self.paint_the_sky(&scene, &veil, easel);
                paint::land(&scene, 0..LAYERS, self.time, easel);
                veil.paint(easel);
            }
        }
        for fall in &self.falls {
            paint::fall(fall, easel);
        }
    }

    fn paint_the_scene(&self, words: Option<Words>, easel: &mut Easel) {
        let veil = Veil::over(&self.scene, words);
        self.paint_the_sky(&self.scene, &veil, easel);
        paint::land(&self.scene, 0..ROAD + 1, self.time, easel);
        self.paint_the_caravan(easel);
        paint::land(&self.scene, ROAD + 1..LAYERS, self.time, easel);
        veil.paint(easel);
    }

    fn paint_the_sky(&self, scene: &Scene, veil: &Veil, easel: &mut Easel) {
        paint::sky(scene, self.time, easel);
        paint::sun(&scene.sun(), scene, veil, easel);
        for fall in &self.falls {
            if fall.weather() == Weather::Rain {
                paint::clouds(fall.strength(), scene, easel);
            }
        }
    }

    fn paint_the_caravan(&self, easel: &mut Easel) {
        let width = easel.pixels(self.caravan.size());
        let walks = self.motion != Motion::Still;
        for friend in &self.caravan.camels {
            let x = easel.pixels(friend.x);
            let ground = |x| self.scene.ground(ROAD, x);
            // The feet are a third of the camel apart.
            let slope = (ground(x + width / 3.) - ground(x - width / 3.)) / (width / 1.5);
            let flat = friend.is_hopping();
            let pose = Pose {
                x,
                y: ground(x) + 0.06 * width - easel.pixels(friend.height()),
                width,
                step: if walks { friend.step } else { 0. },
                tilt: if flat { 0. } else { slope.atan() },
                facing: self.facing,
                chew: friend.chew(),
                blink: friend.blinks(self.time),
                body: self.scene.coat(),
                rug: Some(friend.rug),
                load: false,
            };
            camel(&pose, easel);
        }
    }

    /// The names of the friends who talk, over their own camels. Nobody walks
    /// across a picture, so there is nothing to name there either.
    fn the_names(&self, tall: f32) -> Vec<Name> {
        if self.picture.is_some() || tall < 1. {
            return Vec::new();
        }
        let pixels = |pixels: f32| pixels / tall;
        let width = pixels(self.caravan.size());
        let name = |friend: &Camel| {
            let (text, shown) = friend.name()?;
            let x = pixels(friend.x);
            let feet = self.scene.ground(ROAD, x) + 0.06 * width - pixels(friend.height());
            let y = feet - (CREST + OVER) * width;
            Some(Name {
                text: text.to_owned(),
                x,
                y,
                shown,
                plate: match self.bare {
                    true => BARE_PLATE,
                    false => plate(&self.scene, y),
                },
            })
        };
        self.caravan.camels.iter().filter_map(name).collect()
    }
}

fn paint_a_picture(picture: &Picture, words: Option<Words>, easel: &mut Easel) {
    easel.picture(&picture.image, picture.wide);
    Veil::over(&picture.seen(easel.width), words).paint(easel);
}

/// A name to write over a camel. Everything is in heights of the window.
struct Name {
    text: String,
    /// The middle of the name and the line its letters sit on.
    x: f32,
    y: f32,
    /// How far the name has come out, from 0 to 1.
    shown: f32,
    /// As dark as it takes to read the name here.
    plate: Hsla,
}

/// The letters of a name, measured but not yet written.
struct Written {
    line: ShapedLine,
    /// The left edge of the letters and how wide they are, in heights.
    left: f32,
    wide: f32,
    top: f32,
    shown: f32,
    plate: Hsla,
}

/// Over a game we know nothing about what is behind, so the plate hides it
/// whole instead of counting how much of it has to show through.
const BARE_PLATE: Hsla = Hsla {
    h: 0.,
    s: 0.,
    l: 0.08,
    a: 1.,
};

/// As dark as it takes to read a white name over what is at this height.
fn plate(view: &dyn Backdrop, y: f32) -> Hsla {
    let colour = deep(view.tone(y));
    let behind = view.behind(y, [y, y]).into_iter();
    colour.opacity(behind.fold(0., |most, behind| most.max(enough(colour, behind))))
}

/// The letters are measured before anything is painted, because the plates
/// under them have to know how wide they are.
fn measure(names: &[Name], tall: f32, window: &Window) -> Vec<Written> {
    let system = window.text_system();
    let style = window.text_style();
    let written = |name: &Name| {
        let mut run = style.to_run(name.text.len());
        run.color = white().opacity(name.shown);
        let text = name.text.clone();
        let line = system.shape_line(text.into(), px(NAMING), &[run], None);
        let wide = f32::from(line.width) / tall;
        Written {
            line,
            left: name.x - wide / 2.,
            wide,
            top: name.y,
            shown: name.shown,
            plate: name.plate,
        }
    };
    names.iter().map(written).collect()
}

fn paint_the_plates(written: &[Written], easel: &mut Easel) {
    let around = easel.pixels(AROUND);
    let tall = easel.pixels(NAMING * 1.4);
    for name in written {
        let (wide, high) = (name.wide + 2. * around, tall + 2. * around);
        let at = [name.left - around, name.top - around];
        let plate = name.plate.opacity(name.plate.a * name.shown);
        easel.slab(at, [wide, high], high / 2., plate);
    }
}

fn write_the_names(
    written: Vec<Written>,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let tall = f32::from(bounds.size.height);
    for name in written {
        let at = bounds.origin + point(px(name.left * tall), px(name.top * tall));
        // If one name cannot be written, the others still can.
        let _ = name
            .line
            .paint(at, px(NAMING * 1.4), TextAlign::Left, None, window, cx);
    }
}

impl Render for Landscape {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.drawn += 1;
        }
        let this = cx.entity();
        canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                let rem = window.rem_size();
                let tall = f32::from(bounds.size.height);
                let names = this.read(cx).the_names(tall);
                let written = measure(&names, tall, window);
                {
                    let Some(mut easel) = Easel::new(bounds, window) else {
                        return;
                    };
                    let this = this.read(cx);
                    let words = this.words(rem, &easel);
                    match (this.bare, &this.picture) {
                        (true, _) => this.paint_the_caravan(&mut easel),
                        (false, Some(picture)) => paint_a_picture(picture, words, &mut easel),
                        (false, None) => this.paint_the_scene(words, &mut easel),
                    }
                    if !this.bare {
                        for fall in &this.falls {
                            paint::fall(fall, &mut easel);
                        }
                    }
                    paint_the_plates(&written, &mut easel);
                }
                // The letters go on last: while the easel is out, it holds
                // the window and nothing else can write on it.
                write_the_names(written, bounds, window, cx);
            },
        )
        .size_full()
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{TestAppContext, WindowHandle, size};

    use super::super::veil::is_read;
    use super::*;
    use crate::look::contrast::over;

    /// On the strip there is no scene behind the name, only somebody else's
    /// game, and it may be any colour at all -- even white. So the plate has
    /// to hide whatever is there instead of counting how much of it to let
    /// through.
    #[test]
    fn a_name_on_the_strip_is_read_over_anything() {
        assert_eq!(BARE_PLATE.a, 1., "подложка обязана быть непрозрачной");
        let anything = [
            gpui_kit::white(),
            gpui_kit::black(),
            Hsla::from(gpui_kit::rgb(0xff0000)),
            Hsla::from(gpui_kit::rgb(0x00ff00)),
            Hsla::from(gpui_kit::rgb(0x0000ff)),
            Hsla::from(gpui_kit::rgb(0xffff00)),
        ];
        for behind in anything {
            assert!(is_read(over(BARE_PLATE, behind)), "{behind:?}");
        }
    }

    /// A camel walks the road, so its name floats anywhere above it.
    #[test]
    fn name_over_a_camel_is_read() {
        for place in Place::ALL {
            for hour in Hour::ALL {
                let scene = Scene::new(place, hour);
                for part in 0..=10 {
                    let y = 0.35 + 0.06 * part as f32;
                    let plate = plate(&scene, y);
                    for behind in scene.behind(y, [y, y]) {
                        assert!(is_read(over(plate, behind)), "{place:?} {hour:?} {y}");
                    }
                }
            }
        }
    }

    struct Lookout<'a> {
        cx: &'a mut TestAppContext,
        window: WindowHandle<Landscape>,
        landscape: Entity<Landscape>,
    }

    fn lookout(cx: &mut TestAppContext) -> Lookout<'_> {
        let window = cx.open_window(size(px(900.), px(600.)), |window, cx| {
            Landscape::new(Place::Dunes, Hour::Day, window, cx)
        });
        let landscape = window.root(cx).unwrap();
        let mut lookout = Lookout {
            cx,
            window,
            landscape,
        };
        lookout.look(true);
        lookout
    }

    impl Lookout<'_> {
        fn look(&mut self, at_it: bool) {
            let mut cx = gpui_kit::VisualTestContext::from_window(self.window.into(), self.cx);
            match at_it {
                true => cx.update(|window, _| window.activate_window()),
                false => cx.deactivate_window(),
            }
            self.cx.run_until_parked();
        }

        /// How many times the landscape has been drawn in that time.
        fn drawn_in(&mut self, time: Duration) -> usize {
            let drawn = |this: &mut Self| this.landscape.read_with(this.cx, |view, _| view.drawn);
            let before = drawn(self);
            let step = Duration::from_millis(5);
            for _ in 0..time.as_millis() / step.as_millis() {
                self.cx.executor().advance_clock(step);
                self.cx.run_until_parked();
            }
            drawn(self) - before
        }

        fn change(&mut self, change: impl FnOnce(&mut Landscape, &mut Context<Landscape>)) {
            self.landscape.update(self.cx, change);
            self.cx.run_until_parked();
        }
    }

    const SECOND: Duration = Duration::from_secs(1);

    #[gpui_kit::test]
    fn landscape_draws_at_most_thirty_times_a_second(cx: &mut TestAppContext) {
        let mut lookout = lookout(cx);
        let drawn = lookout.drawn_in(SECOND * 2);
        assert!((50..=60).contains(&drawn), "{drawn}");
        // Neither do several orders at once make it draw more often.
        for place in [Place::Sea, Place::Peaks, Place::Steppe] {
            lookout.change(|landscape, cx| landscape.go(place, true, cx));
        }
        let drawn = lookout.drawn_in(SECOND * 2);
        assert!((50..=60).contains(&drawn), "{drawn}");
    }

    #[gpui_kit::test]
    fn landscape_rests_when_nobody_looks(cx: &mut TestAppContext) {
        let mut lookout = lookout(cx);
        lookout.look(false);
        assert!(lookout.drawn_in(SECOND * 4) > 100);
        lookout.drawn_in(SECOND * 2);
        assert_eq!(lookout.drawn_in(SECOND * 60), 0);
        lookout.look(true);
        assert!(lookout.drawn_in(SECOND) >= 25);
    }

    #[gpui_kit::test]
    fn resting_landscape_still_arrives(cx: &mut TestAppContext) {
        let mut lookout = lookout(cx);
        lookout.look(false);
        lookout.drawn_in(SECOND * 6);
        lookout.change(|landscape, cx| {
            landscape.go(Place::Sea, true, cx);
            landscape.turn_to(Hour::Night, cx);
        });
        lookout.drawn_in(SECOND * 3);
        lookout.change(|landscape, _| {
            assert!(!landscape.scene.is_changing());
            assert_eq!(landscape.scene.place(), Place::Sea);
        });
        assert_eq!(lookout.drawn_in(SECOND * 10), 0);
    }

    #[gpui_kit::test]
    fn still_landscape_is_drawn_once(cx: &mut TestAppContext) {
        let mut lookout = lookout(cx);
        lookout.change(|landscape, cx| landscape.pace(Motion::Still, cx));
        lookout.drawn_in(SECOND);
        assert_eq!(lookout.drawn_in(SECOND * 10), 0);
        lookout.change(|landscape, cx| {
            landscape.go(Place::Sea, true, cx);
            assert!(!landscape.scene.is_changing(), "it is there at once");
        });
        assert!(lookout.drawn_in(SECOND * 10) <= 1);
        lookout.change(|landscape, cx| landscape.pace(Motion::Calm, cx));
        assert!(lookout.drawn_in(SECOND) >= 25);
    }

    #[gpui_kit::test]
    fn every_place_can_be_painted(cx: &mut TestAppContext) {
        for (width, height) in [(720., 480.), (3840., 2160.), (200., 900.)] {
            let window = cx.open_window(size(px(width), px(height)), |window, cx| {
                Landscape::new(Place::Dunes, Hour::Day, window, cx)
            });
            let landscape = window.root(cx).unwrap();
            for place in Place::ALL {
                for hour in Hour::ALL {
                    for weather in Weather::ALL {
                        landscape.update(cx, |landscape, cx| {
                            landscape.go(place, true, cx);
                            landscape.turn_to(hour, cx);
                            landscape.weather(Some(weather), cx);
                        });
                        cx.executor().advance_clock(FRAME);
                        cx.run_until_parked();
                    }
                }
            }
        }
    }

    #[gpui_kit::test]
    fn weather_is_that_of_the_place(cx: &mut TestAppContext) {
        let mut lookout = lookout(cx);
        let falls = |lookout: &mut Lookout| {
            lookout.drawn_in(SECOND * 3);
            let falls = |view: &Landscape, _: &gpui_kit::App| {
                view.falls.iter().map(Fall::weather).collect::<Vec<_>>()
            };
            lookout.landscape.read_with(lookout.cx, falls)
        };
        assert_eq!(falls(&mut lookout), []);
        lookout.change(|landscape, cx| landscape.go(Place::Peaks, true, cx));
        assert_eq!(falls(&mut lookout), [Weather::Snow]);
        lookout.change(|landscape, cx| landscape.weather(Some(Weather::Rain), cx));
        assert_eq!(falls(&mut lookout), [Weather::Rain]);
        lookout.change(|landscape, cx| landscape.go(Place::Steppe, true, cx));
        assert_eq!(
            falls(&mut lookout),
            [Weather::Rain],
            "the person has chosen it"
        );
        lookout.change(|landscape, cx| landscape.weather(None, cx));
        assert_eq!(falls(&mut lookout), [Weather::Petals]);
    }
}
