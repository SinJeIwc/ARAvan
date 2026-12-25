//! The panel where a person makes the window their own. To add a setting, add
//! a field to [`look::Taste`] and a line to one of the tabs here.

mod controls;
mod share;

use std::ops::RangeInclusive;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState};
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnyElement, App, Context, Entity, EventEmitter, ExternalPaths, FocusHandle, Focusable,
    FontWeight, KeyDownEvent, Rgba, Subscription, Window, div, relative,
};

use self::controls::{Choice, slider};
use crate::look::{self, GLASS, PAINTS, RADIUS, Sheet, TEXT, Talk, Taste, dp};
use crate::motion::Motion;
use crate::scene::{Hour, Place, Vista, Weather};
use crate::words::look as say;

pub const WIDTH: f32 = 348.;

/// The person has seen enough of it.
pub struct Close;

pub struct Tune {
    tab: Tab,
    glass: Entity<SliderState>,
    radius: Entity<SliderState>,
    text: Entity<SliderState>,
    accent: Entity<ColorPickerState>,
    focus: FocusHandle,
    _watching: Vec<Subscription>,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Window,
    Motion,
}

impl EventEmitter<Close> for Tune {}

impl Focusable for Tune {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Tune {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Tune {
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
        let tune = Tune {
            tab: Tab::Window,
            glass,
            radius,
            text,
            accent,
            focus: cx.focus_handle(),
            _watching: watching,
        };
        tune.follow(window, cx);
        tune
    }

    /// The look may be changed by something else, such as a file of a friend.
    fn follow(&self, window: &mut Window, cx: &mut Context<Self>) {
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
        let place = Choice::new(
            "place",
            say::PLACE,
            taste.place,
            or_none(Place::ALL),
            say::place,
            |place, cx| look::change(cx, |taste| taste.place = place),
        );
        let hours = Choice::new(
            "hour",
            say::HOUR,
            taste.hour,
            or_none(Hour::ALL),
            say::hour,
            |hour, cx| look::change(cx, |taste| taste.hour = hour),
        );
        let weather = Choice::new(
            "weather",
            say::WEATHER,
            taste.weather,
            or_none(Weather::ALL),
            say::weather,
            |weather, cx| look::change(cx, |taste| taste.weather = weather),
        );
        let sheet = Choice::new(
            "sheet",
            say::SHEET,
            taste.sheet,
            [Sheet::Dark, Sheet::Light, Sheet::System],
            say::sheet,
            |sheet, cx| look::change(cx, |taste| taste.sheet = sheet),
        );
        let paint = Choice::new(
            "paint",
            say::ACCENT,
            taste.accent,
            or_none(PAINTS),
            say::paint,
            |accent, cx| look::change(cx, |taste| taste.accent = accent),
        );
        let talk = Choice::new(
            "talk",
            say::TALK,
            taste.talk,
            [Talk::Roomy, Talk::Dense, Talk::Bubbles],
            say::talk,
            |talk, cx| look::change(cx, |taste| taste.talk = talk),
        );
        let outside = look::outside(cx).0;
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
        vec![
            place.views(move |place| view(place, hour), window, cx),
            title(say::HOUR),
            hours.discs(
                move |hour| Vista::new(outside, hour.unwrap_or_else(Hour::now)),
                window,
                cx,
            ),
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
            paint.paints(colour, sun, any, window, cx),
            title(say::TALK),
            talk.segments(window, cx),
            title(say::THEME),
            note(say::THEME_ABOUT, cx),
            self.share(cx),
        ]
    }

    fn motion_tab(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let motion = look::taste(cx).motion;
        let choice = Choice::new(
            "motion",
            say::HOW_MUCH,
            motion,
            [Motion::All, Motion::Calm, Motion::Still],
            say::motion,
            |motion, cx| look::change(cx, |taste| taste.motion = motion),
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
                    .ghost()
                    .icon(IconName::X)
                    .tooltip(say::CLOSE)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Close))),
            )
    }
}

impl Render for Tune {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::base::TestSupportExt as _;

        let this = cx.weak_entity();
        let tabs = Choice::new(
            "tab",
            say::TITLE,
            self.tab,
            [Tab::Window, Tab::Motion],
            |tab| match tab {
                Tab::Window => say::MY_WINDOW,
                Tab::Motion => say::MOTION,
            },
            move |tab, cx| {
                let _ = this.update(cx, |tune, cx| {
                    tune.tab = tab;
                    cx.notify();
                });
            },
        );
        let tabs = tabs.segments(window, cx);
        let (tab, content) = match self.tab {
            Tab::Window => ("window-tab", self.window_tab(window, cx)),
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
                    cx.emit(Close);
                }
            }))
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.border_2().border_color(accent))
            .on_drop(cx.listener(|this, files: &ExternalPaths, window, cx| {
                if let Some(file) = files.paths().first() {
                    this.wear(file.clone(), window, cx);
                }
            }))
            .child(self.header(cx))
            .child(div().flex_none().px(dp(20.)).pb(dp(4.)).child(tabs))
            .child(
                v_flex()
                    .id(tab)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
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

/// A place, or a strip of every one.
fn view(place: Option<Place>, hour: Hour) -> AnyElement {
    if let Some(place) = place {
        return Vista::new(place, hour).named().into_any_element();
    }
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

fn title(words: &'static str) -> AnyElement {
    div()
        .pt(dp(22.))
        .pb(dp(9.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(words)
        .into_any_element()
}

fn note(words: &'static str, cx: &App) -> AnyElement {
    div()
        .pb(dp(10.))
        .text_size(dp(13.))
        .line_height(dp(19.))
        .text_color(cx.theme().muted_foreground)
        .child(words)
        .into_any_element()
}
