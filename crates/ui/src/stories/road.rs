//! Events are stops on the way of the caravan. One of them is in the middle,
//! and the landscape outside the window is the one of its place.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use aravan_protocol::{BlobHash, EventId};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Context, DispatchPhase, FontWeight, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, RenderImage, Role, ScrollDelta,
    ScrollEvent, SharedString, Size, Window, canvas, div, img, px, relative, white,
};
use jiff::ZonedDateTime;

use super::days::{self, Stop};
use super::event::{count, hour_of, place_of, who};
use super::months::months;
use super::pile::{self, EDGE, PAPER, PILE, Piles};
use super::{Stories, when};
use crate::link::{Album, Photo};
use crate::look::{self, dp, solid};
use crate::motion::{Motion, slide};
use crate::pictures::{Shown, small_of};
use crate::scene::Vista;
use crate::words::stories as say;

/// How far one stop is from the next one. Everything here is in points.
const APART: f32 = 380.;
/// In a narrower window they are closer, and the photos of one lie over those
/// of its neighbours. If it is even less than this, only the one in the middle
/// has a name.
const NAMED: f32 = 290.;
const CLOSEST: f32 = 70.;
const WORDS: f32 = 128.;
/// In a narrower window the arrows would lie on the photos.
const ROOMY: f32 = 560.;
/// Those beside the middle are smaller and pale.
const SMALL: f32 = 0.72;
const PALE: f32 = 0.62;
/// The line of months, and how far it is from the edges.
const LINE: f32 = 54.;
const ASIDE: f32 = 16.;
const INSIDE: f32 = 26.;
const FACE: f32 = 24.;
/// A press that has moved so far is not a click.
const PULLED: f32 = 5.;
/// The road may be pulled so far beyond its end, in stops.
const BEYOND: f32 = 0.3;
/// How far a wheel has to be turned for the next stop, and how long it rests
/// after that: one turn is many events.
const TURN: f32 = 40.;
const LINE_OF_WHEEL: f32 = 40.;
const REST: Duration = Duration::from_millis(380);

#[derive(Default)]
pub struct Road {
    stops: Vec<Stop>,
    /// Which of them is in the middle.
    here: usize,
    hand: Option<Hand>,
    /// The last press has pulled the road, so it was not a click.
    was_pulled: bool,
    wheel: Wheel,
    pub(super) piles: Piles,
    /// Where the line of months is in the window.
    line: Rc<Cell<Bounds<Pixels>>>,
}

/// The mouse holds the road.
struct Hand {
    from: Pixels,
    /// How far it has gone, in stops.
    gone: f32,
}

#[derive(Default)]
struct Wheel {
    turned: f32,
    last: Option<Instant>,
}

impl Road {
    /// Whatever has changed in the album, the person stays where they are.
    pub fn fill(&mut self, album: &Album) {
        let here = self.stops.get(self.here).map(|stop| stop.id);
        self.stops = days::road(album);
        let known = self.stops.iter().position(|stop| Some(stop.id) == here);
        let last = self.stops.len().saturating_sub(1);
        self.here = match here {
            Some(_) => known.unwrap_or(self.here.min(last)),
            None => last,
        };
    }

    pub fn is_empty(&self) -> bool {
        self.stops.is_empty()
    }

    pub fn stops(&self) -> impl Iterator<Item = &Stop> {
        self.stops.iter()
    }

    /// The last event.
    pub fn go_to_the_end(&mut self) {
        self.here = self.stops.len().saturating_sub(1);
    }

    /// `false` if there is no such event.
    pub fn go_to(&mut self, story: EventId) -> bool {
        let stop = self.stops.iter().position(|stop| stop.id == story);
        self.here = stop.unwrap_or(self.here);
        stop.is_some()
    }

    /// Its number and the event, or where the hand has pulled it to.
    pub fn middle(&self) -> Option<(usize, &Stop)> {
        let middle = self.aim().round() as usize;
        Some((middle, self.stops.get(middle)?))
    }

