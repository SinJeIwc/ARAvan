//! Photos from an iPhone. The library that reads them is young, so nothing else
//! in the program knows about it.

use std::panic;

use heifer::{Options, PreviewOptions, decode_preview_rgba8, read_info};
use image::{DynamicImage, RgbaImage};

/// Nobody takes photos larger than this, but a small file can claim it.
const MAX_SIDE: u32 = 20_000;
const MAX_MEMORY: u64 = 512 * 1024 * 1024;

pub struct Shot {
    /// Not larger than was asked for.
    pub image: DynamicImage,
    /// Width and height of the whole photo.
    pub pixels: (u32, u32),
}

/// Neither side of the picture is longer than `side`. It is turned already.
pub fn open(file: &[u8], side: u32) -> Option<Shot> {
    // A file from the net must not bring the program down, even if the library
    // has overlooked something.
    panic::catch_unwind(|| decode(file, side)).ok()?
}

fn decode(file: &[u8], side: u32) -> Option<Shot> {
    let info = read_info(file).ok()?;
    let pixels = (info.width, info.height);
    if pixels.0.max(pixels.1) > MAX_SIDE {
        return None;
    }
    let limits = Options::new()
        .with_max_threads(2)
        .with_max_memory_bytes(MAX_MEMORY);
    let seen = decode_preview_rgba8(
        file,
        &PreviewOptions::new(side, side).with_decode_options(limits),
    );
    let seen = seen.ok()?;
    let image = RgbaImage::from_raw(seen.width, seen.height, seen.data.to_vec())?;
    let image = DynamicImage::from(image);
    let image = match seen.has_alpha {
        true => image,
        false => image.into_rgb8().into(),
    };
    Some(Shot { image, pixels })
}

#[cfg(test)]
mod tests {
    use image::GenericImageView;
    use proptest::prelude::*;

    use super::*;

    /// 200 by 320, blue above and red below. It lies on its side in the file.
    const PHOTO: &[u8] = include_bytes!("../../testdata/photo.heic");

    #[test]
    fn photo_is_opened_upright() {
        let shot = open(PHOTO, 160).unwrap();
        assert_eq!(
            (shot.pixels, shot.image.dimensions()),
            ((200, 320), (100, 160))
        );
        let image = shot.image.to_rgb8();
        let [above, below] = [20, 140].map(|y| image.get_pixel(50, y).0);
        assert!(above[2] > 200 && above[0] < 50, "{above:?}");
        assert!(below[0] > 200 && below[2] < 50, "{below:?}");
    }

    #[test]
    fn heic_that_claims_too_much_is_refused() {
        // What is said about the picture is not what it is.
        let at = PHOTO.windows(4).position(|part| part == b"ispe").unwrap();
        let mut liar = PHOTO.to_vec();
        liar[at + 8..at + 12].copy_from_slice(&60_000u32.to_be_bytes());
        assert_eq!(open(&liar, 640).unwrap().pixels, (200, 320));

        let wide = |width: u32| {
            let grey = vec![99; width as usize * 16 * 3];
            heifer::encode_rgb8(width, 16, &grey, &heifer::EncodeOptions::new()).unwrap()
        };
        assert!(open(&wide(MAX_SIDE), 640).is_some());
        let bomb = wide(MAX_SIDE + 16);
        assert!(bomb.len() < 10_000 && open(&bomb, 640).is_none());
    }

    #[test]
    fn broken_heic_is_nothing() {
        // The notes about the photo are behind the picture.
        for tenth in 0..8 {
            assert!(open(&PHOTO[..PHOTO.len() * tenth / 10], 640).is_none());
        }
    }

    proptest! {
        #[test]
        fn no_bytes_break_it(noise in proptest::collection::vec(any::<u8>(), 1..40), at in 0..PHOTO.len()) {
            let mut file = PHOTO.to_vec();
            let end = (at + noise.len()).min(file.len());
            file[at..end].copy_from_slice(&noise[..end - at]);
            decode(&file, 64);
        }
    }
}
