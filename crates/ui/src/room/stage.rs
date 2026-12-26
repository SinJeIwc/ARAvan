//! The screen of a friend: in place of the messages, small beside them, or over
//! the whole monitor. It is a view of its own, because its pictures come sixty
//! times a second and nothing else has to be drawn for them.

use std::sync::Arc;
use std::time::Duration;

use aravan_protocol::DeviceId;
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Context, Corners, Div, Entity, EventEmitter, FocusHandle,
    Focusable, FontWeight, KeyDownEvent, MouseMoveEvent, Pixels, Point, RenderImage, Role,
    SharedString, Subscription, Task, Window, canvas, div, px,
};
use tokio::sync::mpsc::UnboundedSender;

use crate::link::{Command, Film};
use crate::look::{self, dp, gives_way};
use crate::motion::Moments;
use crate::words::screen as say;

const LINE: f32 = 56.;
/// The line does not lie over the film while the mouse rests.
const PATIENCE: Duration = Duration::from_secs(2);
/// In percent.
const LOUDEST: f32 = 200.;
const STEP: f32 = 5.;
/// How long it takes to appear, in seconds.
const APPEARS: f32 = 0.16;
/// Until the first picture has come.
const USUAL: f32 = 16. / 9.;

#[derive(Clone, Copy, PartialEq)]
pub enum Size {
    /// In place of the messages.
    Large,
    /// In the room, under the friends.
    Small,
    /// Over the whole monitor.
    Whole,
}

pub enum Event {
    /// It has another size and has to be put into another place.
    Moved,
    /// There is nothing more to see.
    Over,
}

pub struct Stage {
    commands: UnboundedSender<Command>,
    of: DeviceId,
    name: SharedString,
    picture: Option<Arc<RenderImage>>,
    size: Size,
    volume: Option<Volume>,
    focus: FocusHandle,
    /// The window has become as large as the monitor because of us.
    has_grown: bool,
    line: Line,
    moments: Moments<()>,
    _film: Task<()>,
    #[cfg(test)]
    pub(crate) drawn: usize,
}

struct Volume {
    slider: Entity<SliderState>,
    _watching: Subscription,
}

/// The one with the buttons, when it lies over the film.
#[derive(Default)]
struct Line {
    mouse: Point<Pixels>,
    has_mouse: bool,
    /// Hides it when it is over.
    shown: Option<Task<()>>,
}

impl EventEmitter<Event> for Stage {}

