//! Pictures among the messages. Those of one message share a frame and come
//! together. Friends have sent them, so each may be anything at all, and there
//! may be thousands.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use aravan_protocol::{BlobHash, EventId, UserId};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants};
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Bounds, ClickEvent, Context, Corners, ObjectFit, Pixels, RenderImage, SharedString,
    Task, Window, div, img, point, px, relative, size,
};

use super::cargo::{self, Going, Load, share};
use super::mosaic::mosaic;
use super::{GroupScreen, id};
use crate::link::{Command, Delivery, File, Shape};
use crate::look::face::in_chat;
use crate::look::{self, Look, Talk, dp, gives_way};
use crate::words::files as say;

/// Of what has been read. A screen of pictures takes about ten.
const MEMORY: usize = 48 << 20;

/// Width in heights: how tall and how wide a frame may be.
const SHAPES: [f32; 2] = [1. / 3., 4.];
/// In points.
const HIGHEST: f32 = 320.;
const SMALLEST: f32 = 80.;
/// There have to be a few words over it.
const NARROWEST: f32 = 150.;
/// Of several pictures together.
const TALLEST: f32 = 560.;

#[derive(Default)]
pub struct Gallery {
    pictures: HashMap<BlobHash, Picture>,
    /// They are read one after another: a small file may take a lot of memory
    /// while it is being read.
    queue: VecDeque<(BlobHash, Arc<[u8]>)>,
    reading: Option<Task<()>>,
    frame: u64,
}

struct Picture {
    shown: Shown,
    /// In which frame the last time.
    drawn: u64,
}

#[derive(Clone)]
pub enum Shown {
    Wait,
    Ready(Arc<RenderImage>),
    /// It is not a picture, whatever its name is.
    Unfit,
}

impl Shown {
    fn memory(&self) -> usize {
        let Shown::Ready(image) = self else { return 0 };
        let frames = 0..image.frame_count();
        let bytes = frames.filter_map(|frame| image.as_bytes(frame));
        bytes.map(<[u8]>::len).sum()
    }
}

impl Gallery {
    /// Returns also whether to ask the program for it.
    fn show(&mut self, picture: BlobHash) -> (Shown, bool) {
        let is_new = !self.pictures.contains_key(&picture);
        let place = self.pictures.entry(picture).or_insert(Picture {
            shown: Shown::Wait,
            drawn: 0,
        });
        place.drawn = self.frame;
        (place.shown.clone(), is_new)
    }

    /// Forgets those that nobody has seen for long, if there are too many.
    /// Returns them, because the video card has to forget them as well.
    pub fn begin_frame(&mut self) -> Vec<Arc<RenderImage>> {
        let sizes = self.pictures.values().map(|picture| picture.shown.memory());
        let mut all: usize = sizes.sum();
        let mut forgotten = vec![];
        while all > MEMORY {
            let last = self.frame;
            let old = self.pictures.iter().filter(|(_, picture)| {
                picture.drawn < last && matches!(picture.shown, Shown::Ready(_))
            });
            let oldest = old.min_by_key(|(_, picture)| picture.drawn);
            let Some(oldest) = oldest.map(|(hash, _)| *hash) else {
                break;
            };
            if let Some(picture) = self.pictures.remove(&oldest) {
                all -= picture.shown.memory();
                if let Shown::Ready(image) = picture.shown {
                    forgotten.push(image);
                }
            }
        }
        self.frame += 1;
        forgotten
    }
}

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

