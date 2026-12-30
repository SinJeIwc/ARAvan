//! Small pictures that show what a big one is before it has come.

use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageDecoder, ImageFormat, ImageReader, Limits};

use super::{content, heic};

/// Of the longer side.
const SIDE: u32 = 640;

/// Not more than this is sent for each picture.
pub const MAX_PREVIEW_BYTES: usize = 100 * 1024;

/// The first one that fits is taken. Only after all of them does the picture
/// become smaller still.
const QUALITIES: [u8; 3] = [85, 75, 60];

pub struct Preview {
    pub picture: Vec<u8>,
    /// Width and height of the big one.
    pub pixels: (u32, u32),
}

/// Nobody takes photos larger than this, but a small file can claim it.
const MAX_SIDE: u32 = 20_000;
const MAX_MEMORY: u64 = 512 * 1024 * 1024;

/// `None` if it is not a picture that we can show.
pub fn preview(file: &[u8]) -> Option<Preview> {
    if content::is_heic(file) {
        let shot = heic::open(file, SIDE)?;
        return shrink(&shot.image, shot.pixels);
    }
    let image = open(file)?;
    shrink(&image, image.dimensions())
}

/// Larger than most windows, and still a hundred times smaller than what it is
/// made of.
const SHOWN_SIDE: u32 = 2560;
const SHOWN_QUALITY: u8 = 90;

/// The same picture in a format that the window can draw.
pub fn drawn(file: Vec<u8>) -> Option<Vec<u8>> {
    if !content::is_heic(&file) {
        return Some(file);
    }
    let image = heic::open(&file, SHOWN_SIDE)?.image;
    if image.color().has_alpha() {
        return encode(&image, ImageFormat::Png);
    }
    jpeg(&image, SHOWN_QUALITY)
}

fn open(file: &[u8]) -> Option<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(file))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_MEMORY);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    // Phones do not turn the picture, they write how to turn it.
    let turn = decoder.orientation().ok()?;
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(turn);
    Some(image)
}

/// `pixels` are of the whole picture, and `image` may be smaller already.
pub fn shrink(image: &DynamicImage, pixels: (u32, u32)) -> Option<Preview> {
    let has_alpha = image.color().has_alpha();
    let mut side = SIDE;
    loop {
        let small = lessen(image, side);
        if has_alpha {
            let picture = encode(&small, ImageFormat::Png)?;
            if picture.len() <= MAX_PREVIEW_BYTES {
                return Some(Preview { picture, pixels });
            }
        } else {
            let small = small.into_rgb8().into();
            for quality in QUALITIES {
                let picture = jpeg(&small, quality)?;
                if picture.len() <= MAX_PREVIEW_BYTES {
                    return Some(Preview { picture, pixels });
                }
            }
        }
        side = side * 3 / 4;
    }
}

fn lessen(image: &DynamicImage, side: u32) -> DynamicImage {
    let longer = image.width().max(image.height());
    if longer <= side {
        return image.clone();
    }
    // The sharp way is slow on a photo from a phone, so most of it is done the
    // fast way.
    let near = (longer >= side * 4).then(|| image.thumbnail(side * 2, side * 2));
    let image = near.as_ref().unwrap_or(image);
    image.resize(side, side, FilterType::Lanczos3)
}

fn jpeg(image: &DynamicImage, quality: u8) -> Option<Vec<u8>> {
    let mut bytes = vec![];
    let encoder = JpegEncoder::new_with_quality(&mut bytes, quality);
    image.write_with_encoder(encoder).ok()?;
    Some(bytes)
}

fn encode(image: &DynamicImage, format: ImageFormat) -> Option<Vec<u8>> {
    let mut bytes = Cursor::new(vec![]);
    image.write_to(&mut bytes, format).ok()?;
    Some(bytes.into_inner())
}

#[cfg(test)]
mod tests {
    use image::{Rgb, RgbImage, Rgba, RgbaImage};

    use super::*;

