//! Pictures that lie at the core. A screen asks for them by their hash when it
//! shows them. Friends have sent them, so each may be anything at all, and
//! there may be thousands.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use aravan_protocol::BlobHash;
use gpui_kit::{Context, RenderImage, Task, Window};
use tokio::sync::mpsc::UnboundedSender;

use crate::link::{Command, File};
use crate::look::face::in_chat;

/// Of what has been read. A screen of pictures takes about ten.
const MEMORY: usize = 48 << 20;
/// Width in heights: how tall and how wide a frame may be.
pub const SHAPES: [f32; 2] = [1. / 3., 4.];

/// Those of one screen. What it has not shown for long is forgotten.
pub struct Pictures {
    commands: UnboundedSender<Command>,
    all: HashMap<BlobHash, Picture>,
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
    pub fn image(self) -> Option<Arc<RenderImage>> {
        match self {
            Shown::Ready(image) => Some(image),
            _ => None,
        }
    }

    fn memory(&self) -> usize {
        let Shown::Ready(image) = self else { return 0 };
        let frames = 0..image.frame_count();
        let bytes = frames.filter_map(|frame| image.as_bytes(frame));
        bytes.map(<[u8]>::len).sum()
    }
}

impl Pictures {
    pub fn new(commands: UnboundedSender<Command>) -> Pictures {
        Pictures {
            commands,
            all: HashMap::new(),
            queue: VecDeque::new(),
            reading: None,
            frame: 0,
        }
    }

    /// The first time it is asked for, and comes later.
    pub fn show(&mut self, picture: BlobHash) -> Shown {
        let commands = &self.commands;
        let place = self.all.entry(picture).or_insert_with(|| {
            // Without the engine the whole program is closing.
            let _ = commands.send(Command::See(picture));
            Picture {
                shown: Shown::Wait,
                drawn: 0,
            }
        });
        place.drawn = self.frame;
        place.shown.clone()
    }

    /// If somebody has shown it already.
    pub fn known(&self, picture: BlobHash) -> Option<&Shown> {
        self.all.get(&picture).map(|picture| &picture.shown)
    }

    /// To be called whenever the screen is drawn. Forgets those that nobody has
    /// seen for long, if there are too many.
    pub fn begin_frame(&mut self, window: &mut Window) {
        for image in self.forget_the_old() {
            // Otherwise it would stay in the memory of the video card.
            let _ = window.drop_image(image);
        }
    }

    /// Nobody looks at the screen any more.
    pub fn forget_all(&mut self, cx: &mut Context<Self>) {
        (self.queue, self.reading) = (VecDeque::new(), None);
        for picture in std::mem::take(&mut self.all).into_values() {
            if let Some(image) = picture.shown.image() {
                // Not right now: the window may be busy with this very change.
                cx.defer(move |cx| cx.drop_image(image, None));
            }
        }
    }

    fn forget_the_old(&mut self) -> Vec<Arc<RenderImage>> {
        let sizes = self.all.values().map(|picture| picture.shown.memory());
        let mut all: usize = sizes.sum();
        let mut forgotten = vec![];
        while all > MEMORY {
            let last = self.frame;
            let old = self.all.iter().filter(|(_, picture)| {
                picture.drawn < last && matches!(picture.shown, Shown::Ready(_))
            });
            let oldest = old.min_by_key(|(_, picture)| picture.drawn);
            let Some(oldest) = oldest.map(|(hash, _)| *hash) else {
                break;
            };
            if let Some(picture) = self.all.remove(&oldest) {
                all -= picture.shown.memory();
                forgotten.extend(picture.shown.image());
            }
        }
        self.frame += 1;
        forgotten
    }

    /// `bytes` is `None` if there is nothing to show.
    pub fn come(&mut self, picture: BlobHash, bytes: Option<Arc<[u8]>>, cx: &mut Context<Self>) {
        let Some(place) = self.all.get_mut(&picture) else {
            return;
        };
        match bytes {
            None => {
                place.shown = Shown::Unfit;
                cx.notify();
            }
            Some(_) if !matches!(place.shown, Shown::Wait) => {}
            Some(bytes) => {
                self.queue.push_back((picture, bytes));
                if self.reading.is_none() {
                    self.read_the_next(cx);
                }
            }
        }
    }

