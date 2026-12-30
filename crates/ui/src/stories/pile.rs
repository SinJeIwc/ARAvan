//! A few printed photos that lie one over another. GPUI cannot turn a picture,
//! so a whole pile is painted here once and then shown as one.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use aravan_protocol::{BlobHash, EventId};
use gpui_kit::{Context, RenderImage, Task};
use image::imageops::{FilterType, crop_imm, resize};
use image::{Frame, Rgba, RgbaImage};

use super::Stories;

/// How large it is together with the shadows, in points.
pub const PILE: [f32; 2] = [290., 250.];
/// One printed photo, how wide its white edges are, and the bottom one is
/// wider.
pub const PAPER: [f32; 2] = [216., 176.];
pub const EDGE: f32 = 8.;
pub const PICTURE: [f32; 2] = [200., 142.];
const ROUND: f32 = 5.;

/// How far from the middle each lies and how it is turned. The first one is
/// above the others.
const LIE: [([f32; 2], f32); 3] = [([0., 0.], -0.026), ([12., -5.], 0.12), ([-11., 3.], -0.14)];
pub const MOST: usize = LIE.len();

const SHADOW: f32 = 0.42;
/// How far down it falls and how soft it is.
const FALLS: f32 = 7.;
const SOFT: f32 = 13.;
/// How many piles stay ready.
const KEPT: usize = 12;
/// A window that is being resized would want a new pile for every pixel.
const SETTLES: Duration = Duration::from_millis(250);

#[derive(Default)]
pub struct Piles {
    all: HashMap<EventId, Pile>,
    /// One after another: the person sees only a few of them.
    making: Option<Task<()>>,
    /// What was asked for last.
    wide: u32,
}

struct Pile {
    of: Vec<BlobHash>,
    wide: u32,
    image: Arc<RenderImage>,
}

impl Piles {
    pub fn image(&self, story: EventId) -> Option<Arc<RenderImage>> {
        Some(self.all.get(&story)?.image.clone())
    }

    /// How long to wait before making it, or nothing if it is ready. A pile of
    /// another width can be looked at in the meantime.
    fn wait(&self, story: EventId, of: &[BlobHash], wide: u32) -> Option<Duration> {
        match self.all.get(&story).filter(|pile| pile.of == of) {
            Some(pile) if pile.wide == wide => None,
            Some(_) => Some(SETTLES),
            None => Some(Duration::ZERO),
        }
    }

    /// Begins to make it, unless it is ready or something else is being made.
    /// `wide` is in pixels.
    pub fn make(
        &mut self,
        story: EventId,
        photos: Vec<(BlobHash, Arc<RenderImage>)>,
        wide: u32,
        cx: &mut Context<Stories>,
    ) {
        let (of, photos): (Vec<_>, Vec<_>) = photos.into_iter().unzip();
        self.wide = wide;
        if photos.is_empty() {
            // Those that were there have been deleted.
            if let Some(old) = self.all.remove(&story) {
                drop_image(old.image, cx);
            }
            return;
        }
        let Some(wait) = self.wait(story, &of, wide) else {
            return;
        };
        if self.making.is_some() {
            return;
        }
        let background = cx.background_executor().clone();
        self.making = Some(cx.spawn(async move |stories, cx| {
            if !wait.is_zero() {
                background.timer(wait).await;
                let settled = stories.update(cx, |stories, cx| {
                    let piles = &mut stories.road.piles;
                    if piles.wide != wide {
                        piles.making = None;
                        cx.notify();
                    }
                    piles.wide == wide
                });
                if !settled.unwrap_or(false) {
                    return;
                }
            }
            let image = background.spawn(async move { lay(&photos, wide) }).await;
            let _ = stories.update(cx, |stories, cx| {
                let piles = &mut stories.road.piles;
                piles.making = None;
                let old = piles.all.insert(story, Pile { of, wide, image });
                old.into_iter().for_each(|old| drop_image(old.image, cx));
                cx.notify();
            });
        }));
    }

    /// The others are made anew when they are seen again.
    pub fn keep(&mut self, seen: &[EventId], cx: &mut Context<Stories>) {
        if self.all.len() > KEPT {
            let old = self.all.extract_if(|story, _| !seen.contains(story));
            old.for_each(|(_, pile)| drop_image(pile.image, cx));
        }
    }

    pub fn forget(&mut self, cx: &mut Context<Stories>) {
        self.making = None;
        for pile in std::mem::take(&mut self.all).into_values() {
            drop_image(pile.image, cx);
        }
    }
}

/// Otherwise it would stay in the memory of the video card.
fn drop_image(image: Arc<RenderImage>, cx: &mut Context<Stories>) {
    // Not right now: the window may be busy with this very change.
    cx.defer(move |cx| cx.drop_image(image, None));
}

