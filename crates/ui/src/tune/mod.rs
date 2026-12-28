//! The panel where a person makes the window their own. To add a setting, add
//! a field to [`look::Taste`] and a line to one of the tabs here.

pub mod controls;
mod me;
mod sets;
mod share;

use std::ops::RangeInclusive;
use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnyElement, App, Context, Div, Entity, EventEmitter, ExternalPaths, FocusHandle,
    Focusable, FontWeight, Hsla, KeyDownEvent, Point, Rgba, ScrollHandle, Subscription, Task,
    Window, div, relative,
};

use self::controls::{Choice, slider};
use self::me::Me;
use crate::faces::Faces;
use crate::files;
use crate::guise::Layer;
use crate::hint::hint;
use crate::look::{self, GLASS, PAINTS, RADIUS, Set, Sheet, TEXT, Talk, Taste, dp, gives_way};
use crate::motion::Motion;
use crate::scene::{Hour, Logo, Picture, Place, Vista, Weather, still};
use crate::words::look as say;

pub const WIDTH: f32 = 348.;

pub enum Event {
    /// The person has seen enough of it.
    Close,
    /// To be behind the window. It has to be kept.
    Picture(Vec<u8>),
    /// All that the person has now.
    Sets(Vec<Set>),
}

pub struct Tune {
    tab: Tab,
    glass: Entity<SliderState>,
    radius: Entity<SliderState>,
    text: Entity<SliderState>,
    accent: Entity<ColorPickerState>,
    faces: Entity<Faces>,
    me: Entity<Me>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    /// The picture that will be behind the window, unless the person chooses
    /// something else before it is ready.
    preparing: Option<Task<()>>,
    _watching: Vec<Subscription>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tab {
    Window,
    Me,
    Motion,
}

/// What can be behind the window.
#[derive(Clone, Copy, PartialEq)]
enum Outside {
    /// Every channel has its own place.
    Road,
    Place(Place),
    Picture,
}

impl Outside {
    fn all() -> impl Iterator<Item = Outside> {
        let places = Place::ALL.into_iter().map(Outside::Place);
        [Outside::Road]
            .into_iter()
            .chain(places)
            .chain([Outside::Picture])
    }

    fn now(cx: &App) -> Outside {
        match (look::worn_picture(cx), look::taste(cx).place) {
            (Some(_), _) => Outside::Picture,
            (None, Some(place)) => Outside::Place(place),
            (None, None) => Outside::Road,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Outside::Road => say::place(None),
            Outside::Place(place) => say::place(Some(place)),
            Outside::Picture => say::OWN_PICTURE,
        }
    }
}

impl EventEmitter<Event> for Tune {}

impl Focusable for Tune {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Tune {
    pub fn new(faces: Entity<Faces>, window: &mut Window, cx: &mut Context<Self>) -> Tune {
        let mut watching = vec![];
        let mut scale = |range: RangeInclusive<u8>, set: fn(&mut Taste, u8)| {
            let (least, most) = (f32::from(*range.start()), f32::from(*range.end()));
            let state = cx.new(|_| SliderState::new().min(least).max(most).step(1.));
            watching.push(cx.subscribe(&state, move |_, _, event: &SliderEvent, cx| {
                if let SliderEvent::Change(value) = event {
                    let value = value.end().round() as u8;
                    look::change(cx, |taste| set(taste, value));
                }
            }));
            state
        };
        let glass = scale(GLASS, |taste, value| taste.glass = value);
        let radius = scale(RADIUS, |taste, value| taste.radius = value);
        let text = scale(TEXT, |taste, value| taste.text = value);
        let accent = cx.new(|cx| ColorPickerState::new(window, cx));
        watching.push(cx.subscribe(&accent, |_, _, event: &ColorPickerEvent, cx| {
            if let ColorPickerEvent::Change(Some(colour)) = event {
                let accent = u32::from(Rgba::from(*colour)) >> 8;
                look::change(cx, |taste| taste.accent = Some(accent));
            }
        }));
        watching.push(look::on_change(cx, |_, cx| cx.notify()));
        watching.push(look::on_new_sets(cx, |_, cx| cx.notify()));
        let scroll = ScrollHandle::new();
        let me = {
            let (faces, scroll) = (faces.clone(), scroll.clone());
            cx.new(|cx| Me::new(faces, scroll, window, cx))
        };
        Tune {
            tab: Tab::Window,
            glass,
            radius,
            text,
            accent,
            faces,
            me,
            scroll,
            focus: cx.focus_handle(),
            preparing: None,
            _watching: watching,
        }
    }