/// What stands for the file in the chat. A small picture has no smaller one,
/// and a film has none at all.
fn small_of(file: &File) -> Option<BlobHash> {
    let shape = file.picture.filter(|shape| !shape.plays)?;
    Some(shape.preview.unwrap_or(file.hash))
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
    pub fn seen(&mut self, picture: BlobHash, bytes: Option<Arc<[u8]>>, cx: &mut Context<Self>) {
        let Some(place) = self.gallery.pictures.get_mut(&picture) else {
            return;
        };
        match bytes {
            None => place.shown = Shown::Unfit,
            Some(_) if !matches!(place.shown, Shown::Wait) => {}
            Some(bytes) => {
                self.gallery.queue.push_back((picture, bytes));
                if self.gallery.reading.is_none() {
                    self.read_the_next(cx);
                }
            }
        }
    }

    fn read_the_next(&mut self, cx: &mut Context<Self>) {
        self.gallery.reading = self.gallery.queue.pop_front().map(|(hash, bytes)| {
            let reading = cx
                .background_executor()
                .spawn(async move { in_chat(&bytes, SHAPES) });
            cx.spawn(async move |screen, cx| {
                let image = reading.await;
                let _ = screen.update(cx, |screen, cx| {
                    if let Some(place) = screen.gallery.pictures.get_mut(&hash) {
                        place.shown = image.map_or(Shown::Unfit, Shown::Ready);
                    }
                    screen.read_the_next(cx);
                    cx.notify();
                });
            })
        });
    }

    pub fn image_of(&self, file: &File) -> Option<Arc<RenderImage>> {
        match &self.gallery.pictures.get(&small_of(file)?)?.shown {
            Shown::Ready(image) => Some(image.clone()),
            _ => None,
        }
    }

    /// Whether it belongs among the pictures, as far as anybody knows by now.
    pub fn is_picture(&self, file: &File) -> bool {
        let known = small_of(file).and_then(|small| self.gallery.pictures.get(&small));
        let is_unfit = known.is_some_and(|picture| matches!(picture.shown, Shown::Unfit));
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
                    let plays = file.picture.is_some_and(|shape| shape.plays);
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
                            this.load_pack(message);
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
                            this.stop_pack(message);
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
    fn pictures_where(&self, message: EventId, is_there: fn(Delivery) -> bool) -> Vec<BlobHash> {
        let files = self.feed.get(message).into_iter();
        let files = files.flat_map(|message| &message.files);
        let files = files.filter(|file| self.is_picture(file) && is_there(self.delivery(file)));
        files.map(|file| file.hash).collect()
    }

    fn load_pack(&self, message: EventId) {
        for file in self.pictures_where(message, |delivery| delivery == Delivery::Absent) {
            self.send(Command::Fetch(file));
        }
    }

    fn stop_pack(&self, message: EventId) {
        let is_coming = |delivery| matches!(delivery, Delivery::Waiting | Delivery::Coming(_));
        for file in self.pictures_where(message, is_coming) {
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
            let (shown, ask) = self.gallery.show(small);
            if ask {
                self.send(Command::See(small));
            }
            match shown {
                Shown::Ready(image) => Some(image),
                _ => None,
            }
        });
        let round = cx.theme().radius;
        let corners = corners.map(|is_outer| if *is_outer { round } else { px(2.) });
        let is_here = self.delivery(file) == Delivery::Here;
        let plays = file.picture.is_some_and(|shape| shape.plays);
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
                    true => div()
                        .size(dp(52.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(look::plate())
                        .child(icon.text_color(look::air(cx).text))
                        .into_any_element(),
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
            .child(inside)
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
            Delivery::Absent => self.load_pack(message),
            _ => self.view(message, file, window, cx),
        }
    }

    pub fn forget_pictures(&mut self, window: &mut Window) {
        for image in self.gallery.begin_frame() {
            let _ = window.drop_image(image);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::face::shown;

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

    #[test]
    fn far_pictures_are_forgotten() {
        const SIDE: u32 = 1024;
        let mut gallery = Gallery::default();
        let hash = |n: u8| BlobHash([n; 32]);
        let come = |gallery: &mut Gallery, n| {
            assert!(gallery.show(hash(n)).1, "asked for");
            let image = shown(image::RgbaImage::new(SIDE, SIDE));
            gallery.pictures.get_mut(&hash(n)).unwrap().shown = Shown::Ready(image);
        };
        // Every one takes four megabytes, and the first one stays in sight.
        for n in 0..12 {
            assert!(gallery.begin_frame().is_empty());
            gallery.show(hash(0));
            if n > 0 {
                come(&mut gallery, n);
            } else {
                let image = shown(image::RgbaImage::new(SIDE, SIDE));
                gallery.pictures.get_mut(&hash(0)).unwrap().shown = Shown::Ready(image);
            }
        }
        assert!(gallery.begin_frame().is_empty(), "exactly as many as fit");
        gallery.show(hash(0));
        come(&mut gallery, 12);
        assert_eq!(gallery.begin_frame().len(), 1);
        assert!(!gallery.show(hash(0)).1, "it is before the eyes");
        assert!(!gallery.show(hash(2)).1);
        assert!(gallery.show(hash(1)).1, "it has to be asked for again");
    }
}
