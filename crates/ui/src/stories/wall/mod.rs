//! All photos of the album or of an event, by days.

mod rows;

use std::rc::Rc;

use aravan_protocol::EventId;
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{
    ActiveTheme as _, Icon, VirtualListScrollHandle, h_flex, v_virtual_list,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Context, FontWeight, ObjectFit, Pixels, Role,
    SharedString, Size, Window, canvas, div, img, px, size,
};
use jiff::ZonedDateTime;

use self::rows::{GAP, rows};
use super::{Event, Stories, when};
use crate::group::id as name;
use crate::hint::hint;
use crate::link::{Album, Delivery, Photo};
use crate::look::face::face;
use crate::look::{self, Look as _, dp};
use crate::pictures::small_of;
use crate::words::stories as say;

/// Around all of them.
const MARGIN: f32 = 26.;
/// Under the last ones, where the wall may be scrolled away from the edge.
const BELOW: f32 = 44.;
const TITLE: f32 = 54.;
/// Those of phones and cameras fit in. Of a stranger one the middle is seen.
const LEAN: f32 = 0.56;
const STOUT: f32 = 2.4;

/// Photos under one title.
pub struct Part {
    pub title: SharedString,
    pub about: About,
    /// These are without a day, and somebody may wonder why.
    pub is_lost: bool,
    /// Their numbers in the album.
    pub photos: Vec<usize>,
}

/// What stands beside a title.
pub enum About {
    Count(SharedString),
    /// The events that the photos are of. A press opens one of them.
    Stories(Vec<Link>),
}

pub struct Link {
    /// Counted over the whole wall.
    pub number: usize,
    /// `None` is for those that belong nowhere.
    pub story: Option<EventId>,
    pub name: SharedString,
}

enum Line {
    /// The number of the part.
    Title(usize),
    Photos {
        /// How wide each of them is.
        photos: Vec<(usize, f32)>,
        height: f32,
    },
}

/// There may be thousands of photos, so only those are drawn that can be seen.
#[derive(Default)]
pub struct Wall {
    parts: Vec<Part>,
    lines: Vec<Line>,
    sizes: Rc<Vec<Size<Pixels>>>,
    /// How wide it is, and how large a point.
    room: Option<(Pixels, Pixels)>,
    scroll: Scroll,
}

struct Scroll(VirtualListScrollHandle);

impl Default for Scroll {
    fn default() -> Scroll {
        Scroll(VirtualListScrollHandle::new())
    }
}

impl Wall {
    pub fn fill(&mut self, parts: Vec<Part>, album: &Album) {
        self.parts = parts;
        self.lay(album);
    }

    /// Photos in the order they are looked through.
    pub fn photos(&self) -> impl Iterator<Item = usize> {
        self.parts
            .iter()
            .flat_map(|part| part.photos.iter().copied())
    }

    /// `false` if it is as wide as it was.
    fn fit(&mut self, room: (Pixels, Pixels), album: &Album) -> bool {
        let is_new = self.room != Some(room);
        if is_new {
            self.room = Some(room);
            self.lay(album);
        }
        is_new
    }

    fn lay(&mut self, album: &Album) {
        let Some((width, point)) = self.room else {
            return;
        };
        let width = width / point - MARGIN * 2.;
        let height = (width * 0.2).clamp(104., 230.);
        self.lines.clear();
        for (n, part) in self.parts.iter().enumerate() {
            self.lines.push(Line::Title(n));
            let shapes = part.photos.iter().map(|n| shape_of(&album.photos[*n]));
            let shapes: Vec<_> = shapes.collect();
            self.lines
                .extend(rows(&shapes, width, height).into_iter().map(|row| {
                    let photos = row
                        .shots
                        .clone()
                        .map(|n| (part.photos[n], shapes[n] * row.height));
                    Line::Photos {
                        photos: photos.collect(),
                        height: row.height,
                    }
                }));
        }
        let sizes = self.lines.iter().map(|line| {
            let height = match line {
                Line::Title(_) => TITLE,
                Line::Photos { height, .. } => height + GAP,
            };
            size(px(0.), point * height)
        });
        self.sizes = Rc::new(sizes.collect());
    }
}

