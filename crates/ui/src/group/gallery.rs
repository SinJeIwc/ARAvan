//! Pictures among the messages. Friends have sent them, so each may be anything
//! at all, and there may be thousands.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use aravan_protocol::BlobHash;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, ObjectFit, RenderImage, Task, Window, div, img};

use super::{GroupScreen, id};
use crate::link::{Command, Delivery, File, Shape};
use crate::look::face::in_chat;
use crate::look::{self, Look, Talk, dp};
use crate::words::files as say;

/// Of what has been read. A screen of pictures takes about ten.
const MEMORY: usize = 48 << 20;

/// Width in heights: how tall and how wide a frame may be.
const SHAPES: [f32; 2] = [1. / 3., 4.];
/// In points.
const HIGHEST: f32 = 320.;
const SMALLEST: f32 = 80.;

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
    (width * grown, height * grown)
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
        let picture = self.gallery.pictures.get(&file.picture?.preview)?;
        match &picture.shown {
            Shown::Ready(image) => Some(image.clone()),
            _ => None,
        }
    }

    /// `None` if it has turned out to be something else.
    pub fn picture(
        &mut self,
        file: &File,
        shape: Shape,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (shown, ask) = self.gallery.show(shape.preview);
        if ask {
            self.send(Command::See(shape.preview));
        }
        let widest = match look::taste(cx).talk {
            Talk::Dense => 240.,
            _ => 400.,
        };
        let (width, height) = fit(shape.pixels, widest);
        let round = cx.theme().radius;
        let inside = match shown {
            Shown::Unfit => return None,
            Shown::Ready(image) => img(image)
                .size_full()
                .rounded(round)
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            Shown::Wait => {
                let waits = self.delivery(file) == Delivery::Waiting;
                div()
                    .id(id("waits", &file.hash.0))
                    .test_support()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(dp(10.))
                    .text_center()
                    .text_size(dp(13.))
                    .text_color(cx.theme().faint())
                    .children(waits.then_some(say::WAITS))
                    .into_any_element()
            }
        };
        let moves = file.name.to_lowercase().ends_with(".gif").then(|| {
            div()
                .absolute()
                .left(dp(8.))
                .bottom(dp(8.))
                .px(dp(7.))
                .rounded(round)
                .bg(cx.theme().popover)
                .text_size(dp(12.))
                .line_height(dp(20.))
                .child("GIF")
        });
        let viewed = file.clone();
        let picture = div()
            .id(id("picture", &file.hash.0))
            .test_support()
            .aria_label(say::picture(&file.name))
            .relative()
            .flex_shrink_1()
            .w(dp(width))
            .max_w_full()
            .h(dp(height))
            .rounded(round)
            .bg(cx.theme().muted)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| this.view(&viewed, window, cx)))
            .child(inside)
            .children(moves);
        Some(picture.into_any_element())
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
        for widest in [240., 400.] {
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
                    (50. ..=widest + 0.1).contains(&width),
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
