//! What a room looks like: friends on tiles, and the way in and out.

use aravan_protocol::DeviceId;
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Context, Div, ElementId, FontWeight, Hsla, PathBuilder,
    Pixels, SharedString, SpringConfig, StyleRefinement, Window, canvas, div, point, px,
};

use super::{Event, Moment, RoomView, Tile, id};
use crate::guise::{Arena, Layer, REACH};
use crate::link::{Command, Room, Seat};
use crate::look::face::face;
use crate::look::signs::Emblem;
use crate::look::{self, BAR, Ground, dp, gives_way};
use crate::motion::{Motion, sprung};
use crate::options::Tab;
use crate::words::{self, room as say, screen};

const COME: SpringConfig = SpringConfig::new(210., 19., 1.);
const LEAVE: SpringConfig = SpringConfig::new(240., 26., 1.);
/// The face jumps out of nowhere, and more than once.
const POP: SpringConfig = SpringConfig::new(260., 12., 1.);
/// Does not swing: it would open a gap at the edge of the window.
const OPEN: SpringConfig = SpringConfig::new(300., 35., 1.);

const BETWEEN: f32 = 9.;
const HEAD: f32 = 40.;
const BUTTON: f32 = 48.;
/// Under the button, as everywhere at the bottom of the window.
const BOTTOM: f32 = 12.;
/// A lower tile is a row, and it is never lower than the least.
const TALL: f32 = 84.;
/// What the name takes from the bottom of a tile.
const NAME: f32 = 32.;
const LEAST: f32 = 40.;
/// One friend on a tile as high as the window would be lost there.
const MOST: f32 = 260.;
const NARROWEST: f32 = 76.;
/// What a button needs beside the name.
const ASIDE: f32 = 34.;
/// Of a small screen. Somebody may show a window of any shape.
const LOWEST: f32 = 80.;
const HIGHEST: f32 = 180.;

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    /// It is as high as this.
    Tall(f32),
    Row,
    /// One of those in the strip over the messages.
    Strip,
}

impl RoomView {
    pub(super) fn column(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let shape = match self.share(window, cx) {
            high if high < TALL => Shape::Row,
            high => Shape::Tall(high.min(MOST - BETWEEN)),
        };
        let tiles: Vec<_> = self.tiles.iter().collect();
        let tiles: Vec<_> = tiles
            .into_iter()
            .map(|tile| self.tile(tile, shape, cx))
            .collect();
        let nobody = tiles.is_empty().then(|| self.nobody(cx));
        let head = v_flex()
            .flex_none()
            .relative()
            .child(self.measure())
            .child(self.head(cx))
            .children(nobody);
        let tiles = v_flex()
            .id("tiles")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(tiles);
        let aside = match self.moments.since(&Moment::Opened, cx) {
            Some(seconds) => (super::WIDTH + 12.) * (1. - sprung(OPEN, seconds)),
            None => 0.,
        };
        let inside = v_flex()
            .size_full()
            .relative()
            .left(dp(aside))
            .pb(dp(BOTTOM))
            .child(head)
            .child(tiles)
            .children(self.small(window, cx))
            .child(self.foot(cx));
        self.whole(inside, cx)
    }

