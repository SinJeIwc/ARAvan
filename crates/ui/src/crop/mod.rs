//! Cutting a picture. All of it is seen, and the person moves a frame over it,
//! pulls the frame by its corners and turns the picture.

mod asks;
mod cut;
mod paint;
mod source;
mod stage;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, DispatchPhase, Entity, FocusHandle, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, RenderImage, Role,
    ScrollDelta, ScrollEvent, Subscription, Window, canvas, div, px, white,
};
use image::RgbaImage;

use crate::controls::bare_slider;
use crate::look::face::{SENT, shown};
use crate::look::{darkness, dp, gives_way, shade};
use crate::scene::round_corners;
use crate::stories::{PAPER, PRINT};
use crate::words::crop as say;

pub use asks::ask;
use cut::{Cut, Shapes, ZOOMS};
pub use source::Source;
use stage::Stage;

/// What the picture is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Frame {
    /// The face of a person.
    Round,
    /// A printed photo on the cover of an event.
    Print,
}

impl Frame {
    /// How many times wider than high.
    fn shape(self) -> f32 {
        match self {
            Frame::Round => 1.,
            Frame::Print => PRINT[0] / PRINT[1],
        }
    }

    /// White edges around it and the one below, in widths of the picture.
    fn paper(self) -> [f32; 2] {
        match self {
            Frame::Round => [0.; 2],
            Frame::Print => {
                let around = (PAPER[0] - PRINT[0]) / 2.;
                [around, PAPER[1] - PRINT[1] - around].map(|edge| edge / PRINT[0])
            }
        }
    }

    /// How wide the picture is afterwards, in pixels, if there are so many in
    /// the frame.
    fn wide(self, inside: u32) -> u32 {
        match self {
            Frame::Round => SENT,
            // The core makes a preview of it, and that is not larger.
            Frame::Print => inside.min(640),
        }
    }
}

/// A picture and what was chosen in it.
#[derive(Clone)]
pub struct Piece {
    source: Source,
    cut: Cut,
}

impl Piece {
    /// Its middle.
    pub fn new(source: Source) -> Piece {
        Piece {
            source,
            cut: Cut::whole(),
        }
    }

    fn shapes(&self, frame: Frame) -> Shapes {
        Shapes {
            picture: self.source.shape(),
            frame: frame.shape(),
        }
    }

    /// For a place on the screen that is so many pixels wide.
    pub fn small(&self, frame: Frame, wide: u32) -> Option<Arc<RenderImage>> {
        Some(shown(self.source.cut(&self.cut, frame.shape(), wide)?))
    }

    pub fn picture(&self, frame: Frame) -> Option<RgbaImage> {
        let shape = frame.shape();
        let (_, [inside, _]) = self.cut.pixels(self.source.size(), shape);
        self.source.cut(&self.cut, shape, frame.wide(inside))
    }
}

/// The picture with the frame over it, what comes out of that beside it, and
/// below what turns the picture and makes the frame smaller.
pub struct Crop {
    piece: Option<Piece>,
    frame: Frame,
    /// How many quarters it was turned by.
    turns: usize,
    /// What else is in the dialog, in points.
    around: f32,
    /// How it was drawn the last time.
    stage: Rc<Cell<Option<Stage>>>,
    hold: Option<Hold>,
    zoom: Entity<SliderState>,
    focus: FocusHandle,
    _sliding: Subscription,
}

/// What the hand has taken, and how everything was then.
struct Hold {
    from: Point<Pixels>,
    /// Which way from the middle of the frame it is, if this is a corner.
    corner: Option<[f32; 2]>,
    cut: Cut,
    stage: Stage,
}

/// In points.
const HIGH: [f32; 2] = [140., 340.];
/// The sample beside it, and what is between them.
const BESIDE: f32 = 132.;
const GAP: f32 = 20.;
/// One press of an arrow, in frames.
const STEP: f32 = 0.03;
/// One turn of the wheel or one press of a button.
const NEARER: f32 = 1.2;
const LINES_OF_WHEEL: f32 = 3.;

