//! Short sounds that a person plays into a call. The friends hear them along
//! with the voice, and so does the person themselves.
//!
//! A sound is brought to 48 kHz and two channels once, while it is read, and
//! never again: on a tick there is only adding left.

use std::fmt;
use std::sync::Arc;

use crate::voice::{RATE, SILENCE, TICK, Tick};

/// Anything larger is not a short sound, and we will not read it.
const LARGEST: usize = 16 << 20;
/// More than this at once is a wall of noise. The oldest one makes room.
const AT_ONCE: usize = 8;

/// Why a file cannot be played.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NotASound {
    /// Not a WAVE file at all.
    Strange,
    /// A kind of WAVE we cannot read.
    Unknown,
    /// Too long to be a short sound.
    Huge,
    /// There is no sound in it.
    Empty,
}

impl fmt::Display for NotASound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let said = match self {
            NotASound::Strange => "not a WAVE file",
            NotASound::Unknown => "a kind of WAVE we cannot read",
            NotASound::Huge => "too long for a short sound",
            NotASound::Empty => "no sound in it",
        };
        f.write_str(said)
    }
}

impl std::error::Error for NotASound {}

/// A sound ready to play: 48 kHz, left and right one after another.
#[derive(PartialEq, Debug)]
pub struct Sample {
    sound: Vec<f32>,
}

impl Sample {
    /// How long it plays, in ticks of 10 ms.
    pub fn ticks(&self) -> usize {
        self.sound.len().div_ceil(TICK * 2)
    }

    /// Reads a WAVE file. Whatever it was, what comes out plays at once.
    pub fn read(bytes: &[u8]) -> Result<Sample, NotASound> {
        if bytes.len() > LARGEST {
            return Err(NotASound::Huge);
        }
        let (format, data) = chunks(bytes)?;
        let sound = format.decode(data)?;
        if sound.is_empty() {
            return Err(NotASound::Empty);
        }
        let sound = to_two_channels(sound, format.channels);
        let sound = to_our_rate(sound, format.rate);
        match sound.is_empty() {
            true => Err(NotASound::Empty),
            false => Ok(Sample { sound }),
        }
    }
}

/// What plays now and how far it has come.
struct Playing {
    sound: Arc<Sample>,
    at: usize,
}

/// The sounds a person plays into the call.
pub struct Board {
    playing: Vec<Playing>,
    last: Tick,
}

impl Default for Board {
    fn default() -> Board {
        Board {
            playing: Vec::new(),
            last: SILENCE,
        }
    }
}

impl Board {
    /// One more sound from the very beginning. Several at once are added up.
    pub fn play(&mut self, sound: Arc<Sample>) {
        if self.playing.len() >= AT_ONCE {
            self.playing.remove(0);
        }
        self.playing.push(Playing { sound, at: 0 });
    }

    pub fn stop(&mut self) {
        self.playing.clear();
    }

    pub fn is_playing(&self) -> bool {
        !self.playing.is_empty()
    }

    /// One tick on, and what has ended is forgotten. Silence when nothing
    /// plays.
    pub fn tick(&mut self) -> Tick {
        let mut sum = SILENCE;
        for one in &mut self.playing {
            let left = &one.sound.sound[one.at.min(one.sound.sound.len())..];
            for (sum, sample) in sum.iter_mut().zip(left) {
                *sum += sample;
            }
            one.at += sum.len().min(left.len());
        }
        self.playing.retain(|one| one.at < one.sound.sound.len());
        // Two loud sounds together must not tear.
        sum.iter_mut()
            .for_each(|sample| *sample = sample.clamp(-1.0, 1.0));
        self.last = sum;
        sum
    }

    /// The tick that [`Board::tick`] gave last, for another thread that needs
    /// the same sound without moving it on.
    pub fn last(&self) -> &Tick {
        &self.last
    }
}

