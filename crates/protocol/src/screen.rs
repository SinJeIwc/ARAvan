//! A screen that is shown to friends. Every viewer has a stream of their own,
//! and the pictures in it are made for them: smaller or fewer if their
//! network is slow. So nothing on the way is ever lost or skipped.

use std::ops::BitOr;

use serde::{Deserialize, Serialize};

/// The whole picture of a large screen fits even when it is full of detail.
pub const MAX_SHOT_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_VIEWING_BYTES: usize = 16;

/// What someone can decode. Bits that we do not know belong to newer
/// versions.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Codecs(pub u32);

impl Codecs {
    pub const H264: Codecs = Codecs(1);
    pub const VP8: Codecs = Codecs(2);

    pub fn has(self, other: Codecs) -> bool {
        self.0 & other.0 == other.0
    }
}

impl BitOr for Codecs {
    type Output = Codecs;

    fn bitor(self, other: Codecs) -> Codecs {
        Codecs(self.0 | other.0)
    }
}

/// One picture. It tells only what has changed since the one before it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Shot {
    /// One of those that the viewer has asked for.
    pub codec: Codecs,
    /// Makes sense without the ones before it.
    pub is_whole: bool,
    /// When it was on the screen, in milliseconds since the beginning.
    pub at: u32,
    pub video: Vec<u8>,
}

/// What the viewer says in between, so that the pictures do not come faster
/// than the network and the computer can take them.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Viewing {
    /// So many shots have been shown since the beginning of the stream.
    Seen(u32),
    /// Something is wrong with the picture, a whole one is needed.
    Broken,
}

impl Shot {
    pub fn encode(&self) -> Vec<u8> {
        postcard::to_stdvec(self).expect("a shot always encodes")
    }

    pub fn decode(bytes: &[u8]) -> Option<Shot> {
        if bytes.len() > MAX_SHOT_BYTES {
            return None;
        }
        let (shot, rest): (Shot, _) = postcard::take_from_bytes(bytes).ok()?;
        let is_good = rest.is_empty() && !shot.video.is_empty() && shot.codec.0.is_power_of_two();
        is_good.then_some(shot)
    }
}

impl Viewing {
    pub fn encode(&self) -> Vec<u8> {
        postcard::to_stdvec(self).expect("it always encodes")
    }

    pub fn decode(bytes: &[u8]) -> Option<Viewing> {
        if bytes.len() > MAX_VIEWING_BYTES {
            return None;
        }
        let (viewing, rest) = postcard::take_from_bytes(bytes).ok()?;
        rest.is_empty().then_some(viewing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shot(len: usize) -> Shot {
        Shot {
            codec: Codecs::VP8,
            is_whole: true,
            at: u32::MAX,
            video: vec![7; len],
        }
    }

    #[test]
    fn shot_survives_the_way() {
        let sent = shot(30_000);
        let bytes = sent.encode();
        assert!(bytes.len() <= 30_000 + 16, "{}", bytes.len());
        assert_eq!(Shot::decode(&bytes), Some(sent));
    }

    #[test]
    fn strange_shots_are_not_taken() {
        assert_eq!(Shot::decode(&[]), None);
        assert_eq!(Shot::decode(&shot(0).encode()), None);
        assert_eq!(Shot::decode(&shot(MAX_SHOT_BYTES).encode()), None);
        let mut longer = shot(10).encode();
        longer.push(0);
        assert_eq!(Shot::decode(&longer), None);
        // Has to be one codec, and there can be new ones.
        for (codec, is_good) in [(0, false), (1, true), (3, false), (1 << 9, true)] {
            let codec = Codecs(codec);
            let sent = Shot { codec, ..shot(10) };
            assert_eq!(Shot::decode(&sent.encode()).is_some(), is_good);
        }
    }

    #[test]
    fn viewer_says_little() {
        for (viewing, bytes) in [
            (Viewing::Seen(300), &[0, 0xAC, 2][..]),
            (Viewing::Broken, &[1]),
        ] {
            assert_eq!(viewing.encode(), bytes);
            assert_eq!(Viewing::decode(bytes), Some(viewing));
        }
        for strange in [&[][..], &[2], &[1, 0], &[0; 17]] {
            assert_eq!(Viewing::decode(strange), None);
        }
    }

    #[test]
    fn codecs_are_compared_by_bits() {
        let both = Codecs::H264 | Codecs::VP8;
        assert!(both.has(Codecs::H264) && both.has(Codecs::VP8));
        assert!(!Codecs::VP8.has(Codecs::H264) && !Codecs::VP8.has(both));
        assert!(Codecs(0xF0 | 1).has(Codecs::H264));
    }
}