impl Crop {
    pub fn new(frame: Frame, around: f32, cx: &mut Context<Self>) -> Crop {
        let [least, most] = [ZOOMS.start(), ZOOMS.end()].map(|zoom| zoom * 100.);
        let zoom = cx.new(|_| SliderState::new().min(least).max(most).step(1.));
        let sliding = cx.subscribe(&zoom, |this, _, event: &SliderEvent, cx| {
            if let SliderEvent::Change(value) = event {
                this.come_nearer(value.end() / 100., [0.; 2], cx);
            }
        });
        cx.on_release(|this, cx| {
            if let Some(piece) = this.piece.take() {
                drop_images(piece.source, cx);
            }
        })
        .detach();
        Crop {
            piece: None,
            frame,
            turns: 0,
            around,
            stage: Rc::default(),
            hold: None,
            zoom,
            focus: cx.focus_handle().tab_stop(true),
            _sliding: sliding,
        }
    }

    pub fn show(&mut self, piece: Piece, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(old) = self.piece.replace(piece) {
            drop_images(old.source, cx);
        }
        (self.turns, self.hold) = (0, None);
        self.tell_slider(window, cx);
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        if let Some(old) = self.piece.take() {
            drop_images(old.source, cx);
        }
        self.hold = None;
        cx.notify();
    }

    /// The same picture with more in it. What was chosen stays.
    pub fn sharpen(&mut self, mut better: Source, cx: &mut Context<Self>) {
        let Some(piece) = &mut self.piece else {
            return;
        };
        for _ in 0..self.turns % 4 {
            better = better.turned();
        }
        let (old, new) = (piece.source.shape(), better.shape());
        if (old / new - 1.).abs() > 0.02 {
            // Very long ones are cut to be shown small.
            (piece.cut, self.hold) = (Cut::whole(), None);
        }
        let old = std::mem::replace(&mut piece.source, better);
        drop_images(old, cx);
        cx.notify();
    }

    pub fn piece(&self) -> Option<&Piece> {
        self.piece.as_ref()
    }

    fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(Cut, Shapes) -> Cut) {
        if let Some(piece) = &mut self.piece {
            piece.cut = change(piece.cut, piece.shapes(self.frame));
            cx.notify();
        }
    }

    /// `there` stays where it is. It is counted from the middle of the frame, in
    /// frames.
    fn come_nearer(&mut self, zoom: f32, there: [f32; 2], cx: &mut Context<Self>) {
        self.change(cx, |cut, shapes| cut.zoomed(zoom, there, shapes));
    }

    /// So many times nearer than now.
    fn times(&mut self, times: f32, there: [f32; 2], window: &mut Window, cx: &mut Context<Self>) {
        let Some(piece) = &self.piece else { return };
        self.come_nearer(piece.cut.zoom() * times, there, cx);
        self.tell_slider(window, cx);
    }

    fn tell_slider(&self, window: &mut Window, cx: &mut Context<Self>) {
        let value = (self.zoom() * 100.).round();
        self.zoom
            .update(cx, |slider, cx| slider.set_value(value, window, cx));
    }

    fn zoom(&self) -> f32 {
        let piece = self.piece.as_ref();
        piece.map_or(*ZOOMS.start(), |piece| piece.cut.zoom())
    }

    fn turn(&mut self, times: usize, cx: &mut Context<Self>) {
        let Some(piece) = &mut self.piece else {
            return;
        };
        for _ in 0..times {
            let turned = piece.source.turned();
            let old = std::mem::replace(&mut piece.source, turned);
            drop_images(old, cx);
            piece.cut = piece.cut.turned(piece.shapes(self.frame));
        }
        self.turns += times;
        cx.notify();
    }

    /// As it was when the picture came.
    fn put_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.turn((4 - self.turns % 4) % 4, cx);
        self.change(cx, |_, _| Cut::whole());
        self.tell_slider(window, cx);
    }

    fn is_touched(&self) -> bool {
        let is_cut = |piece: &Piece| piece.cut != Cut::whole();
        !self.turns.is_multiple_of(4) || self.piece.as_ref().is_some_and(is_cut)
    }

    fn take(&mut self, press: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let (Some(stage), place) = (self.stage.get(), press.position) else {
            return;
        };
        let reach = dp(paint::REACH).to_pixels(window.rem_size());
        let corner = stage.corner(place, reach);
        if corner.is_none() && !stage.frame.contains(&place) {
            if !stage.picture.contains(&place) {
                return;
            }
            self.change(cx, |cut, shapes| cut.aimed(stage.part(place), shapes));
        }
        self.hold = self.piece.as_ref().map(|piece| Hold {
            from: place,
            corner,
            cut: piece.cut,
            stage,
        });
        cx.notify();
    }

    fn pull(&mut self, to: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hold) = &self.hold else { return };
        let (by, cut, stage) = (to - hold.from, hold.cut, hold.stage);
        let Some(corner) = hold.corner else {
            return self.change(cx, |_, shapes| cut.moved(stage.passed(by), shapes));
        };
        let zoom = cut.zoom() / stage.stretched(corner, by);
        let opposite = corner.map(|way| -way / 2.);
        self.change(cx, |_, shapes| cut.zoomed(zoom, opposite, shapes));
        self.tell_slider(window, cx);
    }

    fn let_go(&mut self, cx: &mut Context<Self>) {
        self.hold = None;
        cx.notify();
    }

    fn roll(&mut self, wheel: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The dialog under it may scroll as well.
        cx.stop_propagation();
        let Some(stage) = self.stage.get().filter(|_| self.hold.is_none()) else {
            return;
        };
        let turned = match wheel.delta {
            ScrollDelta::Lines(lines) => lines.y / LINES_OF_WHEEL,
            ScrollDelta::Pixels(pixels) => f32::from(pixels.y) / 60.,
        };
        let there = stage.off_the_middle(wheel.position);
        self.times(NEARER.powf(turned.clamp(-1., 1.)), there, window, cx);
    }

    fn press(&mut self, press: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let by = match press.keystroke.key.as_str() {
            "left" => [-STEP, 0.],
            "right" => [STEP, 0.],
            "up" => [0., -STEP],
            "down" => [0., STEP],
            "=" | "+" => return self.times(NEARER, [0.; 2], window, cx),
            "-" => return self.times(1. / NEARER, [0.; 2], window, cx),
            _ => return,
        };
        cx.stop_propagation();
        self.change(cx, |cut, shapes| cut.stepped(by, shapes));
    }

    /// While the hand holds something, it may go anywhere in the window.
    fn listen(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let crop = cx.weak_entity();
        let listen = move |_: Bounds<Pixels>, (): (), window: &mut Window, _: &mut App| {
            let pulled = crop.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    let _ = pulled.update(cx, |this, cx| match event.pressed_button {
                        Some(MouseButton::Left) => this.pull(event.position, window, cx),
                        // It was let go outside the window.
                        _ => this.let_go(cx),
                    });
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    let _ = crop.update(cx, Self::let_go);
                }
            });
        };
        canvas(|_, _, _| (), listen).size_0()
    }

    fn area(&self, high: Pixels, window: &Window, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let ring = self.focus.is_focused(window) && window.last_input_was_keyboard();
        let held = self.hold.as_ref().map(|hold| hold.corner);
        let picture = self.piece.clone();
        let picture =
            picture.map(|piece| paint::stage(piece, self.frame, held, self.stage.clone()));
        div()
            .id("crop")
            .test_support()
            .role(Role::Group)
            .aria_label(say::area(self.zoom()))
            .track_focus(&self.focus)
            .relative()
            .flex_1()
            .min_w_0()
            .h(high)
            .overflow_hidden()
            .bg(darkness())
            .on_mouse_down(MouseButton::Left, cx.listener(Self::take))
            .on_scroll(cx.listener(Self::roll))
            .on_key_down(cx.listener(Self::press))
            .children(picture)
            .children(self.hold.is_some().then(|| self.listen(cx)))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .child(round_corners(theme.radius, theme.background)),
            )
            .when(ring, |area| {
                let ring = div().absolute().inset_0().rounded(theme.radius);
                area.child(ring.border_2().border_color(theme.ring))
            })
            .into_any_element()
    }

    /// What friends will see, at the sizes they will see it.
    fn sample(&self, is_low: bool, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let one = |wide: f32| {
            let high = wide / self.frame.shape();
            let picture = self.piece.clone();
            let place = div().flex_none().w(dp(wide)).h(dp(high));
            match (picture, self.frame) {
                (Some(piece), frame) => place.child(paint::sample(piece, frame)),
                (None, Frame::Round) => place.rounded_full().bg(theme.muted),
                (None, Frame::Print) => place.bg(theme.muted),
            }
        };
        let samples = match self.frame {
            Frame::Round => {
                let large = one(if is_low { 84. } else { 112. });
                // In a low window there is no room for all of them.
                let small =
                    (!is_low).then(|| h_flex().gap(dp(14.)).child(one(44.)).child(one(28.)));
                let all = v_flex().items_center().gap(dp(16.));
                all.child(large).children(small)
            }
            Frame::Print => {
                let [around, below] = self.frame.paper();
                let wide = BESIDE / (1. + around * 2.);
                div()
                    .p(dp(wide * around))
                    .pb(dp(wide * below))
                    .rounded(px(4.))
                    .bg(white())
                    .shadow(vec![shade(cx)])
                    .child(one(wide))
            }
        };
        let words = div()
            .text_center()
            .text_size(dp(13.))
            .line_height(dp(18.))
            .text_color(theme.muted_foreground)
            .child(say::SAMPLE);
        v_flex()
            .id("crop-sample")
            .test_support()
            .flex_none()
            .w(dp(BESIDE))
            .items_center()
            .gap(dp(12.))
            .child(samples)
            .child(words)
            .into_any_element()
    }

    fn tools(&self, cx: &Context<Self>) -> AnyElement {
        let zoom = self.zoom();
        let tool = |id: &'static str, sign: IconName, words: &'static str| {
            Button::new(id)
                .active(gives_way)
                .size(dp(42.))
                .p_0()
                .child(Icon::from(sign).size(dp(19.)))
                .accessibility_label(words)
                .tooltip(words)
        };
        let nearer = |id, sign, words, times: f32| {
            let press = cx.listener(move |this, _, window, cx| {
                this.times(times, [0.; 2], window, cx);
            });
            tool(id, sign, words).ghost().on_click(press)
        };
        let farther = nearer("farther", IconName::ZoomOut, say::FARTHER, 1. / NEARER)
            .disabled(zoom <= *ZOOMS.start());
        let nearer =
            nearer("nearer", IconName::ZoomIn, say::NEARER, NEARER).disabled(zoom >= *ZOOMS.end());
        let turn = tool("turn", IconName::RotateCwSquare, say::TURN)
            .on_click(cx.listener(|this, _, _, cx| this.turn(1, cx)));
        let put_back = tool("put-back", IconName::Undo2, say::PUT_BACK)
            .disabled(!self.is_touched())
            .on_click(cx.listener(|this, _, window, cx| this.put_back(window, cx)));
        let slider = bare_slider(say::ZOOM, &self.zoom, cx);
        h_flex()
            .gap(dp(8.))
            .child(farther)
            .child(div().flex_1().min_w_0().child(slider))
            .child(nearer)
            .child(div().w(dp(8.)))
            .child(turn)
            .child(put_back)
            .into_any_element()
    }
}

/// Otherwise they would stay in the memory of the video card.
fn drop_images(source: Source, cx: &mut App) {
    // Not right now: the window may be busy with this very change.
    cx.defer(move |cx| {
        for image in source.images() {
            cx.drop_image(image, None);
        }
    });
}

impl Render for Crop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rem = window.rem_size();
        let [least, most] = HIGH.map(|high| dp(high).to_pixels(rem));
        let free = window.viewport_size().height - dp(self.around).to_pixels(rem);
        let high = free.clamp(least, most);
        let is_low = high < dp(230.).to_pixels(rem);
        let both = h_flex()
            .gap(dp(GAP))
            .child(self.area(high, window, cx))
            .child(self.sample(is_low, cx));
        v_flex().gap(dp(14.)).child(both).child(self.tools(cx))
    }
}
