//! Pictures between the screen and the codec.

use std::fmt;
use std::sync::{Arc, Mutex};

use kessel_video::{ColorSpace, PixelFormat, Planes, VideoFrame};

use super::shrink::shrink;

/// Cheap to clone. Kept the way codecs like it, with the colours at half the
/// size (NV12, BT.709), so both sides are even.
#[derive(Clone)]
pub struct Picture {
    frame: VideoFrame,
    /// Made for friends with a slow network, who often need the same size.
    smaller: Arc<Mutex<Vec<VideoFrame>>>,
}

impl Picture {
    /// Four bytes for a pixel: blue, green, red and one that means nothing.
    /// An odd row or column at the end is cut off.
    pub fn from_bgra(width: u32, height: u32, bgra: &[u8]) -> Option<Picture> {
        let row = usize::try_from(width).ok()?.checked_mul(4)?;
        if row == 0 || bgra.len() != row.checked_mul(height as usize)? {
            return None;
        }
        let (width, height) = (width & !1, height & !1);
        let (w, h) = (width as usize, height as usize);
        let mut nv12 = vec![0; w * h * 3 / 2];
        if nv12.is_empty() {
            return None;
        }
        let (light, colour) = nv12.split_at_mut(w * h);
        let light = light.chunks_exact_mut(w * 2);
        let rows = light.zip(colour.chunks_exact_mut(w));
        for (bgra, (light, colour)) in bgra.chunks_exact(row * 2).zip(rows) {
            let (upper, lower) = bgra.split_at(row);
            let (upper_light, lower_light) = light.split_at_mut(w);
            to_light(upper, upper_light);
            to_light(lower, lower_light);
            to_colour(upper, lower, colour);
        }
        Picture::from_nv12(width, height, nv12)
    }

    fn from_nv12(width: u32, height: u32, nv12: Vec<u8>) -> Option<Picture> {
        let planes = Planes::tight(PixelFormat::Nv12, width, height, nv12).ok()?;
        let mut frame = VideoFrame::from_planes(planes, width, height, 0).ok()?;
        frame.color = ColorSpace::Bt709Limited;
        Some(Picture::over(frame))
    }

    fn over(frame: VideoFrame) -> Picture {
        Picture {
            frame,
            smaller: Arc::default(),
        }
    }

    /// The same in a smaller size with even sides.
    pub fn shrunk(&self, width: u32, height: u32) -> Picture {
        let side = |new: u32, old: u32| (new & !1).clamp(2, old);
        let size = (side(width, self.width()), side(height, self.height()));
        if size == (self.width(), self.height()) {
            return self.clone();
        }
        let mut smaller = self.smaller.lock().unwrap_or_else(|e| e.into_inner());
        let made = smaller
            .iter()
            .find(|frame| (frame.width, frame.height) == size);
        if let Some(made) = made {
            return Picture::over(made.clone());
        }
        let (w, h) = (self.width() as usize, self.height() as usize);
        let (new_w, new_h) = (size.0 as usize, size.1 as usize);
        let (light, colour) = self.nv12().split_at(w * h);
        let mut nv12 = vec![0; new_w * new_h * 3 / 2];
        let (new_light, new_colour) = nv12.split_at_mut(new_w * new_h);
        shrink::<1>(light, (w, h), new_light, (new_w, new_h));
        let halves = ((w / 2, h / 2), (new_w / 2, new_h / 2));
        shrink::<2>(colour, halves.0, new_colour, halves.1);
        let made = Picture::from_nv12(size.0, size.1, nv12).expect("both sides are even");
        smaller.push(made.frame.clone());
        made
    }

    fn nv12(&self) -> &[u8] {
        &self.frame.planes().expect("always in memory").data
    }

    /// `None` for one that does not follow the rules above.
    pub(super) fn from_frame(frame: VideoFrame) -> Option<Picture> {
        let (width, height) = (frame.width, frame.height);
        let is_good = |side: u32| side > 0 && side.is_multiple_of(2);
        let planes = frame.planes()?;
        if planes.format != PixelFormat::Nv12 || !is_good(width) || !is_good(height) {
            return None;
        }
        planes.validate(width, height).ok()?;
        let tight = planes.to_tight(width, height);
        let frame = VideoFrame::from_planes(tight, width, height, 0).ok()?;
        Some(Picture::over(frame))
    }

    pub(super) fn into_frame_at(self, micros: u64) -> VideoFrame {
        let mut frame = self.frame;
        frame.capture_us = micros;
        frame
    }

    pub fn width(&self) -> u32 {
        self.frame.width
    }

    pub fn height(&self) -> u32 {
        self.frame.height
    }

    /// For drawing. The fourth byte is 255.
    pub fn to_bgra(&self) -> Vec<u8> {
        let (w, h) = (self.width() as usize, self.height() as usize);
        let (light, colour) = self.nv12().split_at(w * h);
        let mut bgra = vec![0; w * h * 4];
        let rows = light.chunks_exact(w).zip(bgra.chunks_exact_mut(w * 4));
        for (n, (light, bgra)) in rows.enumerate() {
            from_light_and_colour(light, &colour[n / 2 * w..][..w], bgra);
        }
        bgra
    }
}