/// `wide` is that of the whole pile, in pixels.
fn lay(photos: &[Arc<RenderImage>], wide: u32) -> Arc<RenderImage> {
    let point = wide as f32 / PILE[0];
    let photos = photos.iter().zip(LIE).filter_map(|(photo, (at, turn))| {
        Some(Print {
            photo: printed(photo, point)?,
            at,
            turn: turn.sin_cos(),
        })
    });
    let mut photos: Vec<_> = photos.collect();
    photos.reverse();
    let high = (PILE[1] * point).round() as u32;
    let pile = RgbaImage::from_fn(wide, high, |x, y| {
        let x = (x as f32 + 0.5) / point - PILE[0] / 2.;
        let y = (y as f32 + 0.5) / point - PILE[1] / 2.;
        let mut colour = [0.; 4];
        for photo in &photos {
            photo.cover([x, y], point, &mut colour);
        }
        let [blue, green, red, dense] = colour;
        let part = |part: f32| (part / dense.max(1e-4)).round() as u8;
        Rgba([part(blue), part(green), part(red), (dense * 255.) as u8])
    });
    Arc::new(RenderImage::new(smallvec::smallvec![Frame::new(pile)]))
}

/// As large as it will be seen, and nothing but what is seen.
fn printed(photo: &RenderImage, point: f32) -> Option<RgbaImage> {
    let size = photo.size(0);
    let (width, height) = (size.width.0 as u32, size.height.0 as u32);
    let photo = RgbaImage::from_raw(width, height, photo.as_bytes(0)?.to_vec())?;
    let shape = PICTURE[0] / PICTURE[1];
    let wide = ((height as f32 * shape) as u32).clamp(1, width);
    let high = ((width as f32 / shape) as u32).clamp(1, height);
    let seen = crop_imm(&photo, (width - wide) / 2, (height - high) / 2, wide, high);
    let [wide, high] = PICTURE.map(|side| ((side * point) as u32).max(1));
    Some(resize(&*seen, wide, high, FilterType::CatmullRom))
}

struct Print {
    photo: RgbaImage,
    at: [f32; 2],
    /// Sine and cosine.
    turn: (f32, f32),
}

impl Print {
    /// `colour` is what lies there already. Its parts are as dense as it is.
    fn cover(&self, [x, y]: [f32; 2], point: f32, colour: &mut [f32; 4]) {
        let [x, y] = [x - self.at[0], y - self.at[1]];
        let outside = distance(self.turned([x, y - FALLS]), PAPER, ROUND);
        let shadow = 1. - ((outside + SOFT) / (SOFT * 2.)).clamp(0., 1.);
        let shadow = shadow * shadow * (3. - 2. * shadow) * SHADOW;
        mix(colour, [0.; 3], shadow);

        let place = self.turned([x, y]);
        let is_there = |outside: f32| (0.5 - outside * point).clamp(0., 1.);
        let paper = is_there(distance(place, PAPER, ROUND));
        if paper == 0. {
            return;
        }
        mix(colour, [250.; 3], paper);
        // The picture is nearer to the top of the paper.
        let above = PAPER[1] / 2. - EDGE - PICTURE[1] / 2.;
        let place = [place[0], place[1] + above];
        let picture = is_there(distance(place, PICTURE, 0.));
        if picture > 0. {
            let [x, y] = [0, 1].map(|k| (place[k] + PICTURE[k] / 2.) * point - 0.5);
            mix(colour, self.at(x, y), picture);
        }
    }

    fn turned(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        let (sin, cos) = self.turn;
        [x * cos + y * sin, y * cos - x * sin]
    }

    /// Between sixteen pixels. Four would be enough for the turned lines not
    /// to be jagged, but the photo would become soft.
    fn at(&self, x: f32, y: f32) -> [f32; 3] {
        let (width, height) = self.photo.dimensions();
        let (across, down) = (shares(x.rem_euclid(1.)), shares(y.rem_euclid(1.)));
        let near = |place: f32, n: usize, side: u32| {
            (place.floor() + n as f32 - 1.).clamp(0., side as f32 - 1.) as u32
        };
        let mut colour = [0.; 3];
        for (row, down) in down.into_iter().enumerate() {
            for (column, across) in across.into_iter().enumerate() {
                let (x, y) = (near(x, column, width), near(y, row, height));
                let pixel = self.photo.get_pixel(x, y).0;
                for (sum, part) in colour.iter_mut().zip(pixel) {
                    *sum += f32::from(part) * across * down;
                }
            }
        }
        colour.map(|part| part.clamp(0., 255.))
    }
}

/// How much of four pixels in a row is in a place between the middle ones:
/// the curve of Catmull and Rom.
fn shares(t: f32) -> [f32; 4] {
    let (t2, t3) = (t * t, t * t * t);
    [
        (2. * t2 - t - t3) / 2.,
        (3. * t3 - 5. * t2 + 2.) / 2.,
        (4. * t2 + t - 3. * t3) / 2.,
        (t3 - t2) / 2.,
    ]
}