    fn file(image: impl Into<DynamicImage>, format: ImageFormat) -> Vec<u8> {
        let mut bytes = Cursor::new(vec![]);
        image.into().write_to(&mut bytes, format).unwrap();
        bytes.into_inner()
    }

    /// The hardest thing to make small.
    fn noise(width: u32, height: u32) -> RgbImage {
        let mut x = 1u32;
        RgbImage::from_fn(width, height, |_, _| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            Rgb([(x >> 8) as u8, (x >> 16) as u8, (x >> 24) as u8])
        })
    }

    #[test]
    fn preview_is_small_and_keeps_the_shape() {
        for (width, height) in [(3000, 1500), (100, 40), (1, 4000)] {
            let made = preview(&file(noise(width, height), ImageFormat::Png)).unwrap();
            assert_eq!(made.pixels, (width, height));
            assert!(made.picture.len() <= MAX_PREVIEW_BYTES);
            let small = image::load_from_memory(&made.picture).unwrap();
            let (w, h) = (small.width(), small.height());
            assert!(w <= SIDE && h <= SIDE && w <= width && h <= height);
            if height > 1 && width > 1 {
                let (was, is) = (width as f32 / height as f32, w as f32 / h as f32);
                assert!((was - is).abs() < 0.05, "{was} and {is}");
            }
        }
    }

    /// Grass, sand and leaves take a lot of bytes. It is better to lose a
    /// little everywhere than to become twice as small.
    #[test]
    fn grainy_photo_stays_large() {
        let mut photo = noise(640, 480);
        let faint = |part: u8| 90 + part / 4;
        photo.pixels_mut().for_each(|dot| dot.0 = dot.0.map(faint));
        let made = preview(&file(photo, ImageFormat::Png)).unwrap();
        assert!(made.picture.len() <= MAX_PREVIEW_BYTES);
        let small = image::load_from_memory(&made.picture).unwrap();
        assert_eq!((small.width(), small.height()), (640, 480));
    }

    /// As large as those of phones, with lines as thin as can still be seen.
    #[test]
    fn thin_lines_are_seen_in_the_preview() {
        let line = |x: u32| if x % 20 < 10 { 40 } else { 200 };
        let photo = RgbImage::from_fn(4000, 400, |x, _| Rgb([line(x); 3]));
        let made = preview(&file(photo, ImageFormat::Png)).unwrap();
        let small = image::load_from_memory(&made.picture).unwrap().into_luma8();
        let row = (100..540).map(|x| f32::from(small.get_pixel(x, 30).0[0]));
        let far: f32 = row.map(|grey| (grey - 120.).abs()).sum::<f32>() / 440.;
        assert!(far > 54., "{far} of 80");
    }

    #[test]
    fn heic_has_a_preview() {
        let photo = include_bytes!("../../testdata/photo.heic");
        let made = preview(photo).unwrap();
        assert_eq!(made.pixels, (200, 320));
        let small = image::load_from_memory(&made.picture).unwrap();
        assert_eq!((small.width(), small.height()), (200, 320));
        assert!(preview(&photo[..300]).is_none());
    }

    #[test]
    fn transparent_picture_stays_transparent() {
        let empty = RgbaImage::from_pixel(600, 600, Rgba([255, 0, 0, 0]));
        let made = preview(&file(empty, ImageFormat::Png)).unwrap();
        let small = image::load_from_memory(&made.picture).unwrap().to_rgba8();
        assert_eq!(small.get_pixel(5, 5).0[3], 0);
    }

    #[test]
    fn what_is_not_a_picture_has_no_preview() {
        assert!(preview(b"").is_none());
        assert!(preview(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>").is_none());
        let mut broken = file(noise(50, 50), ImageFormat::Png);
        broken.truncate(100);
        assert!(preview(&broken).is_none());
        // It says that it is 60000 by 60000.
        let mut bomb = file(noise(1, 1), ImageFormat::Gif);
        bomb[6..10].copy_from_slice(&[0x60, 0xEA, 0x60, 0xEA]);
        assert!(preview(&bomb).is_none());
    }
}