impl Focusable for Stage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Stage {
    pub fn new(
        film: Film,
        name: SharedString,
        has_sound: bool,
        commands: UnboundedSender<Command>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stage {
        cx.on_release_in(window, |this, window, _| {
            if let Some(last) = this.picture.take() {
                // Otherwise it would stay in the memory of the video card.
                let _ = window.drop_image(last);
            }
        })
        .detach();
        let mut moments = Moments::default();
        moments.begin((), cx);
        let mut pictures = film.pictures;
        Stage {
            commands,
            of: film.of,
            name,
            picture: None,
            size: Size::Large,
            volume: has_sound.then(|| Self::take_the_knob(cx)),
            focus: cx.focus_handle(),
            has_grown: false,
            line: Line::default(),
            moments,
            _film: cx.spawn_in(window, async move |this, cx| {
                while pictures.changed().await.is_ok() {
                    let next = pictures.borrow_and_update().clone();
                    let shown = this.update_in(cx, |this, window, cx| this.show(next, window, cx));
                    if shown.is_err() {
                        return;
                    }
                }
                let _ = this.update(cx, |_, cx| cx.emit(Event::Over));
            }),
            #[cfg(test)]
            drawn: 0,
        }
    }

    fn take_the_knob(cx: &mut Context<Self>) -> Volume {
        let slider = cx.new(|_| {
            let slider = SliderState::new().min(0.).max(LOUDEST).step(STEP);
            slider.default_value(100.)
        });
        let watching = cx.subscribe(&slider, |this, _, event: &SliderEvent, _| {
            if let SliderEvent::Change(value) = event {
                this.send(Command::WatchVolume(value.end() / 100.));
            }
        });
        Volume {
            slider,
            _watching: watching,
        }
    }

    fn send(&self, command: Command) {
        // Without the engine the whole program is closing.
        let _ = self.commands.send(command);
    }

    pub fn of(&self) -> DeviceId {
        self.of
    }

    pub fn size(&self) -> Size {
        self.size
    }

    /// How many times wider than high it is.
    pub fn shape(&self) -> f32 {
        let size = self.picture.as_ref().map(|picture| picture.size(0));
        size.map_or(USUAL, |size| {
            let [width, height] = [size.width, size.height].map(|side| i32::from(side) as f32);
            width / height.max(1.)
        })
    }

    fn show(
        &mut self,
        picture: Option<Arc<RenderImage>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(picture) = picture else { return };
        let shape = self.shape();
        if let Some(old) = self.picture.replace(picture) {
            let _ = window.drop_image(old);
        }
        if self.size == Size::Small && shape != self.shape() {
            cx.emit(Event::Moved);
        }
        cx.notify();
    }

    pub fn resize(&mut self, size: Size, window: &mut Window, cx: &mut Context<Self>) {
        if self.size == size {
            return;
        }
        self.size = size;
        self.line = Line::default();
        self.moments.begin((), cx);
        match size {
            Size::Whole if !window.is_fullscreen() => {
                window.toggle_fullscreen();
                self.has_grown = true;
            }
            Size::Whole => {}
            _ => self.free_the_monitor(window),
        }
        if size == Size::Whole {
            self.show_the_line(cx);
        }
        cx.emit(Event::Moved);
        cx.notify();
    }

    /// The window was not as large before us.
    pub fn free_the_monitor(&mut self, window: &Window) {
        if std::mem::take(&mut self.has_grown) && window.is_fullscreen() {
            window.toggle_fullscreen();
        }
    }

    fn leave(&self, cx: &mut Context<Self>) {
        self.send(Command::Watch(None));
        cx.emit(Event::Over);
    }

    fn show_the_line(&mut self, cx: &mut Context<Self>) {
        if self.line.shown.is_none() {
            cx.notify();
        }
        self.line.shown = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(PATIENCE).await;
                let hidden = this.update(cx, |this, cx| {
                    if !this.line.has_mouse {
                        this.line.shown = None;
                        cx.notify();
                    }
                });
                if hidden.is_err() {
                    return;
                }
            }
        }));
    }

    // ---------- the look ----------

    fn film(&self, corners: Pixels, cx: &App) -> AnyElement {
        let Some(picture) = self.picture.clone() else {
            let words = (self.size != Size::Small).then_some(say::COMING);
            return v_flex()
                .id("coming")
                .test_support()
                .aria_label(say::COMING)
                .size_full()
                .items_center()
                .justify_center()
                .gap(dp(12.))
                .text_color(look::air(cx).muted)
                .child(Spinner::new())
                .children(words)
                .into_any_element();
        };
        let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            let size = picture.size(0).map(|side| i32::from(side) as f32);
            let part = (f32::from(bounds.size.width) / size.width)
                .min(f32::from(bounds.size.height) / size.height);
            let place = Bounds::centered_at(bounds.center(), size.map(|side| px(side * part)));
            let corners = Corners::all(corners);
            let _ = window.paint_image(place, place, corners, picture, 0, false);
        };
        canvas(|_, _, _| (), paint).size_full().into_any_element()
    }

    fn button(
        &self,
        id: &'static str,
        icon: IconName,
        what: &'static str,
        act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(id)
            .active(gives_way)
            .custom(look::air(cx).button(cx))
            .icon(icon)
            .size(dp(36.))
            .accessibility_label(what)
            .tooltip(what)
            .on_click(cx.listener(move |this, _, window, cx| {
                // It may lie on the film, which has its own idea of clicks.
                cx.stop_propagation();
                act(this, window, cx);
            }))
    }

    fn line(&self, cx: &mut Context<Self>) -> Div {
        let air = look::air(cx);
        let volume = self.volume.as_ref().map(|volume| {
            let slider = Slider::new(&volume.slider)
                .accessibility_label(say::VOLUME)
                .w(dp(96.))
                .bg(air.accent)
                .text_color(air.accent);
            h_flex()
                .flex_none()
                .gap(dp(8.))
                .mr(dp(8.))
                .child(Icon::from(IconName::Volume2).size(dp(18.)))
                .child(slider)
        });
        let whole = match self.size {
            Size::Whole => self.button(
                "whole",
                IconName::Minimize,
                say::BACK,
                |this, window, cx| this.resize(Size::Large, window, cx),
                cx,
            ),
            _ => self.button(
                "whole",
                IconName::Maximize,
                say::WHOLE,
                |this, window, cx| this.resize(Size::Whole, window, cx),
                cx,
            ),
        };
        let shrink = self.button(
            "shrink",
            IconName::PictureInPicture2,
            say::SMALLER,
            |this, window, cx| this.resize(Size::Small, window, cx),
            cx,
        );
        let leave = self.button(
            "stop-watching",
            IconName::X,
            say::LEAVE,
            |this, _, cx| this.leave(cx),
            cx,
        );
        let name = div().flex_1().min_w_0().truncate();
        h_flex()
            .flex_none()
            .w_full()
            .h(dp(LINE))
            .pl(dp(20.))
            .pr(dp(10.))
            .gap(dp(4.))
            .text_color(air.text)
            .child(
                name.text_size(dp(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(say::shows(&self.name)),
            )
            .children(volume)
            .child(shrink)
            .child(whole)
            .child(leave)
    }

    fn large(&self, cx: &mut Context<Self>) -> AnyElement {
        let film = div().flex_1().min_h_0().child(self.screen(cx));
        v_flex()
            .size_full()
            .rounded_t(cx.theme().radius_lg)
            .overflow_hidden()
            .bg(look::curtain())
            .child(self.line(cx))
            .child(film)
            .into_any_element()
    }

    fn screen(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let other = match self.size {
            Size::Whole => Size::Large,
            _ => Size::Whole,
        };
        div()
            .id("film")
            .test_support()
            .size_full()
            .on_click(cx.listener(move |this, click: &ClickEvent, window, cx| {
                if click.click_count() == 2 {
                    this.resize(other, window, cx);
                }
            }))
            .child(self.film(px(0.), cx))
    }

    fn whole(&self, cx: &mut Context<Self>) -> AnyElement {
        let line = self.line.shown.is_some().then(|| {
            self.line(cx)
                .id("line")
                .absolute()
                .top_0()
                .left_0()
                .bg(look::curtain())
                .on_hover(cx.listener(|this, over, _, _| this.line.has_mouse = *over))
        });
        div()
            .relative()
            .size_full()
            .bg(gpui_kit::black())
            .on_mouse_move(cx.listener(|this, moved: &MouseMoveEvent, _, cx| {
                // Windows tells about a mouse that rests, too.
                if this.line.mouse != moved.position {
                    this.line.mouse = moved.position;
                    this.show_the_line(cx);
                }
            }))
            .child(self.screen(cx))
            .children(line)
            .into_any_element()
    }

    fn small(&self, cx: &mut Context<Self>) -> AnyElement {
        let round = cx.theme().radius + px(2.);
        let leave = self.button(
            "stop-watching",
            IconName::X,
            say::LEAVE,
            |this, _, cx| this.leave(cx),
            cx,
        );
        let leave = div()
            .absolute()
            .top(dp(6.))
            .right(dp(6.))
            .rounded(cx.theme().radius)
            .bg(look::curtain())
            .opacity(0.)
            .group_hover("small", |leave| leave.opacity(1.))
            .child(leave.size(dp(30.)));
        div()
            .id("grow")
            .test_support()
            .role(Role::Button)
            .aria_label(say::LARGER)
            .tab_index(0)
            .group("small")
            .relative()
            .size_full()
            .rounded(round)
            .overflow_hidden()
            .bg(look::curtain())
            .cursor_pointer()
            .on_click(cx.listener(|this, _, window, cx| this.resize(Size::Large, window, cx)))
            .child(self.film(round, cx))
            .child(leave)
            .into_any_element()
    }
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.drawn += 1;
        }
        self.moments.go_on(window, cx);
        let appears = self.moments.since(&(), cx);
        let inside = match self.size {
            Size::Large => self.large(cx),
            Size::Small => self.small(cx),
            Size::Whole => self.whole(cx),
        };
        div()
            .id("stage")
            .test_support()
            .aria_label(say::shows(&self.name))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, key: &KeyDownEvent, window, cx| {
                if key.keystroke.key == "escape" && this.size == Size::Whole {
                    this.resize(Size::Large, window, cx);
                    cx.stop_propagation();
                }
            }))
            .size_full()
            .opacity(appears.map_or(1., |seconds| (seconds / APPEARS).min(1.)))
            .child(inside)
    }
}
