//! A picture of one's own behind the window. Nobody but the person sees it.

use std::sync::Arc;

use gpui_kit::{Hsla, RenderImage, Rgba};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::{self, FilterType};
use image::{DynamicImage, ImageFormat, RgbaImage};

use super::{Backdrop, Hour, Place, Scene, paint};
use crate::look::contrast::brightness;
use crate::look::face::{self, NotAPicture};

/// Of the longer side. More is not seen on the screens that people have.
const SIDE: u32 = 2560;
/// Twice as large as it is on the button.
const SMALL: [u32; 2] = [320, 160];
pub(super) const SMALL_WIDTH: f32 = 2.;

/// Colours are looked for in a copy of this size: a dot of it is about as
/// large as a letter.
const COPY: [u32; 2] = [256, 144];
const ROWS: usize = 24;
/// One dot of so many in a row may be brighter or darker than what is counted.
const SPARKS: usize = 200;
const HUES: usize = 24;

pub struct Picture {
    pub(super) image: Arc<RenderImage>,
    pub(super) small: Arc<RenderImage>,
    /// Width in heights.
    pub(super) wide: f32,
    rows: Vec<Row>,
    accents: [Hsla; 2],
}

struct Row {
    dark: Hsla,
    light: Hsla,
    mean: Hsla,
}

impl Picture {
    /// Makes a file for [`Picture::read`] of a photo, without the place and
    /// the time that phones write into it.
    pub fn prepare(file: &[u8]) -> Result<Vec<u8>, NotAPicture> {
        let mut picture = face::open(file)?;
        if picture.width().max(picture.height()) > SIDE {
            picture = picture.resize(SIDE, SIDE, FilterType::CatmullRom);
        }
        let mut jpeg = vec![];
        let written = picture
            .into_rgb8()
            .write_with_encoder(JpegEncoder::new_with_quality(&mut jpeg, 88));
        written.map(|()| jpeg).map_err(|_| NotAPicture)
    }

    pub fn read(jpeg: &[u8]) -> Option<Picture> {
        let picture = face::decode(jpeg, &[ImageFormat::Jpeg], SIDE).ok()?;
        let [width, height] = SMALL;
        let small = picture.resize_to_fill(width, height, FilterType::CatmullRom);
        Some(Picture::new(picture, small))
    }

    fn new(picture: DynamicImage, small: DynamicImage) -> Picture {
        let picture = picture.into_rgba8();
        let copy = imageops::thumbnail(&picture, COPY[0], COPY[1]);
        Picture {
            wide: picture.width() as f32 / picture.height() as f32,
            rows: rows(&copy),
            accents: accents(&copy),
            small: face::shown(small.into_rgba8()),
            image: face::shown(picture),
        }
    }

    /// The part of it that fills a window. `width` is in heights.
    pub fn seen(&self, width: f32) -> Seen<'_> {
        Seen {
            picture: self,
            part: (self.wide / width).min(1.),
        }
    }

    pub fn whole(&self) -> Seen<'_> {
        self.seen(self.wide)
    }

    pub fn images(&self) -> [Arc<RenderImage>; 2] {
        [self.image.clone(), self.small.clone()]
    }
}

pub struct Seen<'a> {
    picture: &'a Picture,
    /// How much of the height is left when the rest does not fit.
    part: f32,
}

impl Seen<'_> {
    fn row(&self, y: f32) -> usize {
        let y = 0.5 + (y - 0.5) * self.part;
        ((y * ROWS as f32) as usize).min(ROWS - 1)
    }
}

