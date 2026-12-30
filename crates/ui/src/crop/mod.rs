//! Cutting a picture. The frame stands still, and the person moves the picture
//! under it, brings it nearer and turns it.

mod asks;
mod cut;
mod source;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, BorderStyle, Bounds, Context, Corners, CursorStyle, DispatchPhase, Edges, Entity,
    FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, RenderImage, Role, ScrollDelta, ScrollEvent, Subscription, Window, black, canvas, div,
    point, px, quad, size, transparent_black, white,
};
use image::RgbaImage;

use crate::controls::slider;
use crate::look::face::{SENT, shown};
use crate::look::{darkness, dp, gives_way};
use crate::scene::round_corners;
use crate::stories::{PAPER, PRINT};
use crate::words::crop as say;

pub use asks::ask;
use cut::{Cut, Shapes, ZOOMS};
pub use source::Source;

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

/// The picture under the frame, and below it what turns it and brings it
/// nearer.
pub struct Crop {
    piece: Option<Piece>,
    frame: Frame,
    /// How many quarters it was turned by.
    turns: usize,
    /// What else is in the dialog, in points.
    around: f32,
    /// Where the frame is in the window.
    place: Rc<Cell<Bounds<Pixels>>>,
    /// Where the hand that holds the picture was the last time.
    hand: Option<Point<Pixels>>,
    zoom: Entity<SliderState>,
    focus: FocusHandle,
    _sliding: Subscription,
}

/// In points.
const HIGH: [f32; 2] = [170., 300.];
/// Between the frame and the edge.
const ASIDE: f32 = 14.;
/// One press of an arrow, in frames.
const STEP: f32 = 0.03;
/// One turn of the wheel.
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
            place: Rc::default(),
            hand: None,
            zoom,
            focus: cx.focus_handle().tab_stop(true),
            _sliding: sliding,
        }
    }

    pub fn show(&mut self, piece: Piece, window: &mut Window, cx: &mut Context<Self>) {
        let zoom = piece.cut.zoom();
        if let Some(old) = self.piece.replace(piece) {
            drop_images(old.source, cx);
        }
        (self.turns, self.hand) = (0, None);
        self.tell_slider(zoom, window, cx);
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        if let Some(old) = self.piece.take() {
            drop_images(old.source, cx);
        }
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
            piece.cut = Cut::whole();
        }
        let old = std::mem::replace(&mut piece.source, better);
        drop_images(old, cx);
        cx.notify();
    }

    pub fn piece(&self) -> Option<&Piece> {
        self.piece.as_ref()
    }

    fn shapes(&self) -> Option<Shapes> {
        Some(Shapes {
            picture: self.piece.as_ref()?.source.shape(),
            frame: self.frame.shape(),
        })
    }

    fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(Cut, Shapes) -> Cut) {
        let shapes = self.shapes();
        if let (Some(piece), Some(shapes)) = (&mut self.piece, shapes) {
            piece.cut = change(piece.cut, shapes);
            cx.notify();
        }
    }

    fn come_nearer(&mut self, zoom: f32, there: [f32; 2], cx: &mut Context<Self>) {
        self.change(cx, |cut, shapes| cut.zoomed(zoom, there, shapes));
    }

    /// So many times nearer than now.
    fn times(&mut self, times: f32, there: [f32; 2], window: &mut Window, cx: &mut Context<Self>) {
        let Some(piece) = &self.piece else { return };
        let zoom = (piece.cut.zoom() * times).clamp(*ZOOMS.start(), *ZOOMS.end());
        self.come_nearer(zoom, there, cx);
        self.tell_slider(zoom, window, cx);
    }

    fn tell_slider(&self, zoom: f32, window: &mut Window, cx: &mut Context<Self>) {
        let value = (zoom * 100.).round();
        self.zoom
            .update(cx, |slider, cx| slider.set_value(value, window, cx));
    }

    fn turn(&mut self, cx: &mut Context<Self>) {
        let Some(piece) = &mut self.piece else {
            return;
        };
        let turned = piece.source.turned();
        let old = std::mem::replace(&mut piece.source, turned);
        self.turns += 1;
        drop_images(old, cx);
        self.change(cx, Cut::turned);
    }

    /// From the middle of the frame, in frames.
    fn off_the_middle(&self, place: Point<Pixels>) -> [f32; 2] {
        let frame = self.place.get();
        let far = place - frame.center();
        [far.x / frame.size.width, far.y / frame.size.height].map(finite)
    }

    fn take(&mut self, press: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.hand = Some(press.position);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn pull(&mut self, to: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(from) = self.hand.replace(to) {
            let size = self.place.get().size;
            let by = [(to.x - from.x) / size.width, (to.y - from.y) / size.height].map(finite);
            self.change(cx, |cut, shapes| cut.pulled(by, shapes));
        }
    }

    fn roll(&mut self, wheel: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let turned = match wheel.delta {
            ScrollDelta::Lines(lines) => lines.y / LINES_OF_WHEEL,
            ScrollDelta::Pixels(pixels) => f32::from(pixels.y) / 60.,
        };
        let there = self.off_the_middle(wheel.position);
        self.times(NEARER.powf(turned.clamp(-1., 1.)), there, window, cx);
        // The dialog under it may scroll as well.
        cx.stop_propagation();
    }

    fn press(&mut self, press: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The frame goes there, so the picture goes back.
        let by = match press.keystroke.key.as_str() {
            "left" => [STEP, 0.],
            "right" => [-STEP, 0.],
            "up" => [0., STEP],
            "down" => [0., -STEP],
            "=" | "+" => return self.times(NEARER, [0.; 2], window, cx),
            "-" => return self.times(1. / NEARER, [0.; 2], window, cx),
            _ => return,
        };
        cx.stop_propagation();
        self.change(cx, |cut, shapes| cut.pulled(by, shapes));
    }

    /// While the hand holds the picture, it may go anywhere in the window.
    fn listen(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let crop = cx.weak_entity();
        let listen = move |_: Bounds<Pixels>, (): (), window: &mut Window, _: &mut App| {
            let pulled = crop.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    let _ = pulled.update(cx, |this, cx| {
                        if event.pressed_button == Some(MouseButton::Left) {
                            return this.pull(event.position, cx);
                        }
                        // It was let go outside the window.
                        this.hand = None;
                        cx.notify();
                    });
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    let _ = crop.update(cx, |this, cx| {
                        this.hand = None;
                        cx.notify();
                    });
                }
            });
        };
        canvas(|_, _, _| (), listen).size_0()
    }

    fn view(&self, piece: Piece) -> impl IntoElement + use<> {
        let (frame, place) = (self.frame, self.place.clone());
        let shapes = Shapes {
            picture: piece.source.shape(),
            frame: frame.shape(),
        };
        let measure = move |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| {
            let aside = dp(ASIDE).to_pixels(window.rem_size()) * 2.;
            let room = bounds.size.map(|side| (side - aside).max(px(1.)));
            let [around, below] = frame.paper();
            let shape = frame.shape();
            let wide =
                (room.width / (1. + around * 2.)).min(room.height / (1. / shape + around + below));
            let middle = point(
                bounds.center().x,
                bounds.center().y - wide * (below - around) / 2.,
            );
            let there = Bounds::centered_at(middle, size(wide, wide / shape));
            place.set(there);
            there
        };
        let paint = move |bounds: Bounds<Pixels>,
                          there: Bounds<Pixels>,
                          window: &mut Window,
                          _: &mut App| {
            let (corner, sides) = piece.cut.picture(shapes);
            let whole = Bounds::new(
                there.origin + point(there.size.width * corner[0], there.size.height * corner[1]),
                size(there.size.width * sides[0], there.size.height * sides[1]),
            );
            let wide = f32::from(whole.size.width) * window.scale_factor();
            let image = piece.source.at(wide);
            // It only fails when the video card has no room for it.
            let _ = window.paint_image(bounds, whole, Corners::default(), image, 0, false);
            let round = match frame {
                Frame::Round => there.size.width / 2.,
                Frame::Print => px(0.),
            };
            // One border, as wide as it takes to darken everything around.
            let far = bounds.size.width + bounds.size.height;
            window.paint_quad(quad(
                there.dilate(far),
                round + far,
                transparent_black(),
                far,
                black().opacity(0.62),
                BorderStyle::Solid,
            ));
            let [around, below] = frame.paper().map(|edge| there.size.width * edge);
            let edges = Edges {
                bottom: below.max(px(2.)),
                ..Edges::all(around.max(px(2.)))
            };
            let paper = Bounds::from_corners(
                there.origin - point(edges.left, edges.top),
                there.bottom_right() + point(edges.right, edges.bottom),
            );
            window.paint_quad(quad(
                paper,
                round + edges.top,
                transparent_black(),
                edges,
                white(),
                BorderStyle::Solid,
            ));
        };
        canvas(measure, paint).size_full()
    }
}