// The library can do this too, but three times slower, and it is most of the
// work for a shown screen. The loops are simple so that the compiler can turn
// them into vector instructions.

fn to_light(bgra: &[u8], light: &mut [u8]) {
    for (pixel, light) in bgra.as_chunks::<4>().0.iter().zip(light) {
        let [b, g, r, _] = pixel.map(i32::from);
        *light = ((47 * r + 157 * g + 16 * b + (16 << 8) + 128) >> 8) as u8;
    }
}

/// One colour for every four pixels.
fn to_colour(upper: &[u8], lower: &[u8], colour: &mut [u8]) {
    let pairs = upper
        .as_chunks::<8>()
        .0
        .iter()
        .zip(lower.as_chunks::<8>().0);
    for ((upper, lower), colour) in pairs.zip(colour.as_chunks_mut::<2>().0) {
        let sum = |n: usize| {
            [upper[n], upper[n + 4], lower[n], lower[n + 4]]
                .map(i32::from)
                .iter()
                .sum::<i32>()
        };
        let (b, g, r) = (sum(0), sum(1), sum(2));
        let middle = (128 << 10) + 512;
        *colour = [
            ((112 * b - 86 * g - 26 * r + middle) >> 10) as u8,
            ((112 * r - 102 * g - 10 * b + middle) >> 10) as u8,
        ];
    }
}

/// Pixels that are turned into colours together.
const TOGETHER: usize = 16;

fn from_light_and_colour(light: &[u8], colour: &[u8], bgra: &mut [u8]) {
    let (lights, light) = light.as_chunks::<TOGETHER>();
    let (colours, colour) = colour.as_chunks::<TOGETHER>();
    let (many, bgra) = bgra.as_chunks_mut::<{ TOGETHER * 4 }>();
    for ((light, colour), bgra) in lights.iter().zip(colours).zip(many) {
        mix(light, colour, bgra);
    }
    let (mut last, mut last_colour) = ([0; TOGETHER], [0; TOGETHER]);
    last[..light.len()].copy_from_slice(light);
    last_colour[..colour.len()].copy_from_slice(colour);
    let mut mixed = [0; TOGETHER * 4];
    mix(&last, &last_colour, &mut mixed);
    bgra.copy_from_slice(&mixed[..bgra.len()]);
}

/// Every number here fits into sixteen bits, so the processor takes eight at
/// once. In one loop the compiler does not see it, and that is three times
/// slower.
#[inline(always)]
fn mix(light: &[u8; TOGETHER], colour: &[u8; TOGETHER], bgra: &mut [u8; TOGETHER * 4]) {
    // The share is in 1/8192, and what comes out is in sixteenths.
    let part = |of: i16, share: i16| ((i32::from(of) * i32::from(share)) >> 16) as i16;
    let whole = |sixteenths: i16| (sixteenths >> 4).clamp(0, 255) as u8;
    let mut base = [0; TOGETHER];
    for n in 0..TOGETHER {
        base[n] = part((i16::from(light[n]) - 16) << 7, 9539) + 8;
    }
    let (mut u, mut v) = ([0; TOGETHER], [0; TOGETHER]);
    for (n, both) in colour.as_chunks::<2>().0.iter().enumerate() {
        let both = u16::from_le_bytes(*both);
        let [one, other] = [both & 255, both >> 8].map(|byte| (byte as i16 - 128) << 7);
        (u[2 * n], u[2 * n + 1]) = (one, one);
        (v[2 * n], v[2 * n + 1]) = (other, other);
    }
    let (mut blue, mut green, mut red) = ([0; TOGETHER], [0; TOGETHER], [0; TOGETHER]);
    for n in 0..TOGETHER {
        blue[n] = whole(base[n] + part(u[n], 17305));
    }
    for n in 0..TOGETHER {
        green[n] = whole(base[n] - part(u[n], 1747) - part(v[n], 4366));
    }
    for n in 0..TOGETHER {
        red[n] = whole(base[n] + part(v[n], 14686));
    }
    let (mut first, mut second) = ([0; TOGETHER], [0; TOGETHER]);
    for n in 0..TOGETHER {
        first[n] = u16::from(blue[n]) | u16::from(green[n]) << 8;
    }
    for n in 0..TOGETHER {
        second[n] = u16::from(red[n]) | 0xff00;
    }
    for (n, pixel) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        *pixel = (u32::from(first[n]) | u32::from(second[n]) << 16).to_le_bytes();
    }
}

