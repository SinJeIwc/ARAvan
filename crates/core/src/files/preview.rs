//! Small pictures that show what a big one is before it has come.

use std::io::Cursor;

use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageDecoder, ImageFormat, ImageReader, Limits};

/// Of the longer side.
const SIDE: u32 = 640;

/// Not more than this is sent for each picture.
pub const MAX_PREVIEW_BYTES: usize = 100 * 1024;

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
    let pixels = image.dimensions();
    let has_alpha = image.color().has_alpha();
    let mut side = SIDE;
    loop {
        let small = match pixels.0.max(pixels.1) > side {
            true => image.resize(side, side, FilterType::Triangle),
            false => image.clone(),
        };
        let picture = match has_alpha {
            true => encode(&small, ImageFormat::Png)?,
            false => encode(&small.into_rgb8().into(), ImageFormat::Jpeg)?,
        };
        if picture.len() <= MAX_PREVIEW_BYTES {
            return Some(Preview { picture, pixels });
        }
        side /= 2;
    }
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