    pub fn show(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if self.tab != tab {
            self.tab = tab;
            self.scroll.set_offset(Point::default());
            cx.notify();
        }
    }

    /// The look may be changed by something else, such as a file of a friend.
    pub fn follow(&self, window: &mut Window, cx: &mut Context<Self>) {
        let taste = look::taste(cx).clone();
        for (state, value) in [
            (&self.glass, taste.glass),
            (&self.radius, taste.radius),
            (&self.text, taste.text),
        ] {
            let value = f32::from(value);
            if state.read(cx).value().end() != value {
                state.update(cx, |state, cx| state.set_value(value, window, cx));
            }
        }
    }

    fn window_tab(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let taste = look::taste(cx).clone();
        let hour = taste.hour.unwrap_or_else(Hour::now);
        let now = Outside::now(cx);
        let this = cx.weak_entity();
        let place = Choice::new(
            "place",
            say::PLACE,
            now,
            Outside::all(),
            Outside::name,
            move |outside, window, cx| {
                let _ = this.update(cx, |tune, cx| tune.look_at(outside, window, cx));
            },
        );
        let hours = Choice::new(
            "hour",
            say::HOUR,
            taste.hour,
            or_none(Hour::ALL),
            say::hour,
            set(|taste, hour| taste.hour = hour),
        );
        let weather = Choice::new(
            "weather",
            say::WEATHER,
            taste.weather,
            or_none(Weather::ALL),
            say::weather,
            set(|taste, weather| taste.weather = weather),
        );
        let sheet = Choice::new(
            "sheet",
            say::SHEET,
            taste.sheet,
            [Sheet::Dark, Sheet::Light, Sheet::System],
            say::sheet,
            set(|taste, sheet| taste.sheet = sheet),
        );
        let paint = Choice::new(
            "paint",
            say::ACCENT,
            taste.accent,
            or_none(PAINTS),
            |accent| match (accent, now) {
                (None, Outside::Picture) => say::FROM_PICTURE.into(),
                _ => say::paint(accent),
            },
            set(|taste, accent| taste.accent = accent),
        );
        let talk = Choice::new(
            "talk",
            say::TALK,
            taste.talk,
            [Talk::Bubbles, Talk::Roomy, Talk::Dense],
            say::talk,
            set(|taste, talk| taste.talk = talk),
        );
        let logo = Choice::new(
            "logo",
            say::LOGO,
            taste.logo,
            Logo::ALL,
            say::logo,
            set(|taste, logo| taste.logo = logo),
        );
        let logos = Logo::ALL.map(|logo| {
            let picture = div().flex_none().size(dp(40.)).child(still(logo));
            picture.into_any_element()
        });
        let colours: Vec<_> = or_none(PAINTS)
            .map(|accent| (accent, look::painted(accent, cx)))
            .collect();
        let colour = move |accent| {
            let found = colours.iter().find(|(own, _)| *own == accent);
            found.map_or_else(Default::default, |(_, colour)| *colour)
        };
        let any = ColorPicker::new(&self.accent)
            .accessibility_label(say::OWN_COLOUR)
            .icon(Icon::from(IconName::Palette))
            .anchor(Anchor::TopRight)
            .into_any_element();
        // The first colour is that of the sky, and it changes with it.
        let sun = Icon::from(IconName::Sun).text_color(cx.theme().primary_foreground);
        let views: Vec<_> = Outside::all()
            .map(|outside| match (outside, &self.preparing) {
                (Outside::Picture, Some(_)) => preparing(cx),
                _ => view(outside, hour, cx),
            })
            .collect();
        let mut settings = vec![
            self.sets(window, cx),
            title(say::PLACE),
            place.views(views, window, cx),
        ];
        match now {
            Outside::Picture => settings.push(self.other_picture(cx)),
            // A picture has no hours.
            _ => {
                let place = look::outside(cx).0;
                let disc =
                    move |hour: Option<Hour>| Vista::new(place, hour.unwrap_or_else(Hour::now));
                settings.extend([title(say::HOUR), hours.discs(disc, window, cx)]);
            }
        }
        settings.extend([
            title(say::WEATHER),
            weather.pills(window, cx),
            title(say::SHEET),
            sheet.segments(window, cx),
            v_flex()
                .pt(dp(8.))
                .child(slider(say::DENSE, &self.glass, cx))
                .child(slider(say::ROUND, &self.radius, cx))
                .child(slider(say::TEXT, &self.text, cx))
                .into_any_element(),
            title(say::ACCENT),
            paint.paints(colour, Some(sun), Some(any), window, cx),
            title(say::TALK),
            talk.segments(window, cx),
            title_and(
                say::LOGO,
                hint("about-logo", say::LOGO_MORE, say::LOGO_ABOUT, cx),
            ),
            logo.samples(logos, window, cx),
            title(say::THEME),
            note(say::THEME_ABOUT, cx),
            self.share(cx),
        ]);
        settings
    }

