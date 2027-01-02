//! A voice note: a short recording of one person that goes to friends as a
//! file like any other.
//!
//! It is Opus inside Ogg. Every device keeps the whole history, so the size
//! is not a detail: a minute of speech is about 180 KB this way and almost
//! two megabytes as a plain wave. Opus is already here for calls, and the Ogg
//! around it is written by hand, which is a page header and a checksum: a
//! dependency for that much would cost more than it saves. The file opens in
//! any ordinary player, so a friend can keep it.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use ropus::{Application, Bitrate, Channels, DecodeMode, Decoder, Encoder, Signal};

use crate::sound::{Choice, Line, Sound, Trouble};
use crate::voice::{RATE, SILENCE, Tick};

/// What Opus works on here: 20 ms of one channel, two ticks of the
/// microphone. Shorter frames spend more of the file on their own headers.
const FRAME: usize = RATE / 50;

/// A file is not a call: there is no hurry and no datagram to fit into, so
/// speech can have fewer bytes than it gets on the wire.
const BITS: u32 = 24_000;

/// What the encoder swallows before it says anything, in samples. Whoever
/// plays the note throws this much away, or it begins with a click.
const AHEAD: u16 = 312;

/// Nobody reads out a lecture in a chat, and a recording that was forgotten
/// about must not eat the disk.
pub const LONGEST: Duration = Duration::from_secs(300);

/// Opus never makes a longer frame than this, and never decodes to more than
/// 120 ms at once.
const MOST_BYTES: usize = 1275;
const MOST_SAMPLES: usize = RATE * 120 / 1000;

/// One note is one stream, so the number only has to be the same on every
/// page of it.
const OURS: u32 = 0x4152_4156;

/// How many packets go on one page. A page is 27 bytes plus a byte for every
/// packet on it, so one of these holds a second of speech and costs under a
/// tenth of a percent.
const PER_PAGE: usize = 50;

/// A file that we will not read. The person who sent it may be on a newer
/// version, or the file may simply be broken.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NotANote {
    /// It is not an Ogg Opus file at all.
    Strange,
    /// It is one, but there is no sound in it.
    Empty,
    /// It is too big to be somebody speaking.
    Huge,
}

impl fmt::Display for NotANote {
    fn fmt(&self, page: &mut fmt::Formatter<'_>) -> fmt::Result {
        let said = match self {
            NotANote::Strange => "this is not a voice note",
            NotANote::Empty => "there is no sound in this note",
            NotANote::Huge => "this note is too long to be speech",
        };
        page.write_str(said)
    }
}

impl std::error::Error for NotANote {}

/// A recording that is still going on. The microphone feeds it tick by tick
/// and it hands back a file at the end.
pub struct Recording {
    encoder: Encoder,
    waiting: Vec<f32>,
    packets: Vec<Vec<u8>>,
    samples: u64,
}

impl Default for Recording {
    fn default() -> Recording {
        Recording::new()
    }
}

impl Recording {
    pub fn new() -> Recording {
        let encoder = Encoder::builder(RATE as u32, Channels::Mono, Application::Voip)
            .signal(Signal::Voice)
            .bitrate(Bitrate::Bits(BITS))
            .build()
            .expect("these settings are good on every computer");
        Recording {
            encoder,
            waiting: Vec::with_capacity(FRAME),
            packets: Vec::new(),
            samples: 0,
        }
    }

    /// Takes one tick from the microphone. Both ears of it say the same
    /// thing, so only one goes into the note.
    pub fn hear(&mut self, tick: &Tick) {
        if self.is_full() {
            return;
        }
        let pairs = tick.as_chunks::<2>().0;
        self.waiting
            .extend(pairs.iter().map(|pair| (pair[0] + pair[1]) / 2.0));
        while self.waiting.len() >= FRAME {
            let mut sound = vec![0; MOST_BYTES];
            // One frame that the encoder would not take is not worth telling
            // the person about; the note simply has a gap there.
            if let Ok(len) = self
                .encoder
                .encode_float(&self.waiting[..FRAME], &mut sound)
            {
                sound.truncate(len);
                self.packets.push(sound);
                self.samples += FRAME as u64;
            }
            self.waiting.drain(..FRAME);
        }
    }

    /// How much has been said so far.
    pub fn how_long(&self) -> Duration {
        Duration::from_secs_f64(self.samples as f64 / RATE as f64)
    }