    fn aim(&self) -> f32 {
        let last = self.stops.len().saturating_sub(1) as f32;
        let gone = self.hand.as_ref().map_or(0., |hand| hand.gone);
        (self.here as f32 - gone).clamp(-BEYOND, last + BEYOND)
    }

    /// `false` if the road ends here.
    fn step(&mut self, forward: bool) -> bool {
        let next = match forward {
            true => self.here + 1,
            false => self.here.wrapping_sub(1),
        };
        let is_there = next < self.stops.len();
        self.here = if is_there { next } else { self.here };
        is_there
    }
}

impl Wheel {
    /// Whether it is time for the next stop, and whether forward.
    fn turn(&mut self, delta: ScrollDelta, now: Instant) -> Option<bool> {
        let [x, y] = match delta {
            ScrollDelta::Lines(lines) => [lines.x, lines.y].map(|lines| lines * LINE_OF_WHEEL),
            ScrollDelta::Pixels(pixels) => [pixels.x.into(), pixels.y.into()],
        };
        let turned = if x.abs() > y.abs() { x } else { y };
        if self.last.is_some_and(|last| now - last < REST) {
            self.turned = 0.;
            return None;
        }
        self.turned += turned;
        if self.turned.abs() < TURN {
            return None;
        }
        let forward = self.turned < 0.;
        (self.turned, self.last) = (0., Some(now));
        Some(forward)
    }
}

/// How the road lies in the window. In pixels, but `scale` is in piles.
struct Lie {
    room: Size<Pixels>,
    point: Pixels,
    apart: Pixels,
    scale: f32,
    /// What is in the middle, between two stops as well.
    at: f32,
}

impl Stories {
    fn walk_to(&mut self, stop: usize, cx: &mut Context<Self>) {
        self.road.here = stop.min(self.road.stops.len().saturating_sub(1));
        cx.notify();
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.road.step(forward) {
            cx.notify();
        }
    }

