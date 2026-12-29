//! Pictures among the messages. Those of one message share a frame and come
//! together.

use std::sync::Arc;

use aravan_protocol::{BlobHash, EventId, UserId};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants};
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Context, Corners, MouseButton, ObjectFit, Pixels,
    RenderImage, SharedString, Window, div, img, point, px, relative, size,
};

use super::cargo::{self, Going, Load, share};
use super::mosaic::mosaic;
use super::{GroupScreen, id};
use crate::link::{Command, Delivery, File, Shape};
use crate::look::{self, Look, Talk, dp, gives_way};
use crate::pictures::{SHAPES, Shown, small_of};
use crate::words::files as say;

/// In points.
const HIGHEST: f32 = 320.;
const SMALLEST: f32 = 80.;
/// There have to be a few words over it.
const NARROWEST: f32 = 150.;
/// Of several pictures together.
const TALLEST: f32 = 560.;

/// How large the frame is, before the picture itself has come. The sender has
/// told the size, and it may be anything.
pub fn fit((width, height): (u32, u32), widest: f32) -> (f32, f32) {
    let [width, height] = [width, height].map(|side| side.max(1) as f32);
    let [tall, wide] = SHAPES;
    let shape = (width / height).clamp(tall, wide);
    let height = height.min(HIGHEST).min(widest / shape);
    let (width, height) = (height * shape, height);
    let grown = (SMALLEST / width.min(height)).max(1.);
    let grown = grown.min(widest / width).min(HIGHEST / height);
    ((width * grown).max(NARROWEST), height * grown)
}

fn cornered<T: Styled>(what: T, corners: &Corners<Pixels>) -> T {
    what.rounded_tl(corners.top_left)
        .rounded_tr(corners.top_right)
        .rounded_bl(corners.bottom_left)
        .rounded_br(corners.bottom_right)
}

/// The picture that the sender has told nothing about.
fn guess(shape: Shape) -> (u32, u32) {
    shape
        .pixels
        .unwrap_or(if shape.plays { (16, 9) } else { (1, 1) })
}

/// How far the pictures of a message have come. Those that nobody has asked
/// for are not on their way.
struct Course {
    /// Of those that are not here.
    photos: usize,
    films: usize,
    size: u64,
    /// Of the others.
    come: u64,
    all: u64,
    waits: bool,
    comes: bool,
}

impl Course {
    fn leaves_some(&self) -> bool {
        self.photos + self.films > 0
    }

    fn going(&self) -> Going {
        match (self.comes, self.waits) {
            (true, _) => Going::Comes(share(self.come, self.all)),
            (_, true) => Going::Stands(share(self.come, self.all)),
            _ => Going::There,
        }
    }
}

impl GroupScreen {
    pub fn image_of(&self, file: &File, cx: &App) -> Option<Arc<RenderImage>> {
        let pictures = self.pictures.read(cx);
        pictures.known(small_of(file)?)?.clone().image()
    }

    /// Whether it belongs among the pictures, as far as anybody knows by now.
    pub fn is_picture(&self, file: &File, cx: &App) -> bool {
        // A film whose cover is broken is still a film.
        let small = small_of(file).filter(|_| !file.plays());
        let known = small.and_then(|small| self.pictures.read(cx).known(small));
        let is_unfit = matches!(known, Some(Shown::Unfit));
        file.picture.is_some() && file.danger.is_none() && !file.blocked && !is_unfit
    }

    fn course(&self, files: &[File]) -> Course {
        let mut course = Course {
            photos: 0,
            films: 0,
            size: 0,
            come: 0,
            all: 0,
            waits: false,
            comes: false,
        };
        for file in files {
            let come = match self.delivery(file) {
                Delivery::Absent => {
                    let plays = file.plays();
                    *(if plays {
                        &mut course.films
                    } else {
                        &mut course.photos
                    }) += 1;
                    course.size = course.size.saturating_add(file.size);
                    continue;
                }
                Delivery::Waiting => {
                    course.waits = true;
                    0
                }
                Delivery::Coming(come) => {
                    course.comes = true;
                    come.min(file.size)
                }
                Delivery::Here => file.size,
            };
            course.come = course.come.saturating_add(come);
            course.all = course.all.saturating_add(file.size);
        }
        course
    }