    /// A recording stops taking sound once it is this long, so that one that
    /// was started and forgotten cannot grow without end.
    pub fn is_full(&self) -> bool {
        self.how_long() >= LONGEST
    }

    /// The file, ready to go to friends. `None` when nothing was said: an
    /// empty note is a mistake, not a message.
    pub fn finish(self) -> Option<Vec<u8>> {
        if self.packets.is_empty() {
            return None;
        }
        let mut file = Vec::new();
        let mut seq = 0;
        page(&mut file, 2, 0, seq, &[head()]);
        seq += 1;
        page(&mut file, 0, 0, seq, &[tags()]);
        let mut done = 0;
        let mut samples = 0;
        while done < self.packets.len() {
            let taking = fitting(&self.packets[done..]);
            let here = &self.packets[done..done + taking];
            done += taking;
            samples += (here.len() * FRAME) as u64;
            let last = done == self.packets.len();
            seq += 1;
            page(
                &mut file,
                if last { 4 } else { 0 },
                samples + u64::from(AHEAD),
                seq,
                here,
            );
        }
        Some(file)
    }
}

/// What was said, as the speakers want it: one channel at [`RATE`].
#[derive(Clone, PartialEq, Debug)]
pub struct Note {
    sound: Vec<f32>,
}

impl Note {
    /// Reads a note that came from a friend. Everything here is untrusted:
    /// whatever does not parse is refused rather than guessed at.
    pub fn read(bytes: &[u8]) -> Result<Note, NotANote> {
        if bytes.len() > 64 << 20 {
            return Err(NotANote::Huge);
        }
        let packets = unpage(bytes)?;
        let mut packets = packets.into_iter();
        let ahead = match packets.next() {
            Some(first) => skip(&first)?,
            None => return Err(NotANote::Strange),
        };
        // The tags carry a vendor string and nothing we need.
        let tags = packets.next().ok_or(NotANote::Strange)?;
        if !tags.starts_with(b"OpusTags") {
            return Err(NotANote::Strange);
        }
        let mut decoder =
            Decoder::new(RATE as u32, Channels::Mono).map_err(|_| NotANote::Strange)?;
        let mut sound = Vec::new();
        for packet in packets {
            let mut out = vec![0.0; MOST_SAMPLES];
            let Ok(len) = decoder.decode_float(&packet, &mut out, DecodeMode::Normal) else {
                // A broken packet in the middle is a gap, not a dead note.
                continue;
            };
            out.truncate(len);
            sound.append(&mut out);
            if sound.len() > RATE * LONGEST.as_secs() as usize {
                return Err(NotANote::Huge);
            }
        }
        let ahead = usize::from(ahead).min(sound.len());
        sound.drain(..ahead);
        if sound.is_empty() {
            return Err(NotANote::Empty);
        }
        Ok(Note { sound })
    }

    pub fn how_long(&self) -> Duration {
        Duration::from_secs_f64(self.sound.len() as f64 / RATE as f64)
    }

    /// The sound itself, one channel.
    pub fn sound(&self) -> &[f32] {
        &self.sound
    }
}

/// A recording with the microphone open. While it lives the microphone is
/// ours; dropping it closes the device and throws away what was said.
pub struct Recorder {
    said: Arc<Mutex<Recording>>,
    _devices: Box<dyn Send + Sync>,
}

impl Recorder {
    /// Opens the microphone and starts taking sound at once: whoever pressed
    /// the button has already begun speaking.
    pub fn start(
        sound: &dyn Sound,
        choice: Choice,
        trouble: impl Fn(Trouble) + Send + Sync + 'static,
    ) -> Recorder {
        let said = Arc::new(Mutex::new(Recording::new()));
        let hearing = said.clone();
        let line = Line {
            heard: Box::new(move |tick| lock(&hearing).hear(tick)),
            // The speakers stay quiet. A recording is not a call, and hearing
            // your own voice in your ears while you talk is horrible.
            next: Box::new(|| SILENCE),
            trouble: Box::new(trouble),
        };
        Recorder {
            said,
            _devices: sound.open(choice, line),
        }
    }

    /// How much has been said, for the window to show while it goes on.
    pub fn how_long(&self) -> Duration {
        lock(&self.said).how_long()
    }