    pub(super) fn strip(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tiles: Vec<_> = self.tiles.iter().collect();
        let tiles: Vec<_> = tiles
            .into_iter()
            .map(|tile| self.tile(tile, Shape::Strip, cx))
            .collect();
        let air = look::air(cx);
        let words = v_flex()
            .relative()
            .flex_none()
            .w(dp(104.))
            .pr(dp(10.))
            .justify_center()
            .child(self.measure())
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.title()),
            )
            .child(
                div()
                    .text_size(dp(13.))
                    .text_color(air.muted)
                    .child(words::seated(self.people())),
            );
        let tiles = h_flex()
            .id("tiles")
            .flex_1()
            .min_w_0()
            .h_full()
            .items_stretch()
            .overflow_x_scroll()
            .children(tiles);
        let hold = self.has_to_hold().then(|| {
            let hold = div().w(dp(46.)).flex_1().flex().flex_col();
            hold.child(self.hold(false, cx).into_any_element())
        });
        let small = |button: Button| button.w(dp(46.)).flex_1();
        let buttons = v_flex()
            .flex_none()
            .gap(dp(6.))
            .children(hold)
            .children(self.screen(cx).map(small))
            .child(small(self.door(false, cx)))
            .children(self.cross(cx).map(small));
        let inside = h_flex()
            .size_full()
            .items_stretch()
            .child(words)
            .child(tiles)
            .children(self.small(window, cx))
            .child(buttons);
        self.whole(inside, cx)
    }

    fn whole(&self, inside: impl IntoElement, cx: &Context<Self>) -> AnyElement {
        let label = format!("{}, {}", self.title(), words::seated(self.people()));
        div()
            .id("room")
            .test_support()
            .aria_label(label)
            .size_full()
            .text_color(look::air(cx).text)
            .child(inside)
            .into_any_element()
    }

    /// Words lie right on the landscape, and it has to know where.
    fn measure(&self) -> impl IntoElement + use<> {
        let landscape = self.landscape.clone();
        let measure = move |bounds: Bounds<Pixels>, _: &mut Window, cx: &mut App| {
            // While the window is being drawn, nothing can ask to be redrawn.
            cx.defer(move |cx| {
                landscape.update(cx, |landscape, cx| landscape.hall(Some(bounds), cx));
            });
        };
        canvas(measure, |_, _, _, _| ()).absolute().inset(px(0.))
    }

    fn before_the_eyes(&self) -> Option<&Room> {
        self.rooms.iter().find(|room| Some(room.id) == self.open)
    }

    fn title(&self) -> SharedString {
        let name = self.before_the_eyes().map(|room| room.name.clone());
        name.unwrap_or_default().into()
    }

    fn people(&self) -> usize {
        let seats = self.tiles.iter().filter(|tile| !tile.gone);
        let mut people: Vec<_> = seats.map(|tile| tile.seat.user).collect();
        people.sort();
        people.dedup();
        people.len()
    }

    /// How high every tile would be, in points of the mockup.
    fn share(&self, window: &Window, cx: &App) -> f32 {
        let point = window.rem_size() / 15.;
        let height = window.viewport_size().height / point - 15. * BAR.0;
        let stage = self.stage_height(cx).map_or(0., |high| high + BETWEEN);
        let room = height - HEAD - BUTTON - BOTTOM - stage;
        room / self.tiles.len().max(1) as f32 - BETWEEN
    }

    fn stage_height(&self, cx: &App) -> Option<f32> {
        let shape = self.stage.as_ref()?.read(cx).shape();
        Some((super::WIDTH / shape).clamp(LOWEST, HIGHEST))
    }

    /// The screen that we watch, while the messages have their place back.
    fn small(&self, window: &Window, cx: &App) -> Option<Div> {
        let stage = self.stage.clone()?;
        let whole = StyleRefinement::default().size_full();
        let place = div().flex_none();
        let place = match super::is_beside(window) {
            true => {
                let place = place.w_full().h(dp(self.stage_height(cx)? + BETWEEN));
                place.pb(dp(BETWEEN))
            }
            false => {
                let wide = (super::STRIP * stage.read(cx).shape()).clamp(LOWEST, HIGHEST);
                place.h_full().w(dp(wide + 7.)).pr(dp(7.))
            }
        };
        Some(place.child(stage.cached(whole)))
    }

    fn head(&self, cx: &mut Context<Self>) -> Div {
        let air = look::air(cx);
        let emblem = self.before_the_eyes().map(|room| {
            let emblem = Emblem {
                look: room.look,
                for_voice: true,
                ground: Ground::Air,
                usual: air.muted,
            };
            emblem.draw("room-sign", 20., cx)
        });
        h_flex()
            .h(dp(HEAD))
            .pl(dp(4.))
            .gap(dp(10.))
            .children(emblem)
            .child(
                div()
                    .id("room-name")
                    .test_support()
                    .min_w_0()
                    .truncate()
                    .text_size(dp(19.))
                    .font_weight(FontWeight(650.))
                    .child(self.title()),
            )
            .child(
                div()
                    .flex_1()
                    .text_size(dp(14.))
                    .text_color(air.muted)
                    // There is no room for words beside the name.
                    .children((self.people() > 0).then(|| self.people().to_string())),
            )
            .child(self.tuner(cx).size(dp(32.)))
            .children(self.cross(cx).map(|cross| cross.size(dp(32.))))
    }

    fn tuner(&self, cx: &mut Context<Self>) -> Button {
        let air = look::air(cx);
        Button::new("sound")
            .active(gives_way)
            .custom(air.button(cx))
            .icon(IconName::SlidersHorizontal)
            .accessibility_label(words::options::tab(Tab::Sound))
            .tooltip(words::options::tab(Tab::Sound))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Sound)))
    }

    /// The room where the person sits stays before their eyes.
    fn cross(&self, cx: &mut Context<Self>) -> Option<Button> {
        let air = look::air(cx);
        (self.open != self.own()).then(|| {
            Button::new("close-room")
                .active(gives_way)
                .custom(air.button(cx))
                .icon(IconName::X)
                .accessibility_label(say::CLOSE)
                .tooltip(say::CLOSE)
                .on_click(cx.listener(|this, _, _, cx| this.close(cx)))
        })
    }

    fn nobody(&self, cx: &Context<Self>) -> Div {
        div()
            .px(dp(4.))
            .pb(dp(8.))
            .line_height(dp(21.))
            .text_color(look::air(cx).muted)
            .child(say::NOBODY)
    }

    fn foot(&self, cx: &mut Context<Self>) -> Div {
        let hold = self.has_to_hold().then(|| {
            let hold = self.hold(true, cx);
            div().flex().h(dp(BUTTON)).child(hold)
        });
        v_flex().flex_none().gap(dp(BETWEEN)).children(hold).child(
            h_flex()
                .gap(dp(BETWEEN))
                .child(self.door(true, cx).h(dp(BUTTON)).flex_1())
                .children(self.screen(cx).map(|screen| screen.size(dp(BUTTON)))),
        )
    }

    /// The way in or the way out.
    fn door(&self, words: bool, cx: &mut Context<Self>) -> Button {
        let air = look::air(cx);
        let inside = self.own().is_some() && self.own() == self.open;
        let (id, icon, label) = match inside {
            true => ("leave", IconName::PhoneOff, say::LEAVE),
            false if self.entering == self.open => ("enter", IconName::Mic, say::ENTERING),
            false if self.own().is_some() => ("enter", IconName::Mic, say::MOVE),
            false => ("enter", IconName::Mic, say::ENTER),
        };
        let (back, ink) = match inside {
            true => (air.danger, air.on_danger),
            false => (air.accent, air.on_accent),
        };
        solid(id, (back, ink), cx)
            .accessibility_label(label)
            .child(
                h_flex()
                    .gap(dp(9.))
                    .font_weight(FontWeight::BOLD)
                    .child(Icon::from(icon).size(dp(18.)))
                    .children(words.then_some(label)),
            )
            .when(!words, |button| button.tooltip(label))
            .on_click(cx.listener(move |this, click: &ClickEvent, _, cx| {
                if click.click_count() > 1 {
                    // The way in stands where the way out was a moment ago.
                    return;
                }
                match (inside, this.open) {
                    (true, _) => this.leave(),
                    (false, Some(room)) => this.enter(room, cx),
                    _ => {}
                }
            }))
    }

    /// Shows the own screen, or stops showing it.
    fn screen(&self, cx: &mut Context<Self>) -> Option<Button> {
        let own = self.voice.as_ref()?.own()?;
        if Some(own.room) != self.open {
            return None;
        }
        let air = look::air(cx);
        let (icon, label, back, ink) = match own.shows.is_some() {
            true => (
                IconName::ScreenShareOff,
                screen::STOP,
                air.accent,
                air.on_accent,
            ),
            false => (IconName::ScreenShare, screen::SHOW, air.hover, air.text),
        };
        let shows = own.shows.is_some();
        let button = solid("screen", (back, ink), cx)
            .child(Icon::from(icon).size(dp(18.)))
            .accessibility_label(label)
            .tooltip(label);
        Some(
            button.on_click(cx.listener(move |this, _, window, cx| match shows {
                true => this.send(Command::StopScreen),
                false => this.choose_a_screen(window, cx),
            })),
        )
    }

    // ---------- tiles ----------

    /// How much of its place a tile takes, a little more than 1 on the way.
    fn size_of(&self, tile: &Tile, cx: &App) -> f32 {
        let device = tile.seat.device;
        let since = |moment| self.moments.since(&moment, cx);
        match tile.gone {
            true => since(Moment::Left(device)).map_or(0., |s| 1. - sprung(LEAVE, s)),
            false => since(Moment::Came(device)).map_or(1., |s| sprung(COME, s)),
        }
        .max(0.)
    }

    fn tile(&self, tile: &Tile, shape: Shape, cx: &mut Context<Self>) -> AnyElement {
        let seat = &tile.seat;
        let size = self.size_of(tile, cx);
        let loudness = self.loudness(seat.device);
        let faces = self.faces.read(cx);
        let (picture, guise) = (faces.of(seat.user), faces.guise(seat.user));
        let (wall, floor) = look::tile(guise.own());
        let round = cx.theme().radius + px(2.);
        let lively = self.motion(cx) == Motion::All;
        let light = look::air(cx).text;
        let finery = faces.finery().clone();
        let seen = (2. * size).min(1.);
        // It jumps out when its owner comes.
        let since = self.moments.since(&Moment::Came(seat.device), cx);
        let there = since.map_or(1., |s| 0.2 + 0.8 * sprung(POP, s));
        let face = |points: f32| {
            let face = face_of(picture.clone(), points);
            let frame = (guise.frame, guise.colours);
            let face = finery.framed(face, frame, Layer::Room, seen).size_full();
            let face = speaking(face, points * there, loudness, lively, light);
            let place = h_flex().flex_none().size(dp(points)).justify_center();
            place.child(face)
        };
        let name = h_flex()
            .id(id("name", &seat.device.0))
            .test_support()
            .min_w_0()
            .gap(dp(7.))
            .text_size(dp(14.))
            .font_weight(FontWeight(650.))
            .child(div().min_w_0().truncate().child(self.name_of(seat.user)))
            .children(silence(seat));
        let volume = (seat.user != self.me).then(|| self.volume(seat, cx));
        let film = self.film(seat, shape, cx);
        let aside = film.as_ref().map_or(0., |_| ASIDE);
        let inside = match shape {
            Shape::Row => h_flex()
                .size_full()
                .px(dp(10.))
                .gap(dp(10.))
                .child(face(28.))
                .child(name.flex_1())
                .children(film)
                .children(volume),
            Shape::Tall(_) | Shape::Strip => {
                let (high, left, right) = match shape {
                    Shape::Tall(high) => (high, 13., 7.),
                    _ => (super::STRIP, 9., 5.),
                };
                let (points, below) = over_the_name(high);
                let middle = h_flex().size_full().justify_center().pb(dp(below)).child(
                    div()
                        .id(id("face", &seat.device.0))
                        .test_support()
                        .child(face(points)),
                );
                let volume =
                    volume.map(|volume| div().absolute().top(dp(6.)).right(dp(6.)).child(volume));
                let bottom = h_flex()
                    .absolute()
                    .left(dp(left))
                    .right(dp(right))
                    .bottom(dp(right - 1.))
                    .h(dp(28.))
                    .gap(dp(6.))
                    .child(name.flex_1())
                    .children(film);
                let all = div().size_full().child(middle).child(bottom);
                all.children(volume)
            }
        };
        let ring = (loudness > 0.01).then(|| {
            let colour = look::air(cx).accent.opacity((loudness * 2.6).min(1.));
            div()
                .id(id("ring", &seat.device.0))
                .test_support()
                .absolute()
                .inset(px(0.))
                .rounded(round)
                .border(dp(3.))
                .border_color(colour)
        });
        let drawn = div()
            .id(id("tile", &seat.device.0))
            .test_support()
            .aria_label(self.label(seat))
            .group("tile")
            .relative()
            .size_full()
            .overflow_hidden()
            .rounded(round)
            .bg(wall)
            .text_color(look::air(cx).text)
            .child(ground(floor, round))
            .child(finery.arena(Layer::Room, Arena::Tile(seat.device), round))
            .child(inside)
            .children(ring);
        let place = div().flex_none().opacity(seen);
        let place = match shape {
            Shape::Strip => place
                .h_full()
                .min_w(dp((NARROWEST + aside) * size))
                .pr(dp(7. * size)),
            _ => place
                .w_full()
                .min_h(dp((LEAST + BETWEEN) * size))
                .max_h(dp(MOST))
                .pb(dp(BETWEEN * size))
                // Whoever leaves steps back.
                .px(dp(20. * (1. - size).max(0.))),
        };
        grown(place, size).child(drawn).into_any_element()
    }

    /// About the screen of this friend, or about those who watch the own one.
    fn film(&self, seat: &Seat, shape: Shape, cx: &mut Context<Self>) -> Option<AnyElement> {
        seat.shows?;
        let device = seat.device;
        if self.voice.as_ref()?.device == device {
            return Some(self.audience(shape, cx));
        }
        let words = |what: &'static str| matches!(shape, Shape::Tall(_)).then_some(what);
        let film = if self.own() != Some(seat.room) {
            let come =
                |window: &mut Window, cx: &mut App| Tooltip::new(screen::COME_IN).build(window, cx);
            quiet(IconName::Monitor, None)
                .id(id("shows", &device.0))
                .tooltip(come)
                .into_any_element()
        } else if self.watched == Some(device) {
            // In the strip there is little place, and the screen is close by.
            if shape == Shape::Strip {
                return None;
            }
            quiet(IconName::Eye, words(screen::WATCHED)).into_any_element()
        } else {
            self.watch(device, words(screen::WATCH), cx)
                .into_any_element()
        };
        Some(film)
    }

    fn watch(
        &self,
        device: DeviceId,
        words: Option<&'static str>,
        cx: &mut Context<Self>,
    ) -> Button {
        let air = look::air(cx);
        let inside = h_flex()
            .gap(dp(6.))
            .text_size(dp(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(Icon::from(IconName::Monitor).size(dp(15.)))
            .children(words);
        solid(id("watch", &device.0), (air.accent, air.on_accent), cx)
            .accessibility_label(screen::WATCH)
            .when(words.is_none(), |button| button.tooltip(screen::WATCH))
            .h(dp(28.))
            .px(dp(if words.is_some() { 11. } else { 7. }))
            .rounded(px(99.))
            .child(inside)
            .on_click(cx.listener(move |this, _, _, _| this.send(Command::Watch(Some(device)))))
    }

    fn audience(&self, shape: Shape, cx: &Context<Self>) -> AnyElement {
        let count = self.viewers.len();
        let label = match count {
            0 => screen::NOT_WATCHED.into(),
            _ => screen::watched(count),
        };
        let viewers = self.viewers.iter();
        let viewers = viewers.map(|it| screen::viewer(&self.name_of(it.user), it.picture));
        let about = SharedString::from(viewers.collect::<Vec<_>>().join("\n"));
        let words = match (shape, count) {
            (Shape::Tall(_), 0) => screen::NOBODY.into(),
            (Shape::Tall(_), _) => label.clone(),
            _ => count.to_string(),
        };
        pill(cx)
            .id("viewers")
            .test_support()
            .aria_label(label)
            .aria_description(about.clone())
            .child(Icon::from(IconName::Eye).size(dp(15.)))
            .child(words)
            .when(count > 0, |pill| {
                pill.tooltip(move |window, cx| Tooltip::new(about.clone()).build(window, cx))
            })
            .into_any_element()
    }

    fn label(&self, seat: &Seat) -> String {
        let mut label = self.name_of(seat.user).to_string();
        let silence = match (seat.deaf, seat.muted) {
            (true, _) => Some(say::IS_DEAF),
            (_, true) => Some(say::IS_MUTED),
            _ => None,
        };
        let film = seat.shows.map(|_| screen::IS_SHOWN);
        for what in silence.into_iter().chain(film) {
            label.push_str(", ");
            label.push_str(what);
        }
        label
    }
}

/// A button of this colour, as the landscape would shine through one of the
/// kit.
fn solid(id: impl Into<ElementId>, (back, ink): (Hsla, Hsla), cx: &App) -> Button {
    let paint = ButtonCustomVariant::new(cx)
        .color(back)
        .foreground(ink)
        .hover_foreground(ink)
        .hover(back.opacity(back.a * 0.88))
        .active(back.opacity(back.a * 0.76));
    Button::new(id)
        .active(gives_way)
        .custom(paint)
        .bg(back)
        .rounded(cx.theme().radius + px(2.))
}

/// How large a face is on a tile of this height, and how far from its bottom
/// it stays, so that the frame does not touch the name.
fn over_the_name(high: f32) -> (f32, f32) {
    let points = ((high - NAME) / REACH).clamp(28., 64.);
    let below = 2. * NAME + points * REACH - high;
    (points, below.max(12.))
}

/// Takes such a part of the free room.
fn grown(mut place: Div, share: f32) -> Div {
    let style = place.style();
    style.flex_grow = Some(share);
    style.flex_basis = Some(px(0.).into());
    place
}

fn face_of(picture: std::sync::Arc<gpui_kit::RenderImage>, points: f32) -> gpui_kit::Img {
    face(picture, points).size_full()
}

/// The face moves with the voice, and the voice is seen around it.
fn speaking(face: Div, points: f32, loudness: f32, lively: bool, light: Hsla) -> Div {
    let voice = if lively { loudness } else { 0. };
    let up = 7. * voice * points / 64.;
    let circle = |more: f32| {
        let aside = dp(-more);
        let circle = div().absolute().left(aside).top(dp(-more - up));
        circle.size(dp(points + 2. * more)).rounded_full()
    };
    let halo = |width: f32, dense: f32| {
        let width = width * voice * points / 64.;
        circle(width).bg(light.opacity(dense))
    };
    div()
        .relative()
        .flex_none()
        .size(dp(points))
        .when(voice > 0.01, |place| {
            place.child(halo(30., 0.1)).child(halo(15., 0.2))
        })
        .child(circle(0.045 * points * voice).child(face))
}

/// Lies on a tile. Its words are read on every rug.
fn pill(cx: &App) -> Div {
    let air = look::air(cx);
    plain_pill().bg(air.accent).text_color(air.on_accent)
}

/// Nothing that one could press.
fn quiet(icon: IconName, words: Option<&'static str>) -> Div {
    plain_pill()
        .bg(look::curtain().opacity(0.4))
        .child(Icon::from(icon).size(dp(15.)))
        .children(words)
}

fn plain_pill() -> Div {
    h_flex()
        .flex_none()
        .h(dp(28.))
        .px(dp(10.))
        .gap(dp(6.))
        .rounded_full()
        .text_size(dp(13.))
        .font_weight(FontWeight::SEMIBOLD)
}

/// Why nobody hears them.
fn silence(seat: &Seat) -> Option<impl IntoElement + use<>> {
    let icon = match (seat.deaf, seat.muted) {
        (true, _) => IconName::HeadphoneOff,
        (_, true) => IconName::MicOff,
        _ => return None,
    };
    Some(div().flex_none().child(Icon::from(icon).size(dp(15.))))
}

/// The floor on which the friend stands: its far edge is round, and its
/// corners are those of the tile.
pub fn ground(colour: Hsla, round: Pixels) -> impl IntoElement {
    let paint = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
        let (size, start) = (bounds.size, bounds.origin);
        let round = round.min(size.height / 3.).min(size.width / 2.);
        let at = |x: Pixels, y: Pixels| start + point(x, y);
        let (width, height) = (size.width, size.height);
        let mut path = PathBuilder::fill();
        path.move_to(at(px(0.), height * 0.7));
        path.curve_to(at(width, height * 0.7), at(width / 2., height * 0.52));
        let corner = point(round, round);
        path.line_to(at(width, height - round));
        path.arc_to(corner, px(0.), false, true, at(width - round, height));
        path.line_to(at(round, height));
        path.arc_to(corner, px(0.), false, true, at(px(0.), height - round));
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, colour);
        }
    };
    canvas(|_, _, _| (), paint).absolute().inset(px(0.))
}