    /// Whoever drags the wall from one end to the other passes thousands. Those
    /// are not read, and are asked for once more if the person comes back.
    fn next_in_sight(&mut self) -> Option<(BlobHash, Arc<[u8]>)> {
        while let Some((hash, bytes)) = self.queue.pop_front() {
            let waits = |picture: &&Picture| matches!(picture.shown, Shown::Wait);
            let Some(picture) = self.all.get(&hash).filter(waits) else {
                continue;
            };
            // What stands beside the screen is drawn before its frame begins.
            if picture.drawn + 1 >= self.frame {
                return Some((hash, bytes));
            }
            self.all.remove(&hash);
        }
        None
    }

    fn read_the_next(&mut self, cx: &mut Context<Self>) {
        self.reading = self.next_in_sight().map(|(hash, bytes)| {
            let reading = cx
                .background_executor()
                .spawn(async move { in_chat(&bytes, SHAPES) });
            cx.spawn(async move |this, cx| {
                let image = reading.await;
                let _ = this.update(cx, |this, cx| {
                    if let Some(place) = this.all.get_mut(&hash) {
                        place.shown = image.map_or(Shown::Unfit, Shown::Ready);
                    }
                    this.read_the_next(cx);
                    cx.notify();
                });
            })
        });
    }
}

/// What stands for the file. A small picture has no smaller one, and a film may
/// have no cover.
pub fn small_of(file: &File) -> Option<BlobHash> {
    let shape = file.picture?;
    let whole = (!shape.plays).then_some(file.hash);
    shape.preview.or(whole)
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AppContext as _, TestAppContext};
    use tokio::sync::mpsc::unbounded_channel;

    use super::*;
    use crate::look::face::shown;

    /// Whoever drags the wall from one end to the other passes thousands.
    #[gpui_kit::test]
    fn what_was_scrolled_past_is_not_read(cx: &mut TestAppContext) {
        const PASSED: u8 = 40;
        let mut picture = std::io::Cursor::new(vec![]);
        let small = image::RgbImage::new(8, 8);
        small
            .write_to(&mut picture, image::ImageFormat::Png)
            .unwrap();
        let bytes: Arc<[u8]> = picture.into_inner().into();
        let (commands, mut asked) = unbounded_channel();
        let pictures = cx.new(|_| Pictures::new(commands));
        let hash = |n: u8| BlobHash([n; 32]);
        pictures.update(cx, |all, cx| {
            for n in 0..=PASSED {
                all.forget_the_old();
                all.show(hash(n));
            }
            // And the last one stays before the eyes.
            all.forget_the_old();
            all.show(hash(PASSED));
            for n in 0..=PASSED {
                all.come(hash(n), Some(bytes.clone()), cx);
            }
        });
        cx.run_until_parked();
        pictures.update(cx, |all, _| {
            let is_read = |n: &u8| matches!(all.known(hash(*n)), Some(Shown::Ready(_)));
            let read: Vec<_> = (0..=PASSED).filter(is_read).collect();
            assert_eq!(read, [PASSED], "only the one before the eyes");
            while asked.try_recv().is_ok() {}
            all.show(hash(0));
            let again = asked.try_recv();
            assert!(matches!(again, Ok(Command::See(it)) if it == hash(0)));
        });
    }

    #[test]
    fn far_pictures_are_forgotten() {
        const SIDE: u32 = 1024;
        let (commands, mut asked) = unbounded_channel();
        let mut pictures = Pictures::new(commands);
        let hash = |n: u8| BlobHash([n; 32]);
        let mut is_asked = |pictures: &mut Pictures, n| {
            pictures.show(hash(n));
            matches!(asked.try_recv(), Ok(Command::See(it)) if it == hash(n))
        };
        let come = |pictures: &mut Pictures, n| {
            let image = shown(image::RgbaImage::new(SIDE, SIDE));
            pictures.all.get_mut(&hash(n)).unwrap().shown = Shown::Ready(image);
        };
        // Every one takes four megabytes, and the first one stays in sight.
        for n in 0..12 {
            assert!(pictures.forget_the_old().is_empty());
            assert!(is_asked(&mut pictures, n));
            come(&mut pictures, n);
            pictures.show(hash(0));
        }
        assert!(
            pictures.forget_the_old().is_empty(),
            "exactly as many as fit"
        );
        pictures.show(hash(0));
        assert!(is_asked(&mut pictures, 12));
        come(&mut pictures, 12);
        assert_eq!(pictures.forget_the_old().len(), 1);
        assert!(!is_asked(&mut pictures, 0), "it is before the eyes");
        assert!(!is_asked(&mut pictures, 2));
        assert!(
            is_asked(&mut pictures, 1),
            "it has to be asked for once more"
        );
    }
}