    /// `false` if this key means nothing here.
    pub fn walk_by_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        match key {
            "left" => self.step(false, cx),
            "right" => self.step(true, cx),
            "home" => self.walk_to(0, cx),
            "end" => self.walk_to(usize::MAX, cx),
            "enter" => {
                let story = self.road.middle().map(|(_, stop)| stop.id);
                self.open_event(story, cx);
            }
            _ => return false,
        }
        true
    }

    pub fn road(
        &mut self,
        album: &Album,
        room: Size<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let aim = self.road.aim();
        let calm = look::taste(cx).motion.allowed(cx) != Motion::All;
        let at = slide("road-at", aim, window, cx);
        let point = dp(1.).to_pixels(window.rem_size());
        let high = (room.height / point - LINE - ASIDE).max(0.);
        let scale = ((high - WORDS) / PILE[1]).clamp(0.4, 1.25);
        // The neighbours are seen whole.
        let half = PILE[0] * scale * SMALL / 2.;
        let apart = room.width / point / 2. - half - ASIDE;
        let lie = Lie {
            room,
            point,
            apart: point * apart.clamp(CLOSEST, APART),
            scale,
            at: if calm { aim } else { at },
        };
        let reach = room.width / lie.apart / 2.;
        let seen = (0..self.road.stops.len()).filter(|n| (*n as f32 - lie.at).abs() < reach);
        let seen: Vec<_> = seen.collect();
        let stories: Vec<_> = seen.iter().map(|n| self.road.stops[*n].id).collect();
        self.road.piles.keep(&stories, cx);
        // The one in the middle is needed first.
        let mut first = seen.clone();
        first.sort_by_key(|n| n.abs_diff(aim.round() as usize));
        let wide = lie.wide_pile(window);
        for stop in &first {
            self.print(album, *stop, wide, cx);
        }
        // The one in the middle lies above the others.
        first.reverse();
        let stops = first.into_iter().map(|n| self.stop(album, n, &lie, cx));
        let stops: Vec<_> = stops.collect();
        let is_roomy = room.width / point > ROOMY;
        let arrows = [false, true].map(|forward| self.arrow(forward, cx));
        let way = div()
            .id("road")
            .role(Role::Group)
            .test_support()
            .aria_label(say::WAY)
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::take))
            .on_scroll(cx.listener(|this, wheel: &ScrollEvent, _, cx| {
                let now = cx.background_executor().now();
                if let Some(forward) = this.road.wheel.turn(wheel.delta, now) {
                    this.step(forward, cx);
                }
            }))
            .children(stops)
            .children(arrows.into_iter().flatten().filter(|_| is_roomy))
            .children(self.road.hand.is_some().then(|| self.pull(lie.apart, cx)));
        v_flex()
            .flex_1()
            .min_h_0()
            .child(way)
            .child(self.months(album, room.width / point, cx))
            .into_any_element()
    }

    fn take(&mut self, press: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let from = press.position.x;
        self.road.hand = Some(Hand { from, gone: 0. });
        self.road.was_pulled = false;
        cx.notify();
    }

    /// While the mouse holds the road, it may go anywhere in the window.
    fn pull(&self, apart: Pixels, cx: &Context<Self>) -> impl IntoElement + use<> {
        let stories = cx.weak_entity();
        let listen = move |_: Bounds<Pixels>, (): (), window: &mut Window, _: &mut App| {
            let pulled = stories.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let _ = pulled.update(cx, |this, cx| {
                    if event.pressed_button != Some(MouseButton::Left) {
                        // It was let go outside the window.
                        return this.let_go(cx);
                    }
                    let Some(hand) = &mut this.road.hand else {
                        return;
                    };
                    let gone = event.position.x - hand.from;
                    hand.gone = gone / apart;
                    this.road.was_pulled |= gone.abs() > px(PULLED);
                    cx.notify();
                });
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    let _ = stories.update(cx, Self::let_go);
                }
            });
        };
        canvas(|_, _, _| (), listen).size_0()
    }

    /// The nearest one comes into the middle.
    fn let_go(&mut self, cx: &mut Context<Self>) {
        if let Some((middle, _)) = self.road.middle() {
            self.road.here = middle;
        }
        self.road.hand = None;
        cx.notify();
    }

    /// Lays a few photos of the event one over another, as soon as all of them
    /// are here.
    fn print(&mut self, album: &Album, stop: usize, wide: u32, cx: &mut Context<Self>) {
        let stop = &self.road.stops[stop];
        let (story, cover) = (stop.id, album.stories[stop.story].cover);
        let photos = best(album, story, cover.and_then(|cover| cover.photo));
        let (cover, photos) = self.pictures.update(cx, |all, _| {
            // They come one after another, and this one is needed first.
            let cover = cover.map(|cover| (cover.picture, all.show(cover.picture)));
            let photos = photos.into_iter().map(|small| (small, all.show(small)));
            (cover, photos.collect())
        });
        if let Some(ready) = lying(cover, photos) {
            self.road.piles.make(story, ready, wide, cx);
        }
    }

    fn stop(&self, album: &Album, n: usize, lie: &Lie, cx: &Context<Self>) -> AnyElement {
        let air = look::air(cx);
        let stop = &self.road.stops[n];
        let story = &album.stories[stop.story];
        let away = n as f32 - lie.at;
        let near = 1. - away.abs().min(1.);
        let is_here = self.road.middle().is_some_and(|(middle, _)| middle == n);

        let scale = lie.scale * (SMALL + (1. - SMALL) * near);
        let [wide, high] = PILE.map(|side| lie.point * side * scale);
        // Nothing is cut by the edge: it is not seen by then.
        let left = lie.room.width / 2. - lie.apart * away.abs();
        let inside = (left / (wide / 2.)).clamp(0., 1.);
        let pale = (PALE + (1. - PALE) * near) * inside;
        let is_named = lie.apart / lie.point > NAMED;
        let (told, most) = match is_named {
            true => (inside, lie.apart - lie.point * 40.),
            false => (
                (near * 2. - 1.).max(0.),
                lie.room.width - lie.point * ASIDE * 2.,
            ),
        };
        let photos = match self.road.piles.image(story.id) {
            Some(pile) => printed(pile),
            None => blank(
                Vista::new(
                    place_of(story),
                    hour_of(story).unwrap_or(look::outside(cx).1),
                ),
                lie.point * scale,
            ),
        };
        let photos = div()
            .flex_none()
            .w(wide)
            .h(high)
            .opacity(pale)
            .child(photos);

        let today = ZonedDateTime::now().date();
        let days = stop.days_in_words(today);
        let photos_of = album.photos.iter().enumerate();
        let photos_of = photos_of.filter(|(_, photo)| photo.story == Some(story.id));
        let photos_of: Vec<_> = photos_of.map(|(n, _)| n).collect();
        let many = match photos_of.is_empty() {
            true => say::NO_PHOTOS.into(),
            false => count(album, &photos_of),
        };
        let name = SharedString::from(story.card.name.clone());
        let label = [Some(name.clone()), days.clone(), Some(many.clone())];
        let label: Vec<_> = label.into_iter().flatten().collect();
        let who = who(album, Some(story.id));
        let words = v_flex()
            .flex_none()
            .max_w(most)
            .opacity(told)
            .items_center()
            // The shadow of the pile lies here anyway.
            .mt(-lie.point * 22. * scale)
            .px(dp(18.))
            .py(dp(10.))
            .gap(dp(2.))
            .rounded(dp(18.))
            .bg(look::plate())
            .text_color(air.muted)
            .child(
                div()
                    .max_w_full()
                    .truncate()
                    .text_size(dp(19.))
                    .line_height(dp(26.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(if is_here { white() } else { air.muted })
                    .child(name),
            )
            .child(
                h_flex()
                    .max_w_full()
                    .gap(dp(12.))
                    .children(days.map(|days| div().flex_none().child(days)))
                    .child(div().min_w_0().truncate().child(many)),
            )
            .children((!who.is_empty()).then(|| self.faces_of(&who, FACE, cx).mt(dp(4.))));
        let inside = v_flex()
            .id(("stop", n))
            .role(Role::Button)
            .test_support()
            .aria_label(label.join(", "))
            .aria_selected(is_here)
            .flex_none()
            .items_center()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                // Two of them may lie one over another. They do not block the
                // mouse, or files could not be dropped here.
                cx.stop_propagation();
                match (this.road.was_pulled, n == this.road.here) {
                    (true, _) => {}
                    (false, true) => {
                        let story = this.road.stops.get(n).map(|stop| stop.id);
                        this.open_event(story, cx);
                    }
                    (false, false) => this.walk_to(n, cx),
                }
            }))
            .child(photos)
            .child(words);
        v_flex()
            .absolute()
            .top_0()
            .bottom_0()
            .left(lie.apart * away)
            .w(lie.room.width)
            .items_center()
            .child(div().flex_grow_1())
            .child(inside)
            .child(div().flex_grow_1())
            .into_any_element()
    }

    /// Nothing if there is nowhere to go.
    fn arrow(&self, forward: bool, cx: &Context<Self>) -> Option<AnyElement> {
        let here = self.road.here;
        let (id, icon, what, is_there) = match forward {
            true => (
                "road-on",
                IconName::ChevronRight,
                say::LATER,
                here + 1 < self.road.stops.len(),
            ),
            false => ("road-back", IconName::ChevronLeft, say::EARLIER, here > 0),
        };
        let button = solid(id, (look::plate(), white()), cx)
            .size(dp(46.))
            .p_0()
            .rounded_full()
            .child(Icon::from(icon).size(dp(22.)))
            .accessibility_label(what)
            .tooltip(what)
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.step(forward, cx);
            }));
        let place = v_flex()
            .absolute()
            .top_0()
            .bottom_0()
            .justify_center()
            .map(|place| match forward {
                true => place.right(dp(ASIDE)),
                false => place.left(dp(ASIDE)),
            });

        is_there.then(|| place.child(button).into_any_element())
    }

    /// `width` is that of the road, in points.
    fn months(&self, album: &Album, width: f32, cx: &Context<Self>) -> impl IntoElement + use<> {
        let air = look::air(cx);
        let today = ZonedDateTime::now().date();
        let days: Vec<_> = self.road.stops.iter().map(|stop| stop.begins).collect();
        let months = months(&days, width - (ASIDE + INSIDE) * 2.);
        let names = months.names.into_iter().map(|(place, name)| {
            div()
                .absolute()
                .left(relative(place))
                .top(dp(16.))
                .pt(dp(12.))
                .pl(dp(5.))
                .border_l_1()
                .border_color(white().opacity(0.28))
                .text_size(dp(12.5))
                .line_height(dp(16.))
                .text_color(air.muted)
                .child(name)
        });
        let middle = self.road.middle().map(|(middle, _)| middle);
        let mark = |(n, place): (usize, f32)| {
            let stop = &self.road.stops[n];
            let name = &album.stories[stop.story].card.name;
            let label = match stop.days_in_words(today) {
                Some(days) => format!("{name}, {days}"),
                None => name.clone(),
            };
            let is_here = Some(n) == middle;
            let (size, colour) = match is_here {
                true => (17., air.accent),
                false => (11., white().opacity(0.85)),
            };
            let dot = div()
                .id(("mark", n))
                .test_support()
                .aria_label(label)
                .aria_selected(is_here)
                .absolute()
                .left(relative(place))
                .top(dp(16. - size / 2.))
                .ml(dp(-size / 2.))
                .size(dp(size))
                .rounded_full()
                .bg(colour);
            (is_here, dot)
        };
        let marks = months.stops.into_iter().enumerate().map(mark);
        // The one in the middle must not hide under its neighbours.
        let (here, others): (Vec<_>, Vec<_>) = marks.partition(|(is_here, _)| *is_here);
        let marks = others.into_iter().chain(here).map(|(_, mark)| mark);

        let bounds = self.road.line.clone();
        let measure = canvas(move |place, _, _| bounds.set(place), |_, (), _, _| ());
        let line = div()
            .relative()
            .size_full()
            .child(measure.absolute().inset_0())
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(dp(14.5))
                    .h(dp(3.))
                    .rounded_full()
                    .bg(white().opacity(0.28)),
            )
            .children(names)
            .children(marks);
        div()
            .id("months")
            .flex_none()
            .h(dp(LINE))
            .mx(dp(ASIDE))
            .mb(dp(ASIDE))
            .px(dp(INSIDE))
            .rounded(dp(18.))
            .bg(look::plate())
            .cursor_pointer()
            .on_click(cx.listener(|this, click: &ClickEvent, _, cx| {
                this.walk_by_line(click.position().x, cx);
            }))
            .child(line)
    }

    /// To the event that is the nearest to this place on the line of months.
    fn walk_by_line(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let line = self.road.line.get();
        let place = (x - line.left()) / line.size.width.max(px(1.));
        let days: Vec<_> = self.road.stops.iter().map(|stop| stop.begins).collect();
        let stops = months(&days, 1.).stops.into_iter().enumerate();
        let far = |(_, stop): &(usize, f32)| (stop - place).abs();
        if let Some((stop, _)) = stops.min_by(|one, two| far(one).total_cmp(&far(two))) {
            self.walk_to(stop, cx);
        }
    }
}