fn shape_of(photo: &Photo) -> f32 {
    let shape = photo.file.picture;
    let plays = shape.is_some_and(|shape| shape.plays);
    let pixels = shape.and_then(|shape| shape.pixels);
    let (width, height) = pixels.unwrap_or(if plays { (16, 9) } else { (4, 3) });
    let shape = width.max(1) as f32 / height.max(1) as f32;
    shape.clamp(LEAN, STOUT)
}

impl Stories {
    /// The wall itself, under whatever stands over it.
    pub fn wall(&self, cx: &mut Context<Self>) -> AnyElement {
        let wall = self.wall_here();
        let scroll = wall.scroll.0.clone();
        let stories = cx.weak_entity();
        let measure = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            let room = (bounds.size.width, dp(1.).to_pixels(window.rem_size()));
            let stories = stories.clone();
            // While the window is being drawn, nothing can ask to be redrawn.
            cx.defer(move |cx| {
                let _ = stories.update(cx, |this, cx| {
                    let Some(album) = this.album.clone() else {
                        return;
                    };
                    if this.wall_here_mut().fit(room, &album) {
                        cx.notify();
                    }
                });
            });
        };
        let empty = wall.parts.is_empty().then(|| {
            let faint = cx.theme().muted_foreground;
            h_flex()
                .size_full()
                .justify_center()
                .text_color(faint)
                .child(say::NO_PHOTOS)
        });
        let lines = v_virtual_list(
            cx.entity(),
            "photos",
            wall.sizes.clone(),
            |this, lines, _, cx| lines.map(|line| this.line(line, cx)).collect::<Vec<_>>(),
        );
        div()
            .id("wall")
            .test_support()
            .relative()
            .flex_1()
            .min_h_0()
            .child(canvas(measure, |_, _, _, _| ()).absolute().inset(px(0.)))
            .child(lines.track_scroll(&scroll).px(dp(MARGIN)).pb(dp(BELOW)))
            .children(empty.map(|empty| div().absolute().inset_0().child(empty)))
            .vertical_scrollbar(&scroll)
            .into_any_element()
    }

    fn line(&mut self, line: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(album) = self.album.clone() else {
            return div().into_any_element();
        };
        match self.wall_here().lines.get(line) {
            Some(Line::Title(part)) => self.title(*part, cx),
            Some(Line::Photos { photos, height }) => {
                let (photos, height) = (photos.clone(), *height);
                let photos: Vec<_> = photos
                    .into_iter()
                    .map(|(n, width)| self.frame(&album.photos[n], width, cx))
                    .collect();
                h_flex()
                    .w_full()
                    .h(dp(height))
                    .gap(dp(GAP))
                    .children(photos)
                    .into_any_element()
            }
            None => div().into_any_element(),
        }
    }

    fn title(&self, at: usize, cx: &Context<Self>) -> AnyElement {
        let part = &self.wall_here().parts[at];
        let theme = cx.theme();
        let about = match &part.about {
            About::Count(count) => vec![count.clone()],
            About::Stories(links) => links.iter().map(|link| link.name.clone()).collect(),
        };
        let label = std::iter::once(part.title.clone()).chain(about.clone());
        let label = label.collect::<Vec<_>>().join(", ");
        let about: Vec<_> = match &part.about {
            About::Count(count) => vec![div().child(count.clone()).into_any_element()],
            About::Stories(links) => {
                let links = links.iter().map(|link| self.link(link, cx));
                links.collect()
            }
        };
        let why = || hint("where-dates", say::WHERE_DATES, say::WHERE_DATES_ABOUT, cx);
        h_flex()
            .id(("day", at))
            .test_support()
            .aria_label(label)
            .w_full()
            .h(dp(TITLE))
            .items_end()
            .pb(dp(10.))
            .gap(dp(10.))
            .child(
                div()
                    .flex_none()
                    .text_size(dp(17.))
                    .line_height(dp(24.))
                    .font_weight(FontWeight::BOLD)
                    .child(part.title.clone()),
            )
            .child(
                h_flex()
                    .min_w_0()
                    .gap(dp(12.))
                    .overflow_hidden()
                    .line_height(dp(23.))
                    .text_color(theme.muted_foreground)
                    .children(about),
            )
            .children(part.is_lost.then(why))
            .into_any_element()
    }

    fn link(&self, link: &Link, cx: &Context<Self>) -> AnyElement {
        let (story, lit) = (link.story, cx.theme().foreground);
        div()
            .id(("to-story", link.number))
            .test_support()
            .aria_label(link.name.clone())
            .role(Role::Button)
            .min_w_0()
            .truncate()
            .cursor_pointer()
            .hover(|link| link.text_color(lit))
            .on_click(cx.listener(move |this, _, _, cx| this.open_event(story, cx)))
            .child(link.name.clone())
            .into_any_element()
    }

    fn frame(&mut self, photo: &Photo, width: f32, cx: &mut Context<Self>) -> AnyElement {
        const HOVERED: &str = "frame";
        let (id, plays) = (photo.id, photo.file.plays());
        let small = small_of(&photo.file);
        let shown =
            small.and_then(|small| self.pictures.update(cx, |all, _| all.show(small)).image());
        let only = self.only(photo);
        let air = look::air(cx);
        let round = dp(11.);
        let badge = |words: SharedString| {
            div()
                .absolute()
                .h(dp(24.))
                .px(dp(9.))
                .rounded_full()
                .bg(look::plate())
                .text_color(air.text)
                .text_size(dp(12.5))
                .line_height(dp(24.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(words)
        };
        let length = photo.seconds.filter(|_| plays).map(|seconds| {
            let length: SharedString = say::length(seconds).into();
            badge(length.clone())
                .id(name("length", &id.0))
                .test_support()
                .aria_label(length)
                .right(dp(8.))
                .bottom(dp(8.))
        });
        let only = only.map(|only| {
            badge(only.clone())
                .id(name("only", &id.0))
                .test_support()
                .aria_label(only)
                .max_w(dp((width - 16.).max(24.)))
                .truncate()
                .right(dp(8.))
                .top(dp(8.))
        });
        let play = plays.then(|| {
            let icon = match self.delivery(photo.file.hash) {
                Delivery::Here => IconName::Play,
                _ => IconName::Film,
            };
            let circle = h_flex()
                .size(dp(44.))
                .justify_center()
                .rounded_full()
                .bg(look::plate())
                .child(Icon::from(icon).size(dp(21.)).text_color(air.text));
            h_flex().absolute().inset_0().justify_center().child(circle)
        });
        let inside = match shown {
            Some(image) => img(image)
                .object_fit(ObjectFit::Cover)
                .absolute()
                .size_full()
                .rounded(round)
                .into_any_element(),
            None if plays => div().into_any_element(),
            None => h_flex()
                .size_full()
                .justify_center()
                .text_color(cx.theme().faint())
                .child(Icon::from(IconName::Image).size(dp(24.)))
                .into_any_element(),
        };
        let faces = self.faces.read(cx);
        let author = div()
            .absolute()
            .left(dp(8.))
            .bottom(dp(8.))
            .p(px(2.))
            .rounded_full()
            .bg(look::paper())
            .opacity(0.)
            .group_hover(HOVERED, |face| face.opacity(1.))
            .child(face(faces.of(photo.author), 26.));
        let when = when::moment(photo.taken, ZonedDateTime::now().date());
        let label = say::shot(&self.group.name_of(photo.author), when.as_deref());
        div()
            .id(name("photo", &id.0))
            .test_support()
            .aria_label(label)
            .group(HOVERED)
            .relative()
            .flex_none()
            .w(dp(width))
            .h_full()
            .rounded(round)
            .overflow_hidden()
            .bg(cx.theme().muted)
            .cursor_pointer()
            .on_click(cx.listener(move |_, click: &ClickEvent, _, cx| {
                // The second click of a double one falls here too.
                if click.click_count() < 2 {
                    cx.emit(Event::View(id));
                }
            }))
            .child(inside)
            .children(play)
            .children(length)
            .children(only)
            .child(author)
            .into_any_element()
    }
}