    fn look_at(&mut self, outside: Outside, window: &mut Window, cx: &mut Context<Self>) {
        if outside != Outside::Picture {
            self.preparing = None;
        }
        match outside {
            Outside::Picture if look::picture(cx).is_none() => {
                files::choose(window, cx, Self::take_picture);
            }
            Outside::Picture => look::change(cx, |taste| taste.picture = true),
            Outside::Road => look::change(cx, |taste| {
                (taste.place, taste.picture) = (None, false);
            }),
            Outside::Place(place) => look::change(cx, |taste| {
                (taste.place, taste.picture) = (Some(place), false);
            }),
        }
    }

    fn take_picture(&mut self, file: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let prepared = files::picture(file, Picture::prepare, window, cx, |tune, picture, cx| {
            tune.preparing = None;
            if let Some(picture) = picture {
                cx.emit(Event::Picture(picture));
                look::change(cx, |taste| taste.picture = true);
            }
            cx.notify();
        });
        self.preparing = Some(prepared);
        cx.notify();
    }

    fn other_picture(&self, cx: &mut Context<Self>) -> AnyElement {
        let button = Button::new("other-picture")
            .active(gives_way)
            .icon(IconName::ImagePlus)
            .label(say::OTHER_PICTURE)
            .h(dp(40.))
            .w_full()
            .on_click(cx.listener(|_, _, window, cx| {
                files::choose(window, cx, Self::take_picture);
            }));
        div().pt(dp(10.)).child(button).into_any_element()
    }

    fn motion_tab(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let motion = look::taste(cx).motion;
        let choice = Choice::new(
            "motion",
            say::HOW_MUCH,
            motion,
            [Motion::All, Motion::Calm, Motion::Still],
            say::motion,
            set(|taste, motion| taste.motion = motion),
        );
        let about = match motion.allowed(cx) == motion {
            true => say::motion_about(motion),
            false => say::SYSTEM_STILL,
        };
        vec![
            choice.segments(window, cx),
            div().h(dp(12.)).into_any_element(),
            note(about, cx),
            note(say::RESTS, cx),
        ]
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        h_flex()
            .flex_none()
            .justify_between()
            .pt(dp(16.))
            .pb(dp(6.))
            .pl(dp(20.))
            .pr(dp(14.))
            .child(
                div()
                    .text_size(dp(24.))
                    .font_weight(FontWeight::BOLD)
                    .child(say::TITLE),
            )
            .child(
                Button::new("close-tune")
                    .active(gives_way)
                    .ghost()
                    .icon(IconName::X)
                    .tooltip(say::CLOSE)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Close))),
            )
    }
}

impl Render for Tune {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::base::TestSupportExt as _;