impl Lie {
    /// Of the pile in the middle, in the pixels of the monitor. Exactly as
    /// many as it takes, or the video card would make it softer.
    fn wide_pile(&self, window: &Window) -> u32 {
        let wide = self.point * PILE[0] * self.scale * window.scale_factor();
        (f32::from(wide).round() as u32).clamp(1, 1_600)
    }
}

/// What the pile is made of, the upper one first. `None` as long as something
/// is on its way.
fn lying(
    cover: Option<(BlobHash, Shown)>,
    photos: Vec<(BlobHash, Shown)>,
) -> Option<Vec<(BlobHash, Arc<RenderImage>)>> {
    if photos.iter().any(|(_, shown)| matches!(shown, Shown::Wait)) {
        return None;
    }
    // The friend who has the cover may be away, so nobody waits for it.
    let all = cover.into_iter().chain(photos);
    let ready = all.filter_map(|(small, shown)| Some((small, shown.image()?)));
    Some(ready.take(pile::MOST).collect())
}

/// Small copies of the photos that lie in the pile, the upper one first. They
/// are from all over the event, and films are only there if nothing else is.
/// The cover is cut out of the photo `besides`.
pub(super) fn best(album: &Album, story: EventId, besides: Option<EventId>) -> Vec<BlobHash> {
    let mut photos: Vec<&Photo> = { album.photos.iter() }
        .filter(|photo| photo.story == Some(story) && Some(photo.id) != besides)
        .filter(|photo| small_of(&photo.file).is_some())
        .collect();
    if photos.iter().any(|photo| !photo.file.plays()) {
        photos.retain(|photo| !photo.file.plays());
    }
    photos.sort_by_key(|photo| (when::second(photo.taken), photo.added_ms));
    let mut small: Vec<_> = { photos.iter() }
        .filter_map(|photo| small_of(&photo.file))
        .collect();
    small.dedup();
    let count = small.len();
    let places = match count {
        0..=pile::MOST => (0..count).collect(),
        _ => vec![count / 2, count * 5 / 6, count / 6],
    };
    places.into_iter().map(|place| small[place]).collect()
}

