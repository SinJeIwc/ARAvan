//! Sound of a call. It goes in datagrams: what is lost is not sent again, it
//! would come too late.

use serde::{Deserialize, Serialize};

/// Opus never makes a longer one.
pub const MAX_SOUND_BYTES: usize = 1275;
pub const MAX_VOICE_BYTES: usize = 4096;
pub const MAX_VOICE_FRAMES: usize = 4;

/// The newest frame comes first. The older ones have been sent before and are
/// here in case they were lost.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Voice {
    /// The same as in [`crate::Seat`]. Anything else was sent before the
    /// person came in again.
    pub take: u32,
    pub frames: Vec<VoiceFrame>,
}

/// 10 or 20 ms of sound, 48 000 samples in a second.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct VoiceFrame {
    /// They go one after another, so it is clear when one is lost.
    pub number: u32,
    /// When it begins, in samples. Jumps after silence, which is not sent.
    pub at: u32,
    /// In Opus.
    pub sound: Vec<u8>,
}

impl Voice {
    pub fn encode(&self) -> Vec<u8> {
        postcard::to_stdvec(self).expect("a voice always encodes")
    }

    pub fn decode(bytes: &[u8]) -> Option<Voice> {
        if bytes.len() > MAX_VOICE_BYTES {
            return None;
        }
        let (voice, rest): (Voice, _) = postcard::take_from_bytes(bytes).ok()?;
        let fits = |frame: &VoiceFrame| (1..=MAX_SOUND_BYTES).contains(&frame.sound.len());
        let is_good = rest.is_empty()
            && (1..=MAX_VOICE_FRAMES).contains(&voice.frames.len())
            && voice.frames.iter().all(fits);
        is_good.then_some(voice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(number: u32, len: usize) -> VoiceFrame {
        VoiceFrame {
            number,
            at: number.wrapping_mul(960),
            sound: vec![7; len],
        }
    }

    fn voice(frames: Vec<VoiceFrame>) -> Voice {
        Voice {
            take: u32::MAX,
            frames,
        }
    }

    #[test]
    fn voice_survives_the_way() {
        let sent = voice(vec![frame(u32::MAX, 240), frame(u32::MAX - 1, 1)]);
        let bytes = sent.encode();
        // As little as possible besides the sound itself.
        assert!(bytes.len() <= 241 + 32, "{}", bytes.len());
        assert_eq!(Voice::decode(&bytes), Some(sent));
    }

    #[test]
    fn strange_voice_is_not_taken() {
        let longest = voice(vec![frame(1, MAX_SOUND_BYTES)]);
        assert_eq!(Voice::decode(&longest.encode()), Some(longest));
        let too_many = (0..=MAX_VOICE_FRAMES as u32).map(|n| frame(n, 10));
        for strange in [
            vec![],
            vec![frame(1, 0)],
            vec![frame(1, MAX_SOUND_BYTES + 1)],
            too_many.collect(),
        ] {
            assert_eq!(Voice::decode(&voice(strange).encode()), None);
        }
        assert_eq!(Voice::decode(&[]), None);
        assert_eq!(Voice::decode(&[0; MAX_VOICE_BYTES + 1]), None);
        let mut longer = voice(vec![frame(1, 10)]).encode();
        longer.push(0);
        assert_eq!(Voice::decode(&longer), None);
    }
}