/// What the `fmt ` chunk of a WAVE file says.
#[derive(Clone, Copy)]
struct Format {
    kind: u16,
    channels: u16,
    rate: u32,
    bits: u16,
}

/// Plain samples, and the same written as floating point.
const PCM: u16 = 1;
const FLOAT: u16 = 3;
/// The real kind is then in the tail of the chunk.
const EXTENSIBLE: u16 = 0xfffe;

fn chunks(bytes: &[u8]) -> Result<(Format, &[u8]), NotASound> {
    let riff = bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WAVE";
    if !riff {
        return Err(NotASound::Strange);
    }
    let (mut format, mut data, mut at) = (None, None, 12);
    while at + 8 <= bytes.len() {
        let name = &bytes[at..at + 4];
        let size = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
        let from = at + 8;
        let to = from.saturating_add(size).min(bytes.len());
        match name {
            b"fmt " => format = Some(Format::read(&bytes[from..to])?),
            b"data" => data = Some(&bytes[from..to]),
            _ => {}
        }
        // Chunks are padded to an even length, and a chunk of no length must
        // still move us on.
        at = from.saturating_add(size).saturating_add(size & 1);
    }
    match (format, data) {
        (Some(format), Some(data)) => Ok((format, data)),
        _ => Err(NotASound::Strange),
    }
}

impl Format {
    fn read(chunk: &[u8]) -> Result<Format, NotASound> {
        if chunk.len() < 16 {
            return Err(NotASound::Strange);
        }
        let two = |at: usize| u16::from_le_bytes(chunk[at..at + 2].try_into().unwrap());
        let four = |at: usize| u32::from_le_bytes(chunk[at..at + 4].try_into().unwrap());
        let mut kind = two(0);
        if kind == EXTENSIBLE {
            if chunk.len() < 26 {
                return Err(NotASound::Unknown);
            }
            kind = two(24);
        }
        Ok(Format {
            kind,
            channels: two(2),
            rate: four(4),
            bits: two(14),
        })
    }

    /// Every sample as a number from -1 to 1, channels still woven together.
    fn decode(&self, data: &[u8]) -> Result<Vec<f32>, NotASound> {
        if self.channels == 0 || self.rate == 0 {
            return Err(NotASound::Strange);
        }
        if self.channels > 2 {
            return Err(NotASound::Unknown);
        }
        let read: fn(&[u8]) -> f32 = match (self.kind, self.bits) {
            (PCM, 8) => |one| (f32::from(one[0]) - 128.0) / 128.0,
            (PCM, 16) => |one| f32::from(i16::from_le_bytes([one[0], one[1]])) / 32_768.0,
            // The three bytes are put at the top, so the sign comes out right.
            (PCM, 24) => {
                |one| i32::from_le_bytes([0, one[0], one[1], one[2]]) as f32 / 2_147_483_648.0
            }
            (PCM, 32) => {
                |one| i32::from_le_bytes([one[0], one[1], one[2], one[3]]) as f32 / 2_147_483_648.0
            }
            (FLOAT, 32) => |one| f32::from_le_bytes([one[0], one[1], one[2], one[3]]),
            _ => return Err(NotASound::Unknown),
        };
        let width = usize::from(self.bits / 8);
        let whole = data.len() / width / usize::from(self.channels) * usize::from(self.channels);
        let samples = (0..whole).map(|at| read(&data[at * width..(at + 1) * width]));
        Ok(samples.map(|sample| sample.clamp(-1.0, 1.0)).collect())
    }
}

/// One channel is played on both sides; two are left as they are.
fn to_two_channels(sound: Vec<f32>, channels: u16) -> Vec<f32> {
    match channels {
        1 => sound.iter().flat_map(|sample| [*sample, *sample]).collect(),
        _ => sound,
    }
}