    /// Pictures and films of one message in one frame.
    pub fn pack(
        &mut self,
        (message, author): (EventId, UserId),
        files: &[File],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let widest = match look::taste(cx).talk {
            Talk::Dense => 280.,
            _ => 460.,
        };
        let shapes = files.iter().filter_map(|file| file.picture);
        let (width, places, height) = match shapes.clone().next() {
            Some(shape) if files.len() == 1 => {
                let (width, height) = fit(guess(shape), widest);
                let whole = Bounds::new(point(0., 0.), size(width, height));
                (width, vec![whole], height)
            }
            _ => {
                let sizes: Vec<_> = shapes.map(|shape| shape.pixels).collect();
                let (places, height) = mosaic(&sizes, widest, TALLEST);
                (widest, places, height)
            }
        };
        let course = self.course(files);
        let hashes: Vec<_> = files.iter().map(|file| file.hash).collect();
        let way = self.travel(Load::Pack(message), &hashes, course.going(), cx);
        let has_plate = course.going() != Going::There || course.leaves_some();
        let tiles: Vec<_> = files
            .iter()
            .zip(places)
            .enumerate()
            .map(|(at, (file, place))| {
                let (from, to) = (place.origin, place.bottom_right());
                let (left, top) = (from.x <= 0., from.y <= 0.);
                let (right, bottom) = (to.x >= width - 1., to.y >= height - 1.);
                let corners = Corners {
                    top_left: top && left,
                    top_right: top && right,
                    bottom_left: bottom && left,
                    bottom_right: bottom && right,
                };
                let middle = place.center();
                let aside = [middle.x - width / 2., middle.y - height / 2.];
                let is_covered = has_plate && aside[0].abs() < 125. && aside[1].abs() < 38.;
                // The same file may be there twice.
                div()
                    .id(("enclosure", at))
                    .absolute()
                    .left(relative(from.x / width))
                    .top(dp(from.y))
                    .w(relative(place.size.width / width))
                    .h(dp(place.size.height))
                    .child(self.tile(message, file, corners, !is_covered, cx))
            })
            .collect();
        let way = way.map(|way| {
            div()
                .id(id("pack-road", &message.0))
                .test_support()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .child(way.trail(false, cx))
        });
        div()
            .relative()
            .w(dp(width))
            .max_w_full()
            .h(dp(height))
            .children(tiles)
            .children(way)
            .children(self.pack_plate((message, author), course, cx))
            .into_any_element()
    }