/// Before it is drawn, the frame has no size.
fn finite(part: f32) -> f32 {
    if part.is_finite() { part } else { 0. }
}

/// Otherwise they would stay in the memory of the video card.
fn drop_images(source: Source, cx: &mut App) {
    let images: Vec<Arc<RenderImage>> = source.images();
    // Not right now: the window may be busy with this very change.
    cx.defer(move |cx| {
        for image in images {
            cx.drop_image(image, None);
        }
    });
}

impl Render for Crop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let rem = window.rem_size();
        let [least, most] = HIGH.map(|high| dp(high).to_pixels(rem));
        let free = window.viewport_size().height - dp(self.around).to_pixels(rem);
        let is_focused = self.focus.is_focused(window);
        let ring = is_focused && window.last_input_was_keyboard();
        let cursor = match self.hand {
            Some(_) => CursorStyle::ClosedHand,
            None => CursorStyle::OpenHand,
        };
        let zoom = self.piece.as_ref().map_or(1., |piece| piece.cut.zoom());
        let area = div()
            .id("crop")
            .test_support()
            .role(Role::Group)
            .aria_label(say::area(zoom))
            .track_focus(&self.focus)
            .relative()
            .w_full()
            .h(free.clamp(least, most))
            .overflow_hidden()
            .bg(darkness())
            .cursor(cursor)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::take))
            .on_scroll(cx.listener(Self::roll))
            .on_key_down(cx.listener(Self::press))
            .children(self.piece.clone().map(|piece| self.view(piece)))
            .children(self.hand.is_some().then(|| self.listen(cx)))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .child(round_corners(theme.radius, theme.background)),
            )
            .when(ring, |area| {
                let ring = div().absolute().inset_0().rounded(theme.radius);
                area.child(ring.border_2().border_color(theme.ring))
            });
        let turn = Button::new("turn")
            .active(gives_way)
            .size(dp(42.))
            .p_0()
            .child(Icon::from(IconName::RotateCwSquare).size(dp(19.)))
            .accessibility_label(say::TURN)
            .tooltip(say::TURN)
            .on_click(cx.listener(|this, _, _, cx| this.turn(cx)));
        let nearer = slider(say::NEARER, say::times(zoom), &self.zoom, cx);
        v_flex()
            .gap(dp(14.))
            .child(area)
            .child(h_flex().gap(dp(16.)).child(nearer).child(turn))
    }
}