/// Straight between the two nearest samples. For a short sound that is
/// enough, and it saves us a library.
fn to_our_rate(sound: Vec<f32>, rate: u32) -> Vec<f32> {
    if rate as usize == RATE {
        return sound;
    }
    let pairs = sound.len() / 2;
    if pairs == 0 {
        return vec![];
    }
    let after = (pairs as f64 * RATE as f64 / f64::from(rate)).round() as usize;
    let mut out = Vec::with_capacity(after * 2);
    for pair in 0..after {
        let where_at = pair as f64 * f64::from(rate) / RATE as f64;
        let before = (where_at as usize).min(pairs - 1);
        let next = (before + 1).min(pairs - 1);
        let part = (where_at - before as f64) as f32;
        for side in 0..2 {
            let (a, b) = (sound[before * 2 + side], sound[next * 2 + side]);
            out.push(a + (b - a) * part);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A WAVE file of floating point samples at our own rate.
    fn wave(rate: u32, channels: u16, samples: &[f32]) -> Vec<u8> {
        let mut data = Vec::new();
        for sample in samples {
            data.extend(sample.to_le_bytes());
        }
        let mut fmt = Vec::new();
        fmt.extend(FLOAT.to_le_bytes());
        fmt.extend(channels.to_le_bytes());
        fmt.extend(rate.to_le_bytes());
        fmt.extend(0u32.to_le_bytes());
        fmt.extend(0u16.to_le_bytes());
        fmt.extend(32u16.to_le_bytes());
        let mut out = Vec::new();
        out.extend(b"RIFF");
        out.extend(((4 + 8 + fmt.len() + 8 + data.len()) as u32).to_le_bytes());
        out.extend(b"WAVE");
        out.extend(b"fmt ");
        out.extend((fmt.len() as u32).to_le_bytes());
        out.extend(fmt);
        out.extend(b"data");
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(data);
        out
    }

    /// Two channels at our own rate, as long as one tick and a bit.
    fn a_sound(loud: f32, pairs: usize) -> Arc<Sample> {
        let samples = vec![loud; pairs * 2];
        Arc::new(Sample::read(&wave(RATE as u32, 2, &samples)).expect("our own kind"))
    }

    #[test]
    fn a_sound_of_our_own_rate_is_kept_as_it_is() {
        let sample = Sample::read(&wave(RATE as u32, 2, &[0.5, -0.5, 0.25, -0.25])).unwrap();
        assert_eq!(sample.sound, [0.5, -0.5, 0.25, -0.25]);
    }

    #[test]
    fn one_channel_is_heard_on_both_sides() {
        let sample = Sample::read(&wave(RATE as u32, 1, &[0.5, -0.25])).unwrap();
        assert_eq!(sample.sound, [0.5, 0.5, -0.25, -0.25]);
    }

    #[test]
    fn another_rate_is_brought_to_ours() {
        let half = (RATE / 2) as u32;
        let sample = Sample::read(&wave(half, 2, &[0.0, 0.0, 1.0, 1.0])).unwrap();
        // Twice as slow means twice as many samples, and the one in between
        // is halfway up.
        assert_eq!(sample.sound.len(), 8, "{:?}", sample.sound);
        assert_eq!(sample.sound[0], 0.0);
        assert_eq!(sample.sound[2], 0.5, "halfway between the two");
        assert_eq!(sample.sound[4], 1.0);
    }

    #[test]
    fn nothing_playing_is_silence() {
        let mut board = Board::default();
        assert!(!board.is_playing());
        assert_eq!(board.tick(), SILENCE);
        assert_eq!(board.last(), &SILENCE);
    }

    #[test]
    fn a_short_sound_ends_and_is_forgotten() {
        let mut board = Board::default();
        // Half a tick, so one tick is enough to play all of it.
        board.play(a_sound(0.5, TICK / 2));
        assert!(board.is_playing());
        let tick = board.tick();
        assert_eq!(tick[0], 0.5, "the beginning is heard");
        assert_eq!(tick[TICK], 0.0, "and after it, silence");
        assert!(!board.is_playing(), "it is over");
        assert_eq!(board.tick(), SILENCE);
    }

    #[test]
    fn a_long_sound_goes_on_over_ticks() {
        let mut board = Board::default();
        board.play(a_sound(0.25, TICK * 2));
        assert_eq!(board.tick()[0], 0.25);
        assert!(board.is_playing(), "there is a tick left");
        assert_eq!(board.tick()[0], 0.25);
        assert!(!board.is_playing());
    }

    #[test]
    fn two_sounds_at_once_are_added_up() {
        let mut board = Board::default();
        board.play(a_sound(0.25, TICK));
        board.play(a_sound(0.5, TICK));
        assert_eq!(board.tick()[0], 0.75);
    }

    #[test]
    fn two_loud_sounds_together_do_not_tear() {
        let mut board = Board::default();
        board.play(a_sound(0.9, TICK));
        board.play(a_sound(0.9, TICK));
        assert_eq!(board.tick()[0], 1.0, "as loud as it goes, and no louder");
    }

    #[test]
    fn the_oldest_makes_room_when_there_are_too_many() {
        let mut board = Board::default();
        for _ in 0..AT_ONCE + 3 {
            board.play(a_sound(0.1, TICK));
        }
        assert_eq!(board.playing.len(), AT_ONCE);
    }

    #[test]
    fn stopping_leaves_nothing_playing() {
        let mut board = Board::default();
        board.play(a_sound(0.5, TICK * 4));
        board.stop();
        assert!(!board.is_playing());
        assert_eq!(board.tick(), SILENCE);
    }

    #[test]
    fn the_last_tick_is_the_one_just_given() {
        let mut board = Board::default();
        board.play(a_sound(0.5, TICK * 2));
        let tick = board.tick();
        assert_eq!(board.last(), &tick);
    }

    #[test]
    fn what_is_not_a_wave_file_is_not_played() {
        assert_eq!(Sample::read(b""), Err(NotASound::Strange));
        assert_eq!(Sample::read(b"not a sound at all"), Err(NotASound::Strange));
        let mut torn = wave(RATE as u32, 2, &[0.5, 0.5]);
        torn.truncate(20);
        assert_eq!(Sample::read(&torn), Err(NotASound::Strange));
    }

    #[test]
    fn a_wave_file_with_no_sound_in_it_is_not_played() {
        assert_eq!(
            Sample::read(&wave(RATE as u32, 2, &[])),
            Err(NotASound::Empty)
        );
    }

    #[test]
    fn a_kind_of_wave_we_cannot_read_is_refused() {
        let mut odd = wave(RATE as u32, 2, &[0.5, 0.5]);
        // The kind is the first thing in the `fmt ` chunk, which begins at 20.
        odd[20..22].copy_from_slice(&7u16.to_le_bytes());
        assert_eq!(Sample::read(&odd), Err(NotASound::Unknown));
    }

    #[test]
    fn more_than_two_channels_is_refused() {
        assert_eq!(
            Sample::read(&wave(RATE as u32, 6, &[0.1; 12])),
            Err(NotASound::Unknown)
        );
    }

    #[test]
    fn a_huge_file_is_not_read_at_all() {
        assert_eq!(Sample::read(&vec![0; LARGEST + 1]), Err(NotASound::Huge));
    }

    /// A chunk of no length must not hold us there for ever.
    #[test]
    fn a_chunk_of_no_length_does_not_go_round_for_ever() {
        let mut bytes = Vec::new();
        bytes.extend(b"RIFF");
        bytes.extend(0u32.to_le_bytes());
        bytes.extend(b"WAVE");
        for _ in 0..4 {
            bytes.extend(b"junk");
            bytes.extend(0u32.to_le_bytes());
        }
        assert_eq!(Sample::read(&bytes), Err(NotASound::Strange));
    }
}