fn printed(pile: Arc<RenderImage>) -> AnyElement {
    img(pile).size_full().into_any_element()
}

/// There are no photos yet, so it is what is outside there. `point` is how
/// large a point of the pile is.
fn blank(view: Vista, point: Pixels) -> AnyElement {
    let [wide, high] = PAPER.map(|side| point * side);
    let paper = v_flex()
        .w(wide)
        .h(high)
        .p(point * EDGE)
        .pb(point * (EDGE + 18.))
        .rounded(point * 5.)
        .bg(look::paper())
        .shadow_lg()
        .child(div().size_full().overflow_hidden().child(view));
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .child(paper)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::face;

    #[test]
    fn cover_lies_above_the_photos() {
        let small = |n| BlobHash([n; 32]);
        let image = || Shown::Ready(face::shown(image::RgbaImage::new(8, 8)));
        let photos = || [1, 2, 3].map(|n| (small(n), image())).to_vec();
        let lie = |cover, photos| {
            let all = lying(cover, photos)?.into_iter();
            Some(all.map(|(BlobHash(hash), _)| hash[0]).collect::<Vec<_>>())
        };
        assert_eq!(lie(None, photos()), Some(vec![1, 2, 3]));
        let cover = |shown| Some((small(9), shown));
        assert_eq!(lie(cover(image()), photos()), Some(vec![9, 1, 2]));
        assert_eq!(lie(cover(image()), vec![]), Some(vec![9]));
        // Nobody is online who has it, or it is no picture.
        assert_eq!(lie(cover(Shown::Wait), photos()), Some(vec![1, 2, 3]));
        assert_eq!(lie(cover(Shown::Unfit), photos()), Some(vec![1, 2, 3]));
        // One of them comes a moment later.
        let late = vec![(small(1), image()), (small(2), Shown::Wait)];
        assert_eq!(lie(cover(image()), late), None);
    }
}