impl Backdrop for Seen<'_> {
    fn colours(&self) -> Vec<Hsla> {
        self.behind(0.5, [0., 1.])
    }

    fn behind(&self, _: f32, [top, bottom]: [f32; 2]) -> Vec<Hsla> {
        let rows = &self.picture.rows[self.row(top)..=self.row(bottom)];
        rows.iter().flat_map(|row| [row.dark, row.light]).collect()
    }

    fn tone(&self, y: f32) -> Hsla {
        self.picture.rows[self.row(y)].mean
    }

    fn accents(&self) -> [Hsla; 2] {
        self.picture.accents
    }

    /// A dark picture would make a light sheet dirty.
    fn tints(&self) -> [Hsla; 2] {
        let [mut dark, mut light] = [0.9, 0.5].map(|y| self.tone(y));
        dark.l = dark.l.min(0.4);
        light.l = light.l.max(0.8);
        [dark, light]
    }
}

fn rows(copy: &RgbaImage) -> Vec<Row> {
    let dots: Vec<_> = copy.pixels().map(|dot| colour(dot.0)).collect();
    let rows = dots.chunks(dots.len().div_ceil(ROWS));
    rows.map(|dots| {
        let mut sorted: Vec<_> = dots.iter().map(|dot| (brightness(*dot), *dot)).collect();
        sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
        let sparks = sorted.len() / SPARKS;
        let sum = |part: fn(Rgba) -> f32| {
            let parts = dots.iter().map(|dot| part((*dot).into()));
            parts.sum::<f32>() / dots.len() as f32
        };
        Row {
            dark: sorted[sparks].1,
            light: sorted[sorted.len() - 1 - sparks].1,
            mean: paint([sum(|dot| dot.r), sum(|dot| dot.g), sum(|dot| dot.b)]),
        }
    })
    .collect()
}

/// The colour that there is most of, and grey is not a colour.
fn accents(copy: &RgbaImage) -> [Hsla; 2] {
    let mut hues = [(0., 0.); HUES];
    for dot in copy.pixels() {
        let [r, g, b, _] = dot.0;
        let vivid = f32::from(r.max(g).max(b) - r.min(g).min(b)) / 255.;
        let hue = colour(dot.0).h;
        let (weight, sum) = &mut hues[((hue * HUES as f32) as usize).min(HUES - 1)];
        *weight += vivid * vivid;
        *sum += hue * vivid * vivid;
    }
    let most = hues.into_iter().max_by(|a, b| a.0.total_cmp(&b.0));
    let (weight, sum) = most.unwrap_or_default();
    if weight < 0.002 * (COPY[0] * COPY[1]) as f32 {
        return Scene::new(Place::Dunes, Hour::Evening).accents();
    }
    [(0.85, 0.68), (0.65, 0.4)].map(|(s, l)| Hsla {
        h: sum / weight,
        s,
        l,
        a: 1.,
    })
}