        self.faces.read(cx).finery().begin(Layer::Panel, true);
        let this = cx.weak_entity();
        let tabs = Choice::new(
            "tab",
            say::TITLE,
            self.tab,
            [Tab::Window, Tab::Me, Tab::Motion],
            |tab| match tab {
                Tab::Window => say::MY_WINDOW,
                Tab::Me => say::ME,
                Tab::Motion => say::MOTION,
            },
            move |tab, _, cx| {
                let _ = this.update(cx, |tune, cx| tune.show(tab, cx));
            },
        );
        let tabs = tabs.segments(window, cx);
        let (tab, content) = match self.tab {
            Tab::Window => ("window-tab", self.window_tab(window, cx)),
            Tab::Me => ("me-tab", vec![self.me.clone().into_any_element()]),
            Tab::Motion => ("motion-tab", self.motion_tab(window, cx)),
        };
        let theme = cx.theme();
        let accent = theme.primary;
        v_flex()
            .id("tune-panel")
            .test_support()
            .track_focus(&self.focus)
            .size_full()
            .rounded_t(theme.radius_lg)
            .overflow_hidden()
            // Round corners are painted over with this colour, so nothing may
            // shine through.
            .bg(theme.background)
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(Event::Close);
                }
            }))
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.border_2().border_color(accent))
            .on_drop(cx.listener(|this, files: &ExternalPaths, window, cx| {
                if let Some(file) = files.paths().first() {
                    this.take(file.clone(), window, cx);
                }
            }))
            .child(self.header(cx))
            .child(div().flex_none().px(dp(20.)).pb(dp(4.)).child(tabs))
            .child(
                v_flex()
                    .id(tab)
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .px(dp(20.))
                    .pt(dp(14.))
                    .pb(dp(24.))
                    .children(content),
            )
    }
}

fn or_none<T>(all: impl IntoIterator<Item = T>) -> impl Iterator<Item = Option<T>> {
    [None].into_iter().chain(all.into_iter().map(Some))
}

fn set<T: 'static>(set: fn(&mut Taste, T)) -> impl Fn(T, &mut Window, &mut App) + 'static {
    move |value, _, cx| look::change(cx, |taste| set(taste, value))
}

/// What is outside in small, and what colour is read on it.
fn view(outside: Outside, hour: Hour, cx: &App) -> (AnyElement, Hsla) {
    let vista = match (outside, look::picture(cx)) {
        (Outside::Road, _) => road(hour),
        (Outside::Place(place), _) => Vista::new(place, hour).named().into_any_element(),
        (Outside::Picture, Some(picture)) => Vista::picture(picture).named().into_any_element(),
        (Outside::Picture, None) => {
            let icon = Icon::from(IconName::ImagePlus).size(dp(22.));
            return (
                empty(cx).child(icon).into_any_element(),
                cx.theme().foreground,
            );
        }
    };
    (vista, look::air(cx).text)
}

/// Instead of the picture, until it is ready.
fn preparing(cx: &App) -> (AnyElement, Hsla) {
    use gpui_kit::base::TestSupportExt as _;

    let waiting = empty(cx)
        .id("preparing")
        .test_support()
        .aria_label(say::PREPARING)
        .child(Spinner::new());
    (waiting.into_any_element(), cx.theme().foreground)
}

fn empty(cx: &App) -> Div {
    let theme = cx.theme();
    v_flex()
        .size_full()
        .items_center()
        .justify_end()
        .pb(dp(12.))
        .bg(theme.muted)
        .text_color(theme.muted_foreground)
}

/// A strip of every place.
fn road(hour: Hour) -> AnyElement {
    let share = 1. / Place::ALL.len() as f32;
    let last = Place::ALL.len() - 1;
    let strips = Place::ALL.into_iter().enumerate().map(|(number, place)| {
        let view = Vista::new(place, hour).named();
        div()
            .w(relative(share))
            .h_full()
            .overflow_hidden()
            .child(if number == last { view } else { view.sunless() })
    });
    div().flex().size_full().children(strips).into_any_element()
}

pub fn title(words: &'static str) -> AnyElement {
    div()
        .pt(dp(22.))
        .pb(dp(9.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(words)
        .into_any_element()
}

/// A title with a sign beside it.
pub fn title_and(words: &'static str, hint: Popover) -> AnyElement {
    h_flex()
        .gap(dp(4.))
        .items_end()
        .child(title(words))
        // The sign is taller than the words.
        .child(div().pb(dp(8.)).child(hint))
        .into_any_element()
}

pub fn note(words: &'static str, cx: &App) -> AnyElement {
    div()
        .pb(dp(10.))
        .text_size(dp(13.))
        .line_height(dp(19.))
        .text_color(cx.theme().muted_foreground)
        .child(words)
        .into_any_element()
}