    /// What can be done with the pack, or how far it has come.
    fn pack_plate(
        &self,
        (message, author): (EventId, UserId),
        course: Course,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (back, air) = (look::plate(), look::air(cx));
        let (stop, id) = (id("pack-stop", &message.0), id("pack", &message.0));
        let plate = match course.going() {
            Going::There if !course.leaves_some() => return None,
            Going::There => {
                let what = say::pack(course.photos, course.films);
                let paint = ButtonCustomVariant::new(cx)
                    .color(back)
                    .foreground(air.text)
                    .hover_foreground(air.text)
                    .hover(back.opacity(0.92))
                    .active(back.opacity(1.));
                Button::new(id)
                    .active(gives_way)
                    .custom(paint)
                    .bg(back)
                    .h(dp(42.))
                    .px(dp(17.))
                    .rounded_full()
                    .icon(IconName::Download)
                    .label(format!("{what}, {}", say::size(course.size)))
                    .on_click(cx.listener(move |this, click: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        if click.click_count() < 2 {
                            this.load_pack(message, cx);
                        }
                    }))
                    .into_any_element()
            }
            going => {
                let words: SharedString = match going {
                    Going::Comes(_) => say::come(course.come, course.all).into(),
                    _ => self.waits_for(author),
                };
                let paint = ButtonCustomVariant::new(cx)
                    .color(back.opacity(0.))
                    .foreground(air.text)
                    .hover_foreground(air.text)
                    .hover(air.text.opacity(0.16))
                    .active(air.text.opacity(0.24));
                let stop = cargo::stop(stop)
                    .custom(paint)
                    .flex_none()
                    .rounded_full()
                    .on_click(cx.listener(move |this, click: &ClickEvent, _, cx| {
                        // The pictures are behind it.
                        cx.stop_propagation();
                        if click.click_count() < 2 {
                            this.stop_pack(message, cx);
                        }
                    }));
                h_flex()
                    .id(id)
                    .test_support()
                    .aria_label(words.clone())
                    .max_w_full()
                    .gap(dp(6.))
                    .pl(dp(15.))
                    .pr(dp(8.))
                    .py(dp(8.))
                    .rounded(dp(21.))
                    .bg(back)
                    .text_color(air.text)
                    .text_size(dp(14.))
                    .line_height(dp(20.))
                    .text_center()
                    .child(div().min_w_0().child(words))
                    .child(stop)
                    .into_any_element()
            }
        };
        let middle = div()
            .absolute()
            .inset_0()
            .p(dp(8.))
            .flex()
            .items_center()
            .justify_center()
            // Above the camel.
            .when(
                matches!(course.going(), Going::Comes(_) | Going::Stands(_)),
                |it| it.pb(dp(40.)),
            )
            .child(plate);
        Some(middle.into_any_element())
    }

    /// Those pictures of a message that are where `is_there` says.
    fn pictures_where(
        &self,
        message: EventId,
        is_there: fn(Delivery) -> bool,
        cx: &App,
    ) -> Vec<BlobHash> {
        let files = self.feed.get(message).into_iter();
        let files = files.flat_map(|message| &message.files);
        let files = files.filter(|file| self.is_picture(file, cx) && is_there(self.delivery(file)));
        files.map(|file| file.hash).collect()
    }

    fn load_pack(&self, message: EventId, cx: &App) {
        for file in self.pictures_where(message, |delivery| delivery == Delivery::Absent, cx) {
            self.send(Command::Fetch(file));
        }
    }

    fn stop_pack(&self, message: EventId, cx: &App) {
        let is_coming = |delivery| matches!(delivery, Delivery::Waiting | Delivery::Coming(_));
        for file in self.pictures_where(message, is_coming, cx) {
            self.send(Command::Stop(file));
        }
    }

    fn tile(
        &mut self,
        message: EventId,
        file: &File,
        corners: Corners<bool>,
        has_sign: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shown = small_of(file).and_then(|small| {
            let shown = self.pictures.update(cx, |all, _| all.show(small));
            shown.image()
        });
        let round = cx.theme().radius;
        let corners = corners.map(|is_outer| if *is_outer { round } else { px(2.) });
        let is_here = self.delivery(file) == Delivery::Here;
        let plays = file.plays();
        let badge = |words: &'static str| {
            div()
                .absolute()
                .left(dp(8.))
                .bottom(dp(8.))
                .px(dp(7.))
                .rounded(dp(5.))
                .bg(look::plate())
                .text_color(look::air(cx).text)
                .text_size(dp(12.))
                .line_height(dp(20.))
                .child(words)
        };
        let is_gif = shown.is_some() && file.name.to_lowercase().ends_with(".gif");
        let moves = is_gif.then(|| badge("GIF"));
        let play = |icon: Icon| {
            div()
                .size(dp(52.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(look::plate())
                .child(icon.text_color(look::air(cx).text))
        };
        let film = (plays && is_here && shown.is_some()).then(|| {
            let play = play(Icon::from(IconName::Play).size(dp(26.)));
            let middle = div().absolute().inset_0().flex().items_center();
            middle.justify_center().child(play)
        });
        let inside = match shown {
            Some(image) => {
                let image = img(image)
                    .object_fit(ObjectFit::Cover)
                    .id(id("shown", &file.hash.0))
                    .test_support()
                    // Otherwise it takes the height that its own shape wants.
                    .absolute()
                    .size_full();
                cornered(image, &corners).into_any_element()
            }
            None => {
                let icon = match plays {
                    true if is_here => IconName::Play,
                    true => IconName::Film,
                    false => IconName::Image,
                };
                let icon = Icon::from(icon).size(dp(26.));
                let icon = match plays && is_here {
                    true => play(icon).into_any_element(),
                    false => icon.text_color(cx.theme().faint()).into_any_element(),
                };
                div()
                    .id(id("empty", &file.hash.0))
                    .test_support()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .children(has_sign.then_some(icon))
                    .into_any_element()
            }
        };
        let hash = file.hash;
        let pointed = (message, file.clone());
        cornered(div(), &corners)
            .id(id("picture", &hash.0))
            .test_support()
            .aria_label(say::picture(&file.name, plays))
            .relative()
            .size_full()
            .bg(cx.theme().muted)
            .cursor_pointer()
            .on_click(cx.listener(move |this, click: &ClickEvent, window, cx| {
                // The second click of a double one falls here too.
                if click.click_count() < 2 {
                    this.press(message, hash, window, cx);
                }
            }))
            // The menu belongs to the message and does not know which of its
            // pictures is meant.
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, _| this.pointed = Some(pointed.clone())),
            )
            .child(inside)
            .children(film)
            .children(moves)
            .into_any_element()
    }

    /// The first press brings all of them, the next one opens this one.
    fn press(
        &mut self,
        message: EventId,
        file: BlobHash,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.cargo.delivery(file) {
            Delivery::Absent => self.load_pack(message, cx),
            _ => self.view(message, file, window, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strange_sizes_keep_the_shape() {
        let max = u32::MAX;
        for widest in [280., 460.] {
            for pixels in [
                (0, 0),
                (1, max),
                (max, 1),
                (0, max),
                (max, max),
                (1, 1),
                (7, 3000),
            ] {
                let (width, height) = fit(pixels, widest);
                let shape = width / height;
                assert!(
                    (0.33..=4.01).contains(&shape),
                    "{pixels:?}: {width} {height}"
                );
                assert!(
                    (NARROWEST..=widest + 0.1).contains(&width),
                    "{pixels:?}: {width}"
                );
                assert!(
                    (50. ..=HIGHEST + 0.1).contains(&height),
                    "{pixels:?}: {height}"
                );
            }
        }
        assert_eq!(fit((3000, 2000), 400.), (400., 400. / 1.5));
        assert_eq!(fit((200, 100), 400.), (200., 100.));
        assert_eq!(fit((1000, 2000), 400.), (160., 320.));
        assert_eq!(fit((90, 90), 400.), (NARROWEST, 90.));
    }
}
