//! Makes pictures of what a friend sends.

use std::collections::VecDeque;
use std::sync::Arc;

use kessel_video::{DecodeError, EncodedInput, VideoDecoder, h264};

use super::format::LONGEST_SIDE;
use super::{Codec, Picture, ScreenError, Screens, Shot};

pub struct Viewer {
    decoder: Box<dyn VideoDecoder>,
    codec: Codec,
    /// Shots since the beginning.
    count: u32,
    /// Those that are being decoded: the number and the time.
    decoding: VecDeque<(u32, u32)>,
    /// Waits for a whole picture, and whether we have said so.
    broken: Option<bool>,
}

/// A picture, and the last of the shots that it is made of.
#[derive(Clone, Debug)]
pub struct Seen {
    /// Shots since the beginning.
    pub count: u32,
    /// In milliseconds since the first one.
    pub at: u32,
    pub picture: Picture,
}

/// Something is wrong with the picture. It goes on with a whole one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Broken;

impl Viewer {
    /// `wake` is called when [`Viewer::next_picture`] has something new, and when there
    /// is room for the next shot.
    pub fn new(
        screens: &Screens,
        codec: Codec,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Viewer, ScreenError> {
        Ok(Viewer {
            decoder: screens.decoder(codec, Arc::new(wake))?,
            codec,
            count: 0,
            decoding: VecDeque::new(),
            broken: None,
        })
    }

    /// Gives the shot back if the ones before it are still being decoded.
    pub fn take(&mut self, shot: Shot) -> Result<(), Shot> {
        if shot.is_whole {
            self.broken = None;
        } else if self.broken.is_some() {
            self.count += 1;
            return Ok(());
        }
        if !is_small(self.codec, &shot.video) {
            self.count += 1;
            self.broken = Some(false);
            return Ok(());
        }
        let number = self.count + 1;
        let Shot {
            is_whole,
            at,
            video,
        } = shot;
        let video = kessel_video::Bytes::from(video);
        let time = u64::from(number) * TICK;
        let input = EncodedInput::new(self.codec.into(), video.clone(), is_whole, time);
        match self.decoder.submit(input) {
            Err(DecodeError::Busy) => {
                return Err(Shot {
                    is_whole,
                    at,
                    video: video.into(),
                });
            }
            Ok(()) => self.decoding.push_back((number, at)),
            Err(_) => self.broken = Some(false),
        }
        self.count = number;
        Ok(())
    }

    pub fn next_picture(&mut self) -> Option<Result<Seen, Broken>> {
        loop {
            if let Some(told @ false) = &mut self.broken {
                *told = true;
                return Some(Err(Broken));
            }
            let frame = match self.decoder.poll()? {
                Ok(frame) => frame,
                Err(e) => {
                    if e == DecodeError::SessionLost {
                        self.decoder.reset();
                    }
                    self.broken.get_or_insert(false);
                    continue;
                }
            };
            let count = (frame.capture_us / TICK) as u32;
            while self
                .decoding
                .front()
                .is_some_and(|(number, _)| *number < count)
            {
                self.decoding.pop_front();
            }
            let at = self.decoding.pop_front().map_or(0, |(_, at)| at);
            match Picture::from_frame(frame) {
                Some(picture) => return Some(Ok(Seen { count, at, picture })),
                None => self.broken = Some(false),
            }
        }
    }
}

/// Between two pictures for the decoder, which only wants the time to grow.
const TICK: u64 = 1_000;

/// The decoder would believe any size, and a picture of the largest one takes
/// hundreds of megabytes. The size can also come with a picture that is said
/// not to be a whole one.
fn is_small(codec: Codec, video: &[u8]) -> bool {
    match codec {
        Codec::H264 => {
            let parts = h264::annexb_nals(video).into_iter();
            let mut sizes = parts.filter(|part| h264::nal_type(part) == Some(h264::NAL_SPS));
            sizes.all(|size| {
                let blocks = h264::parse_sps(size).map(|sps| sps.width_mbs.max(sps.height_mbs));
                blocks.is_ok_and(|blocks| blocks * 16 <= LONGEST_SIDE)
            })
        }
        Codec::Vp8 if video.first().is_some_and(|first| first & 1 == 1) => true,
        Codec::Vp8 => {
            let Some([w0, w1, h0, h1]) = video.get(6..10) else {
                return false;
            };
            let side = |low: u8, high: u8| u32::from(u16::from_le_bytes([low, high]) & 0x3FFF);
            side(*w0, *w1).max(side(*h0, *h1)) <= LONGEST_SIDE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The beginning of a stream that says how large the pictures are, with a
    /// picture behind it.
    fn h264(width: u32, height: u32) -> Vec<u8> {
        let number = |n: u32| {
            let bits = format!("{:b}", n + 1);
            "0".repeat(bits.len() - 1) + &bits
        };
        let order = [0, 0, 2, 1].map(number).concat() + "0";
        let size = [width / 16 - 1, height / 16 - 1].map(number).concat();
        let bits = order + &size + "11001";
        let mut video = vec![0, 0, 0, 1, 0x67, 66, 0, 51];
        for byte in bits.as_bytes().chunks(8) {
            let byte = format!("{:0<8}", str::from_utf8(byte).unwrap());
            video.push(u8::from_str_radix(&byte, 2).unwrap());
        }
        video.extend([0, 0, 1, 0x65, 1, 2, 3]);
        video
    }

    fn vp8(width: u16, height: u16) -> Vec<u8> {
        let [w0, w1] = width.to_le_bytes();
        let [h0, h1] = height.to_le_bytes();
        // Two more bits of each number say how to scale it.
        vec![0x10, 0, 0, 0x9D, 1, 0x2A, w0, w1 | 0x40, h0, h1, 0, 0]
    }

    #[test]
    fn huge_picture_is_not_even_tried() {
        for (width, height, is_good) in [
            (640, 368, true),
            (4096, 4096, true),
            (4112, 16, false),
            (16, 4112, false),
            (16_000, 16_000, false),
        ] {
            assert_eq!(is_small(Codec::H264, &h264(width, height)), is_good);
            let vp8 = vp8(width as u16, height as u16);
            assert_eq!(is_small(Codec::Vp8, &vp8), is_good, "{width}x{height}");
        }
        // Also a part of it that is cut off.
        for strange in [&[0, 0, 1, 0x67][..], &[0, 0, 1, 0x67, 66, 0, 51, 0]] {
            assert!(!is_small(Codec::H264, strange));
            assert!(!is_small(Codec::Vp8, strange));
        }
        // Others do not say it.
        assert!(is_small(Codec::H264, &[0, 0, 1, 0x41, 1, 2]));
        assert!(is_small(Codec::Vp8, &[0x11, 0, 0]));
    }
}