    pub fn is_full(&self) -> bool {
        lock(&self.said).is_full()
    }

    /// Closes the microphone and hands back the file, or `None` if nothing
    /// was said into it.
    pub fn finish(self) -> Option<Vec<u8>> {
        let said = std::mem::take(&mut *lock(&self.said));
        said.finish()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A thread that panicked while holding the sound is no reason to take the
    // whole program down with it.
    mutex.lock().unwrap_or_else(|held| held.into_inner())
}

/// The first packet of the file: what the sound is and how much of its start
/// to throw away.
fn head() -> Vec<u8> {
    let mut head = Vec::with_capacity(19);
    head.extend_from_slice(b"OpusHead");
    head.push(1);
    head.push(1);
    head.extend_from_slice(&AHEAD.to_le_bytes());
    head.extend_from_slice(&(RATE as u32).to_le_bytes());
    head.extend_from_slice(&0i16.to_le_bytes());
    head.push(0);
    head
}

fn tags() -> Vec<u8> {
    let who = b"ARAvan";
    let mut tags = Vec::new();
    tags.extend_from_slice(b"OpusTags");
    tags.extend_from_slice(&(who.len() as u32).to_le_bytes());
    tags.extend_from_slice(who);
    tags.extend_from_slice(&0u32.to_le_bytes());
    tags
}

/// How much of the start the player throws away, out of the first packet.
fn skip(head: &[u8]) -> Result<u16, NotANote> {
    if !head.starts_with(b"OpusHead") || head.len() < 19 {
        return Err(NotANote::Strange);
    }
    let ahead = [head[10], head[11]];
    Ok(u16::from_le_bytes(ahead))
}

/// How many of these packets fit on one page: a page holds 255 pieces at most
/// and we put a second of speech on it.
fn fitting(packets: &[Vec<u8>]) -> usize {
    let mut pieces = 0;
    for (at, packet) in packets.iter().enumerate() {
        let needs = packet.len() / 255 + 1;
        if at > 0 && (pieces + needs > 255 || at >= PER_PAGE) {
            return at;
        }
        pieces += needs;
    }
    packets.len()
}

/// Writes one page: its header, the length of every packet on it, and the
/// packets themselves.
fn page(into: &mut Vec<u8>, kind: u8, granule: u64, seq: u32, packets: &[Vec<u8>]) {
    let begin = into.len();
    let mut pieces = Vec::new();
    for packet in packets {
        let mut left = packet.len();
        while left >= 255 {
            pieces.push(255);
            left -= 255;
        }
        pieces.push(left as u8);
    }
    into.extend_from_slice(b"OggS");
    into.push(0);
    into.push(kind);
    into.extend_from_slice(&granule.to_le_bytes());
    into.extend_from_slice(&OURS.to_le_bytes());
    into.extend_from_slice(&seq.to_le_bytes());
    into.extend_from_slice(&0u32.to_le_bytes());
    into.push(pieces.len() as u8);
    into.extend_from_slice(&pieces);
    for packet in packets {
        into.extend_from_slice(packet);
    }
    let sum = sum(&into[begin..]);
    into[begin + 22..begin + 26].copy_from_slice(&sum.to_le_bytes());
}

/// Takes the pages apart again. A packet may be cut across two pages, so the
/// pieces are gathered until one of them is short.
fn unpage(bytes: &[u8]) -> Result<Vec<Vec<u8>>, NotANote> {
    let mut packets = Vec::new();
    let mut growing: Vec<u8> = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let rest = &bytes[at..];
        if rest.len() < 27 || !rest.starts_with(b"OggS") {
            return Err(NotANote::Strange);
        }
        let count = usize::from(rest[26]);
        let head = 27 + count;
        let size: usize = match rest.get(27..head) {
            Some(pieces) => pieces.iter().map(|piece| usize::from(*piece)).sum(),
            None => return Err(NotANote::Strange),
        };
        if rest.len() < head + size {
            return Err(NotANote::Strange);
        }
        let mut body = &rest[head..head + size];
        for piece in &rest[27..head] {
            let piece = usize::from(*piece);
            growing.extend_from_slice(&body[..piece]);
            body = &body[piece..];
            // A piece shorter than the whole says the packet ends here.
            if piece < 255 {
                packets.push(std::mem::take(&mut growing));
            }
        }
        at += head + size;
    }
    if !growing.is_empty() {
        packets.push(growing);
    }
    Ok(packets)
}