/// From a point to the edge of a rounded rectangle around zero. Inside it is
/// below zero.
fn distance(place: [f32; 2], size: [f32; 2], round: f32) -> f32 {
    let [x, y] = [0, 1].map(|k| place[k].abs() - size[k] / 2. + round);
    x.max(0.).hypot(y.max(0.)) + x.max(y).min(0.) - round
}

fn mix(under: &mut [f32; 4], colour: [f32; 3], dense: f32) {
    let left = 1. - dense;
    for (under, colour) in under.iter_mut().zip(colour) {
        *under = *under * left + colour * dense;
    }
    under[3] = under[3] * left + dense;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::face::shown;

    const WIDE: u32 = 580;

    fn pixel(pile: &RenderImage, x: f32, y: f32) -> [u8; 4] {
        let point = WIDE as f32 / PILE[0];
        let at = |place: f32, side: f32| ((place + side / 2.) * point) as usize;
        let (x, y) = (at(x, PILE[0]), at(y, PILE[1]));
        let start = (y * WIDE as usize + x) * 4;
        pile.as_bytes(0).unwrap()[start..start + 4]
            .try_into()
            .unwrap()
    }

    fn photo(colour: [u8; 3], width: u32, height: u32) -> Arc<RenderImage> {
        let [red, green, blue] = colour;
        let colour = Rgba([red, green, blue, 255]);
        shown(RgbaImage::from_pixel(width, height, colour))
    }

    #[test]
    fn photos_lie_on_white_paper() {
        let pile = lay(&[photo([200, 30, 10], 300, 900)], WIDE);
        assert_eq!(pixel(&pile, 0., 0.), [10, 30, 200, 255], "blue goes first");
        assert_eq!(pixel(&pile, 0., PAPER[1] / 2. - 12.), [250, 250, 250, 255]);
        assert_eq!(pixel(&pile, 0., 3. - PAPER[1] / 2.), [250, 250, 250, 255]);
        let [.., corner] = pixel(&pile, 2. - PILE[0] / 2., 2. - PILE[1] / 2.);
        assert_eq!(corner, 0, "nothing is seen beside it");
        let [blue, .., shadow] = pixel(&pile, 0., PAPER[1] / 2. + 6.);
        assert!(blue == 0 && (20..110).contains(&shadow), "{shadow}");
    }

    #[test]
    fn pile_waits_while_the_window_is_being_resized() {
        let (story, photo) = (EventId([1; 32]), BlobHash::of(b"photo"));
        let mut piles = Piles::default();
        assert_eq!(piles.wait(story, &[photo], WIDE), Some(Duration::ZERO));
        let image = shown(RgbaImage::new(1, 1));
        let (of, wide) = (vec![photo], WIDE);
        piles.all.insert(story, Pile { of, wide, image });
        assert_eq!(piles.wait(story, &[photo], WIDE), None);
        assert_eq!(piles.wait(story, &[photo], WIDE + 1), Some(SETTLES));
        let others = [photo, BlobHash::of(b"another")];
        assert_eq!(piles.wait(story, &others, WIDE), Some(Duration::ZERO));
    }

    /// Every photo is turned a little, and that must not make it soft.
    #[test]
    fn turned_photo_stays_sharp() {
        let stripe = |x: u32| if x % 4 < 2 { 40 } else { 200 };
        let photo = RgbaImage::from_fn(400, 284, |x, _| {
            let grey = stripe(x);
            Rgba([grey, grey, grey, 255])
        });
        let pile = lay(&[shown(photo)], WIDE);
        let row = (-120..120).map(|x| f32::from(pixel(&pile, x as f32 / 2., -10.)[0]));
        let far: f32 = row.map(|grey| (grey - 120.).abs()).sum::<f32>() / 240.;
        // Between four pixels it would be 42.
        assert!(far > 50., "{far} of 80");
    }

    #[test]
    fn first_photo_lies_above_the_others() {
        let photos = [[200, 0, 0], [0, 200, 0], [0, 0, 200]].map(|it| photo(it, 640, 480));
        let pile = lay(&photos, WIDE);
        assert_eq!(pixel(&pile, 0., 0.), [0, 0, 200, 255]);
        // The second one looks out from under it on the right.
        let [.., dense] = pixel(&pile, PAPER[0] / 2. + 8., -40.);
        assert_eq!(dense, 255);
        // Nothing sticks out of the picture.
        let edge = |x: f32, y: f32| pixel(&pile, x, y)[3];
        let (x, y) = (PILE[0] / 2. - 1., PILE[1] / 2. - 1.);
        for at in [-0.9, -0.5, 0., 0.5, 0.9] {
            assert!(edge(x * at, y) < 6 && edge(x * at, -y) < 6, "{at}");
            assert!(edge(x, y * at) < 6 && edge(-x, y * at) < 6, "{at}");
        }
    }
}