impl fmt::Debug for Picture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Picture({}x{})", self.width(), self.height())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(width: u32, height: u32, [r, g, b]: [u8; 3]) -> Vec<u8> {
        [b, g, r, 0].repeat((width * height) as usize)
    }

    #[test]
    fn colours_are_those_of_the_standard() {
        for (rgb, yuv) in [
            ([0, 0, 0], [16, 128, 128]),
            ([255, 255, 255], [235, 128, 128]),
            ([255, 0, 0], [63, 102, 240]),
            ([0, 255, 0], [173, 42, 26]),
            ([0, 0, 255], [32, 240, 118]),
        ] {
            let picture = Picture::from_bgra(4, 2, &flat(4, 2, rgb)).unwrap();
            let bytes = picture.nv12();
            assert_eq!(bytes.len(), 12);
            let near = |a: u8, b: u8| a.abs_diff(b) <= 1;
            assert!(bytes[..8].iter().all(|y| near(*y, yuv[0])), "{rgb:?}");
            let uv = bytes[8..].as_chunks::<2>().0;
            let are_near = uv
                .iter()
                .all(|uv| near(uv[0], yuv[1]) && near(uv[1], yuv[2]));
            assert!(are_near, "{rgb:?}: {uv:?}");
        }
    }

    #[test]
    fn every_colour_comes_back_right() {
        for (u, v) in (0..=255)
            .step_by(5)
            .flat_map(|u| (0..=255).step_by(5).map(move |v| (u, v)))
        {
            // The last pixels of a row are few, whatever the width is.
            let width = (256 + (u + v) % 32) & !1;
            let light = (0..2 * width).map(|n| (n % width) as u8);
            let nv12 = light.chain([u as u8, v as u8].repeat(width as usize / 2));
            let picture = Picture::from_nv12(width, 2, nv12.collect()).unwrap();
            let (u, v) = (f64::from(u) - 128., f64::from(v) - 128.);
            for (n, pixel) in picture.to_bgra().as_chunks::<4>().0.iter().enumerate() {
                let light = 1.16438 * (f64::from((n as u32 % width) as u8) - 16.);
                let right = [
                    light + 2.11240 * u,
                    light - 0.21325 * u - 0.53291 * v,
                    light + 1.79274 * v,
                    255.,
                ];
                let near = |(a, b): (&u8, f64)| (f64::from(*a) - b.clamp(0., 255.)).abs() <= 1.;
                assert!(
                    pixel.iter().zip(right).all(near),
                    "{pixel:?}, not {right:?}"
                );
            }
        }
    }

    #[test]
    fn picture_comes_back_almost_the_same() {
        // Every pair of rows and columns has one colour, as the codec keeps it.
        let (width, height) = (64, 32);
        let colour = |x: u32, y: u32| [x * 7 % 256, y * 15 % 256, (x + y) * 5 % 256, 255];
        let bgra: Vec<u8> = (0..width * height)
            .flat_map(|n| colour((n % width) & !1, (n / width) & !1))
            .map(|byte| byte as u8)
            .collect();
        let back = Picture::from_bgra(width, height, &bgra).unwrap().to_bgra();
        assert_eq!(back.len(), bgra.len());
        for (n, (back, sent)) in back.iter().zip(&bgra).enumerate() {
            assert!(back.abs_diff(*sent) <= 4, "{n}: {back} instead of {sent}");
        }
    }

    #[test]
    fn smaller_picture_shows_the_same() {
        let (red, blue) = ([0, 0, 255, 0], [255, 0, 0, 0]);
        let row = [red.repeat(80), blue.repeat(80)].concat();
        let picture = Picture::from_bgra(160, 90, &row.repeat(90)).unwrap();
        let small = picture.shrunk(120, 66);
        assert_eq!((small.width(), small.height()), (120, 66));
        let bgra = small.to_bgra();
        let at = |x: usize, y: usize| bgra[(y * 120 + x) * 4..][..3].to_vec();
        let near = |a: &[u8], b: &[u8]| a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 4);
        for y in [0, 30, 65] {
            assert!(near(&at(0, y), &red[..3]) && near(&at(55, y), &red[..3]));
            assert!(near(&at(64, y), &blue[..3]) && near(&at(119, y), &blue[..3]));
        }
        // It cannot get larger.
        assert_eq!(small.shrunk(400, 2).width(), 120);
    }

    /// Several friends may need the same size.
    #[test]
    fn work_is_done_once() {
        let picture = Picture::from_bgra(64, 36, &flat(64, 36, [1, 2, 3])).unwrap();
        let data = |picture: &Picture| picture.nv12().as_ptr();
        let one = picture.shrunk(32, 18);
        assert_eq!(data(&one), data(&picture.clone().shrunk(32, 18)));
        assert_ne!(data(&one), data(&picture.shrunk(16, 10)));
        assert_eq!(data(&picture), data(&picture.shrunk(64, 36)));
    }

    #[test]
    fn odd_edges_are_cut_off() {
        let mut bgra = flat(5, 3, [255, 255, 255]);
        // Something else in the last column and in the last row.
        for n in [4, 9, 10, 11, 12, 13, 14] {
            bgra[n * 4..][..4].fill(0);
        }
        let picture = Picture::from_bgra(5, 3, &bgra).unwrap();
        assert_eq!((picture.width(), picture.height()), (4, 2));
        assert!(picture.to_bgra().iter().all(|byte| *byte >= 253));
        assert!(Picture::from_bgra(4, 3, &bgra).is_none());
        assert!(Picture::from_bgra(1, 1, &[0; 4]).is_none());
        assert!(Picture::from_bgra(0, 0, &[]).is_none());
        assert!(Picture::from_bgra(u32::MAX, u32::MAX, &[0; 4]).is_none());
    }
}