/// The checksum that Ogg wants: the plain one, over the whole page with the
/// four bytes of the sum itself left at zero.
fn sum(page: &[u8]) -> u32 {
    let mut sum: u32 = 0;
    for byte in page {
        let top = (sum >> 24) as u8;
        sum = (sum << 8) ^ TABLE[usize::from(top ^ byte)];
    }
    sum
}

static TABLE: [u32; 256] = table();

const fn table() -> [u32; 256] {
    let mut table = [0; 256];
    let mut at = 0;
    while at < 256 {
        let mut sum = (at as u32) << 24;
        let mut bit = 0;
        while bit < 8 {
            sum = if sum & 0x8000_0000 != 0 {
                (sum << 1) ^ 0x04c1_1db7
            } else {
                sum << 1
            };
            bit += 1;
        }
        table[at] = sum;
        at += 1;
    }
    table
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::{SILENCE, TICK};

    /// A second of somebody humming, as the microphone would hand it over.
    fn humming(ticks: usize) -> Vec<Tick> {
        (0..ticks)
            .map(|n| {
                let mut tick = SILENCE;
                for (at, sample) in tick.iter_mut().enumerate() {
                    let sample_at = (n * TICK + at / 2) as f32;
                    let turn = sample_at / RATE as f32 * 440.0 * std::f32::consts::TAU;
                    *sample = turn.sin() * 0.3;
                }
                tick
            })
            .collect()
    }

    fn said(ticks: usize) -> Vec<u8> {
        let mut recording = Recording::new();
        for tick in humming(ticks) {
            recording.hear(&tick);
        }
        recording.finish().expect("something was said")
    }

    #[test]
    fn what_was_said_comes_back() {
        let note = Note::read(&said(100)).expect("our own file");
        let long = note.how_long().as_secs_f32();
        assert!((0.9..=1.01).contains(&long), "a second, not {long}");
        let loudest = note
            .sound()
            .iter()
            .fold(0.0f32, |most, s| most.max(s.abs()));
        assert!(loudest > 0.1, "the humming is in there, not {loudest}");
    }

    #[test]
    fn a_note_nobody_spoke_into_is_not_a_note() {
        assert!(Recording::new().finish().is_none());
    }

    #[test]
    fn silence_is_still_a_note() {
        let mut recording = Recording::new();
        for _ in 0..50 {
            recording.hear(&SILENCE);
        }
        let file = recording.finish().expect("half a second of quiet");
        let note = Note::read(&file).expect("our own file");
        assert!(note.how_long().as_secs_f32() > 0.4);
    }

    #[test]
    fn the_file_is_ogg_opus_and_opens_anywhere() {
        let file = said(10);
        assert!(file.starts_with(b"OggS"), "a page comes first");
        let found = |what: &[u8]| file.windows(what.len()).any(|here| here == what);
        assert!(found(b"OpusHead"), "it says what the sound is");
        assert!(found(b"OpusTags"), "and who made it");
    }

    #[test]
    fn a_file_that_is_not_a_note_is_refused() {
        assert_eq!(Note::read(b"hello there"), Err(NotANote::Strange));
        assert_eq!(Note::read(&[]), Err(NotANote::Strange));
    }

    #[test]
    fn a_note_that_was_cut_off_is_refused() {
        let file = said(20);
        let half = &file[..file.len() / 2];
        assert_eq!(Note::read(half), Err(NotANote::Strange));
    }

    /// A page says how much it holds. One that lies about it must not send us
    /// reading past the end of the file.
    #[test]
    fn a_page_that_lies_about_its_size_is_refused() {
        let mut file = said(20);
        file[26] = 255;
        assert_eq!(Note::read(&file), Err(NotANote::Strange));
    }

    #[test]
    fn a_recording_stops_once_it_is_long_enough() {
        let mut recording = Recording::new();
        assert!(!recording.is_full());
        // A hundred ticks is a second, and the limit is five minutes.
        for _ in 0..(100 * LONGEST.as_secs() + 100) {
            recording.hear(&SILENCE);
        }
        assert!(recording.is_full());
        let long = recording.how_long();
        assert!(long <= LONGEST + Duration::from_millis(20), "{long:?}");
    }
}