fn colour([r, g, b, _]: [u8; 4]) -> Hsla {
    paint([r, g, b].map(|part| f32::from(part) / 255.))
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Cursor;

    use gpui_kit::white;
    use image::Rgb;

    use super::super::veil::Veil;
    use super::super::veil::tests::WORDS;
    use super::*;
    use crate::look::contrast::{contrast, over};

    pub fn file(picture: image::RgbImage, format: ImageFormat) -> Vec<u8> {
        let mut file = vec![];
        let picture = DynamicImage::ImageRgb8(picture);
        picture
            .write_to(&mut Cursor::new(&mut file), format)
            .unwrap();
        file
    }

    /// What is worst to write on.
    pub fn worst() -> Vec<(&'static str, Picture)> {
        type Dots = fn(u32, u32) -> u8;
        let pictures: [(&str, Dots); 5] = [
            ("white", |_, _| 255),
            ("black", |_, _| 0),
            ("grey", |_, _| 128),
            (
                "lying stripes",
                |_, y| if y / 25 % 2 == 0 { 255 } else { 0 },
            ),
            (
                "standing stripes",
                |x, _| if x / 25 % 2 == 0 { 255 } else { 0 },
            ),
        ];
        let draw = |dots: Dots| {
            let dots = |x, y| Rgb([dots(x, y); 3]);
            let picture = image::RgbImage::from_fn(1600, 900, dots);
            Picture::read(&Picture::prepare(&file(picture, ImageFormat::Png)).unwrap()).unwrap()
        };
        pictures.map(|(name, dots)| (name, draw(dots))).into()
    }

    #[test]
    fn words_in_the_air_are_read_over_any_picture() {
        for (name, picture) in worst() {
            // A window like the picture, a wide one and a narrow one.
            for width in [1.78, 3.2, 1.1] {
                let seen = picture.seen(width);
                let veil = Veil::over(&seen, WORDS);
                let heights = (0..=68).chain(90..100).map(|y| y as f32 / 100.);
                for y in heights {
                    for behind in seen.behind(y, [y, y]) {
                        let on = over(veil.at(0.1, y), behind);
                        let read = contrast(white(), on);
                        assert!(read >= 7., "{name} {width} {y}: {read}");
                    }
                }
            }
        }
    }

    #[test]
    fn light_is_dimmed_only_where_it_is_bright() {
        let sky = |_, y| {
            Rgb(if y < 400 {
                [235, 240, 250]
            } else {
                [20, 24, 16]
            })
        };
        let photo = file(image::RgbImage::from_fn(1600, 900, sky), ImageFormat::Png);
        let photo = Picture::read(&Picture::prepare(&photo).unwrap()).unwrap();
        let veil = Veil::over(&photo.seen(1.78), WORDS);
        assert!(veil.at(0.1, 0.2).a > 0.4);
        assert!(veil.at(0.1, 0.95).a < 0.05);
    }

    #[test]
    fn main_colour_is_that_of_the_picture() {
        let grass = |x, _| {
            Rgb(if x < 900 {
                [70, 160, 60]
            } else {
                [128, 128, 128]
            })
        };
        let photo = file(image::RgbImage::from_fn(1600, 900, grass), ImageFormat::Png);
        let photo = Picture::read(&Picture::prepare(&photo).unwrap()).unwrap();
        for accent in photo.seen(1.).accents() {
            assert!((0.25..0.4).contains(&accent.h), "{accent:?}");
        }
    }

    #[test]
    fn light_sheet_stays_light_over_a_dark_picture() {
        let (_, black) = worst().remove(1);
        let [dark, light] = black.whole().tints();
        assert!(dark.l < 0.1 && light.l >= 0.8);
    }

    #[test]
    fn photo_becomes_no_larger_than_a_screen() {
        for (size, wanted) in [
            ((5120, 1440), (2560, 720)),
            ((900, 3000), (768, 2560)),
            ((640, 480), (640, 480)),
            ((6000, 2), (2560, 1)),
        ] {
            let photo = image::RgbImage::new(size.0, size.1);
            let picture = Picture::prepare(&file(photo, ImageFormat::Png)).unwrap();
            let made = image::load_from_memory_with_format(&picture, ImageFormat::Jpeg).unwrap();
            assert_eq!((made.width(), made.height()), wanted);
            assert!(Picture::read(&picture).is_some());
        }
    }

    #[test]
    fn huge_or_broken_picture_is_refused() {
        let photo = file(image::RgbImage::new(64, 64), ImageFormat::Png);
        // The size is right after the signature and the name of the chunk.
        let mut endless = photo.clone();
        for side in [16, 20] {
            endless[side..side + 4].copy_from_slice(&100_000_u32.to_be_bytes());
        }
        let film = b"\0\0\0\x18ftypmp42".to_vec();
        for (name, bytes) in [
            ("endless", endless),
            ("cut", photo[..photo.len() / 2].to_vec()),
            ("film", film),
            ("nothing", vec![]),
        ] {
            assert_eq!(Picture::prepare(&bytes), Err(NotAPicture), "{name}");
            assert!(Picture::read(&bytes).is_none(), "{name}");
        }
        let whole = Picture::prepare(&photo).unwrap();
        assert!(Picture::read(&whole[..whole.len() / 3]).is_none());
    }
}
