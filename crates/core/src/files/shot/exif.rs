//! Exif in pictures: the date is read, and the place is covered with zeros.
//!
//! Each format keeps it in a box of its own, and some files are several pictures
//! one after another. The beginning of Exif looks the same everywhere, so it is
//! searched for in the whole file.

use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;

use aravan_protocol::Taken;

use super::{Patch, part, when};

pub struct Found {
    pub taken: Taken,
    pub place: Vec<Patch>,
}

pub fn read(file: &mut (impl Read + Seek)) -> io::Result<Found> {
    let Marks {
        mut tiffs,
        mut place,
    } = search(file)?;
    if is_raw(file)? && tiffs.first() != Some(&0) {
        tiffs.insert(0, 0);
    }
    let mut taken = Taken::Unknown;
    for at in tiffs {
        let before = part(file, at.saturating_sub(FRONT), FRONT.min(at) as usize)?;
        let room = if at == 0 { RAW } else { room(&before) };
        let bytes = part(file, at, room)?;
        let tiff = Tiff::new(&bytes);
        if taken == Taken::Unknown {
            taken = tiff.taken().unwrap_or(Taken::Unknown);
        }
        let hidden = tiff.place().unwrap_or_default().into_iter();
        place.extend(hidden.map(|range| Patch::zeros(at + range.start as u64, range.len())));
    }
    if !place.is_empty() && part(file, 0, PNG.len())? == PNG {
        let sums = new_sums(file, &place)?;
        place.extend(sums);
    }
    Ok(Found { taken, place })
}

/// A photo as the camera saw it, which is one large Exif itself.
pub fn is_raw(file: &mut (impl Read + Seek)) -> io::Result<bool> {
    Ok(is_tiff(&part(file, 0, 4)?))
}

/// Tables of a raw photo may lie anywhere in it. Phones make them of up to a
/// hundred megabytes.
const RAW: usize = 128 * 1024 * 1024;
/// Everything of one Exif is within this.
const WINDOW: usize = 256 * 1024;
/// How much of what stands in front of it is looked at.
const FRONT: u64 = 10;

/// How long Exif may be. If its end is missing, whatever comes after it is
/// somebody else's.
fn room(before: &[u8]) -> usize {
    let len = match before {
        [0xFF, 0xE1, high, low, b'E', b'x', b'i', b'f', 0, 0] => {
            usize::from(u16::from_be_bytes([*high, *low])).saturating_sub(8)
        }
        [_, _, len @ .., b'e', b'X', b'I', b'f'] if len.len() == 4 => len
            .iter()
            .fold(0, |sum, byte| (sum << 8) | usize::from(*byte)),
        [_, _, b'E', b'X', b'I', b'F', len @ ..] if len.len() == 4 => {
            let bytes = len.iter().rev();
            bytes.fold(0, |sum, byte| (sum << 8) | usize::from(*byte))
        }
        _ => WINDOW,
    };
    len.min(WINDOW)
}
/// A few pictures may lie in one file, but not that many.
const MAX_TIFFS: usize = 64;
/// How much of the file is searched at once.
const STEP: usize = 1024 * 1024;
/// Whatever is searched for is shorter.
const LONGEST: usize = 512;

#[derive(Default)]
struct Marks {
    /// Where the insides of Exif begin.
    tiffs: Vec<u64>,
    /// Coordinates that are written as a text.
    place: Vec<Patch>,
}

fn search(file: &mut (impl Read + Seek)) -> io::Result<Marks> {
    let mut marks = Marks::default();
    let (mut bytes, mut at) = (vec![], 0);
    file.seek(SeekFrom::Start(0))?;
    loop {
        let before = bytes.len();
        file.take(STEP as u64).read_to_end(&mut bytes)?;
        let is_last = bytes.len() - before < STEP;
        let end = match is_last {
            true => bytes.len(),
            false => bytes.len() - LONGEST,
        };
        search_part(&bytes, end, at, &mut marks);
        if is_last {
            marks.tiffs.dedup();
            return Ok(marks);
        }
        bytes.drain(..end);
        at += end as u64;
    }
}

fn search_part(bytes: &[u8], end: usize, at: u64, marks: &mut Marks) {
    for i in 0..end {
        let rest = &bytes[i..];
        let tiff = match rest[0] {
            b'E' if rest.strip_prefix(b"Exif\0\0").is_some_and(is_tiff) => Some(6),
            b'I' if rest.starts_with(b"II*\0\x08\0\0\0") => Some(0),
            b'M' if rest.starts_with(b"MM\0*\0\0\0\x08") => Some(0),
            _ => None,
        };
        if let Some(skipped) = tiff.filter(|_| marks.tiffs.len() < MAX_TIFFS) {
            marks.tiffs.push(at + (i + skipped) as u64);
        }
    }
    marks.place.extend(written_place(bytes, end, at));
}

fn is_tiff(bytes: &[u8]) -> bool {
    bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*")
}

/// Coordinates in a text about the picture, which is XML, and in the video that
/// some phones put behind a photo. `at` is where `bytes` lie in the file.
pub(super) fn written_place(bytes: &[u8], end: usize, at: u64) -> Vec<Patch> {
    let mut place = vec![];
    for i in 0..end {
        let rest = &bytes[i..];
        let found = match rest[0] {
            b':' if rest.starts_with(b":GPS") || rest.starts_with(b":Gps") => in_xml(rest),
            // The length and the language stand before it.
            b'\xA9' if rest.starts_with(b"\xA9xyz") => coordinates(rest, 8),
            _ => None,
        };
        // Zeros would break the XML, and spaces mean nothing in both.
        place.extend(found.map(|range| Patch {
            at: at + (i + range.start) as u64,
            bytes: vec![b' '; range.len()],
        }));
    }
    place
}

/// `:GPSLatitude="55,45.1N"` or `:GPSLatitude>55,45.1N<`.
fn in_xml(rest: &[u8]) -> Option<Range<usize>> {
    let rest = &rest[..rest.len().min(LONGEST)];
    let name = rest[1..].iter().take_while(|b| b.is_ascii_alphabetic());
    let name = 1 + name.count();
    let (start, last) = match rest[name..] {
        [b'=', quote @ (b'"' | b'\''), ..] => (name + 2, quote),
        [b'>', ..] => (name + 1, b'<'),
        _ => return None,
    };
    let len = rest[start..].iter().position(|b| *b == last)?;
    Some(start..start + len)
}

fn coordinates(rest: &[u8], start: usize) -> Option<Range<usize>> {
    let text = rest.get(start..)?;
    let is_part = |b: &&u8| b.is_ascii_digit() || b"+-./".contains(b);
    let len = text.iter().take(LONGEST).take_while(is_part).count();
    (len > 4 && b"+-".contains(&text[0])).then_some(start..start + len)
}

const PNG: &[u8] = b"\x89PNG\r\n\x1A\n";
const MAX_CHUNK: u32 = 1024 * 1024;

/// Every chunk of a PNG has a sum, and whoever has changed a chunk has to count
/// it again.
fn new_sums(file: &mut (impl Read + Seek), patches: &[Patch]) -> io::Result<Vec<Patch>> {
    let mut sums = vec![];
    let mut at = PNG.len() as u64;
    loop {
        let head = part(file, at, 8)?;
        let Some((len, _)) = head.split_first_chunk().filter(|_| head.len() == 8) else {
            return Ok(sums);
        };
        let len = u32::from_be_bytes(*len);
        let (start, end) = (at + 4, at + 8 + u64::from(len));
        if len <= MAX_CHUNK && patches.iter().any(|patch| (start..end).contains(&patch.at)) {
            let mut chunk = part(file, start, 4 + len as usize)?;
            for patch in patches {
                patch.put_on(&mut chunk, start);
            }
            sums.push(Patch {
                at: end,
                bytes: crc(&chunk).to_be_bytes().to_vec(),
            });
        }
        at = end + 4;
    }
}

fn crc(bytes: &[u8]) -> u32 {
    let sum = bytes.iter().fold(u32::MAX, |sum, byte| {
        (0..8).fold(sum ^ u32::from(*byte), |sum, _| match sum & 1 {
            0 => sum >> 1,
            _ => (sum >> 1) ^ 0xEDB8_8320,
        })
    });
    !sum
}

/// The insides of Exif. The numbers in it may lead anywhere, so every step looks
/// where it goes, and there are never more than two of them.
struct Tiff<'a> {
    bytes: &'a [u8],
    is_big: bool,
}

struct Entry {
    tag: u16,
    kind: u16,
    count: u32,
    /// Where the value is, or where it is said where it is.
    at: usize,
}

impl Entry {
    fn is_whole(&self) -> bool {
        (1..=13).contains(&self.kind)
    }

    fn is_place(&self) -> bool {
        self.tag <= LAST_PLACE && self.is_whole()
    }
}

const MAX_ENTRIES: usize = 4096;
const EXIF: u16 = 0x8769;
const PLACE: u16 = 0x8825;
/// When the shutter was released, when the picture was made a file, and when the
/// file was changed.
const DATES: [u16; 3] = [0x9003, 0x9004, 0x0132];
/// Tags about the place end here, and there are not many of them.
const LAST_PLACE: u16 = 0x1F;
const MAX_PLACE_BYTES: usize = 1024;

impl Tiff<'_> {
    fn new(bytes: &[u8]) -> Tiff<'_> {
        Tiff {
            bytes,
            is_big: bytes.starts_with(b"MM"),
        }
    }

    fn short(&self, at: usize) -> Option<u16> {
        let bytes = *self.bytes.get(at..)?.first_chunk()?;
        Some(match self.is_big {
            true => u16::from_be_bytes(bytes),
            false => u16::from_le_bytes(bytes),
        })
    }

    fn long(&self, at: usize) -> Option<u32> {
        let bytes = *self.bytes.get(at..)?.first_chunk()?;
        Some(match self.is_big {
            true => u32::from_be_bytes(bytes),
            false => u32::from_le_bytes(bytes),
        })
    }

    fn entries(&self, at: usize) -> Option<Vec<Entry>> {
        let count = usize::from(self.short(at)?).min(MAX_ENTRIES);
        let entry = |n: usize| {
            let at = at + 2 + n * 12;
            Some(Entry {
                tag: self.short(at)?,
                kind: self.short(at + 2)?,
                count: self.long(at + 4)?,
                at: at + 8,
            })
        };
        Some((0..count).map_while(entry).collect())
    }

    fn first(&self) -> Option<Vec<Entry>> {
        self.entries(self.long(4)? as usize)
    }

    fn below(&self, entries: &[Entry], tag: u16) -> Option<usize> {
        let entry = entries.iter().find(|entry| entry.tag == tag)?;
        Some(self.long(entry.at)? as usize)
    }

    fn value(&self, entry: &Entry) -> Option<Range<usize>> {
        let width = match entry.kind {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 | 13 => 4,
            5 | 10 | 12 => 8,
            _ => return None,
        };
        let len = width * usize::try_from(entry.count).ok()?;
        let start = match len {
            0..=4 => entry.at,
            _ => self.long(entry.at)? as usize,
        };
        let range = start..start.checked_add(len)?;
        self.bytes.get(range.clone()).map(|_| range)
    }

    fn taken(&self) -> Option<Taken> {
        let first = self.first()?;
        let shot = self.below(&first, EXIF).and_then(|at| self.entries(at));
        let all = shot.unwrap_or_default().into_iter().chain(first);
        let all: Vec<_> = all.collect();
        let mut dates = DATES.into_iter().filter_map(|tag| {
            let entry = all.iter().find(|entry| entry.tag == tag)?;
            let text = &self.bytes[self.value(entry)?];
            Some(when::taken(&String::from_utf8_lossy(text)))
        });
        dates.find(|taken| *taken != Taken::Unknown)
    }

    fn place(&self) -> Option<Vec<Range<usize>>> {
        let first = self.first()?;
        let at = self.below(&first, PLACE)?;
        let count = usize::from(self.short(at)?);
        let mut entries = self.entries(at)?;
        let mut tables = vec![];
        if !entries.iter().any(Entry::is_place) {
            return None;
        } else if entries.len() == count && entries.iter().all(Entry::is_whole) {
            tables.push(at..at + 2 + count * 12);
        } else {
            // The number may be wrong, and then a part of the picture is here
            // as well.
            entries.retain(Entry::is_place);
            tables.extend(entries.iter().map(|entry| entry.at - 8..entry.at + 4));
        }
        let values = entries.iter().filter_map(|entry| self.value(entry));
        let values = values.filter(|value| value.len() <= MAX_PLACE_BYTES);
        Some(values.chain(tables).collect())
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::io::Cursor;

    use image::{DynamicImage, ImageFormat, RgbImage};
    use proptest::prelude::*;

    use super::super::{Washed, facts};
    use super::*;

    /// 15:30:12 on the twentieth of June 2026.
    pub const THEN: Taken = Taken::Moment(20_624 * 86_400 + 15 * 3600 + 30 * 60 + 12);
    /// Bytes of the coordinates that are nowhere else in the pictures here.
    const SECRET: &[u8] = b"PLACEPLACEPLACEPLACEPLAC";

    /// What a phone writes: a date, and where it was.
    pub fn exif(is_big: bool) -> Vec<u8> {
        exif_with(is_big, None, 0)
    }

    /// `strange` are the tag and the kind of one more entry about the place, and
    /// the tables begin after a `gap`.
    fn exif_with(is_big: bool, strange: Option<[u16; 2]>, gap: usize) -> Vec<u8> {
        let short = |n: u16| match is_big {
            true => n.to_be_bytes(),
            false => n.to_le_bytes(),
        };
        let long = |n: u32| match is_big {
            true => n.to_be_bytes(),
            false => n.to_le_bytes(),
        };
        let entry = |tag, kind, count, value: [u8; 4]| {
            let tag = [short(tag), short(kind)].concat();
            [tag, long(count).to_vec(), value.to_vec()].concat()
        };
        let table = |entries: &[Vec<u8>]| {
            let count = short(entries.len() as u16).to_vec();
            [count, entries.concat(), long(0).to_vec()].concat()
        };
        let head = match is_big {
            true => b"MM\0*",
            false => b"II*\0",
        };
        let begin = 8 + gap as u32;
        let shot = begin + 2 + 24 + 4;
        let date = shot + 2 + 12 + 4;
        let place = date + 20;
        let strange = strange.map(|[tag, kind]| entry(tag, kind, 4, [7; 4]));
        let latitude = place + 2 + 24 + 12 * strange.is_some() as u32 + 4;
        let known = [entry(1, 2, 2, *b"N\0\0\0"), entry(2, 5, 3, long(latitude))];
        [
            head.to_vec(),
            long(begin).to_vec(),
            vec![0x55; gap],
            table(&[
                entry(EXIF, 4, 1, long(shot)),
                entry(PLACE, 4, 1, long(place)),
            ]),
            table(&[entry(DATES[0], 2, 20, long(date))]),
            b"2026:06:20 15:30:12\0".to_vec(),
            table(&strange.into_iter().chain(known).collect::<Vec<_>>()),
            SECRET.to_vec(),
        ]
        .concat()
    }

    fn drawn(format: ImageFormat) -> Vec<u8> {
        let image = RgbImage::from_fn(64, 48, |x, y| image::Rgb([x as u8 * 4, y as u8 * 5, 99]));
        let mut file = Cursor::new(vec![]);
        DynamicImage::from(image)
            .write_to(&mut file, format)
            .unwrap();
        file.into_inner()
    }

    pub fn jpeg(exif: &[u8]) -> Vec<u8> {
        let segment = |body: &[u8]| {
            let len = (body.len() as u16 + 2).to_be_bytes();
            [&[0xFF, 0xE1], &len[..], body].concat()
        };
        let text = [
            &b"http://ns.adobe.com/xap/1.0/\0<x:xmpmeta exif:GPSLatitude=\""[..],
            SECRET,
            b"\"><drone-dji:GpsLongitude>",
            SECRET,
            b"</drone-dji:GpsLongitude></x:xmpmeta>",
        ];
        let drawn = drawn(ImageFormat::Jpeg);
        let exif = segment(&[b"Exif\0\0", exif].concat());
        [&drawn[..2], &exif, &segment(&text.concat()), &drawn[2..]].concat()
    }

    fn png(exif: &[u8]) -> Vec<u8> {
        let drawn = drawn(ImageFormat::Png);
        // After the head of the picture.
        let (head, rest) = drawn.split_at(8 + 25);
        let chunk = [b"eXIf", exif].concat();
        let len = (exif.len() as u32).to_be_bytes();
        let sum = crc(&chunk).to_be_bytes();
        [head, &len, &chunk, &sum, rest].concat()
    }

    fn webp(exif: &[u8]) -> Vec<u8> {
        let mut file = drawn(ImageFormat::WebP);
        file.extend(b"EXIF");
        file.extend((exif.len() as u32).to_le_bytes());
        file.extend(exif);
        let size = (file.len() as u32 - 8).to_le_bytes();
        file[4..8].copy_from_slice(&size);
        file
    }

    fn has(file: &[u8], what: &[u8]) -> bool {
        file.windows(what.len()).any(|part| part == what)
    }

    fn wash(file: &[u8]) -> Vec<u8> {
        let place = read(&mut Cursor::new(file)).unwrap().place;
        let mut washed = vec![];
        let mut reader = Washed::new(file, place);
        reader.read_to_end(&mut washed).unwrap();
        washed
    }

    #[test]
    fn date_is_read_as_the_camera_wrote_it() {
        for is_big in [false, true] {
            let exif = exif(is_big);
            for file in [jpeg(&exif), png(&exif), webp(&exif)] {
                let facts = facts(&mut Cursor::new(file), "IMG_20200101_101010.jpg").unwrap();
                assert_eq!(facts.taken, THEN);
            }
        }
        let bare = drawn(ImageFormat::Jpeg);
        let named = facts(&mut Cursor::new(&bare), "IMG-20260620-WA0001.jpg").unwrap();
        assert_eq!(named.taken, Taken::Day(20_624));
        let unknown = facts(&mut Cursor::new(&bare), "DSC_0042.jpg").unwrap();
        assert_eq!(unknown.taken, Taken::Unknown);
    }

    #[test]
    fn place_is_covered_and_nothing_else_changes() {
        for is_big in [false, true] {
            let exif = exif(is_big);
            for file in [jpeg(&exif), png(&exif), webp(&exif)] {
                assert!(has(&file, SECRET));
                let washed = wash(&file);
                assert!(!has(&washed, SECRET));
                assert!(has(&washed, b"2026:06:20 15:30:12"));
                assert_eq!(washed.len(), file.len());
                let changed = file.iter().zip(&washed).filter(|(a, b)| a != b);
                assert!(changed.count() < 120);
                let pixels = |file| image::load_from_memory(file).unwrap().to_rgb8();
                assert_eq!(pixels(&washed), pixels(&file));
                assert_eq!(wash(&washed), washed);
            }
        }
        let bare = drawn(ImageFormat::Png);
        assert_eq!(wash(&bare), bare);
    }

    /// Windows leaves its own padding there, and other programs make mistakes.
    #[test]
    fn place_is_covered_beside_a_strange_entry() {
        for strange in [[0xEA1C, 7], [0xEA1C, 99], [6, 99]] {
            for is_big in [false, true] {
                let exif = exif_with(is_big, Some(strange), 0);
                for file in [jpeg(&exif), png(&exif), webp(&exif)] {
                    let washed = wash(&file);
                    assert!(!has(&washed, SECRET), "{strange:x?}");
                    let pixels = |file| image::load_from_memory(file).unwrap().to_rgb8();
                    assert_eq!(pixels(&washed), pixels(&file));
                    assert_eq!(wash(&washed), washed);
                }
            }
        }
    }

    /// It is one large Exif itself, and its tables may lie far away.
    #[test]
    fn raw_photo_tells_no_place() {
        for (is_big, gap) in [(false, 0), (true, 0), (false, 2 * WINDOW), (true, 10)] {
            let raw = exif_with(is_big, None, gap);
            let facts = facts(&mut Cursor::new(&raw), "IMG_1.dng").unwrap();
            assert_eq!(facts.taken, THEN);
            let mut washed = vec![];
            let mut reader = Washed::new(&raw[..], facts.place);
            reader.read_to_end(&mut washed).unwrap();
            assert!(!has(&washed, SECRET), "after {gap}");
            assert_eq!(washed.len(), raw.len());
        }
    }

    /// The mark lies where one part of the file ends and the next one begins.
    #[test]
    fn place_is_found_anywhere_in_a_large_file() {
        for start in STEP - LONGEST - 40..STEP - LONGEST + 10 {
            let mut file = b"\xFF\xD8\xFF".to_vec();
            file.resize(start, 7);
            file.extend(b"Exif\0\0");
            file.extend(exif(true));
            file.resize(2 * STEP, 7);
            assert!(!has(&wash(&file)[start..start + 400], SECRET), "{start}");
        }
    }

    #[test]
    fn video_behind_a_photo_tells_no_place() {
        let mut file = jpeg(&exif(true));
        file.extend(b"\0\0\0\x1E\xA9xyz\0\x12\x15\xC7+55.7522+037.6156/");
        assert!(!has(&wash(&file), b"55.7522"));
        // These four bytes may well turn up in the picture itself.
        let mut file = drawn(ImageFormat::Jpeg);
        file.extend(b"\xA9xyz\x01\x02\x03\x04\x05\x06\x07\x08");
        assert_eq!(wash(&file), file);
    }

    #[test]
    fn broken_exif_is_no_date() {
        let good = exif(false);
        let broken = |at: usize, value: &[u8]| {
            let mut exif = good.clone();
            exif[at..at + value.len()].copy_from_slice(value);
            exif
        };
        // Where the first table is, how many are there, and where the others
        // are.
        let mut files = vec![];
        for at in [4, 10 + 8, 22 + 8, 40 + 8] {
            for value in [0, 1, 8, 38, 60, 0xFFFF, u32::MAX, u32::MAX - 5] {
                files.push(broken(at, &value.to_le_bytes()));
            }
        }
        files.push(broken(8, &[0xFF, 0xFF]));
        files.push(broken(40 + 4, &[0xFF; 4]));
        files.extend((0..good.len()).map(|len| good[..len].to_vec()));
        for exif in files {
            for file in [jpeg(&exif), png(&exif), webp(&exif)] {
                let pixels = |file| image::load_from_memory(file).unwrap().to_rgb8();
                assert_eq!(pixels(&wash(&file)), pixels(&file));
            }
        }
        let lost = jpeg(&broken(4, &[0xFF; 4]));
        let facts = facts(&mut Cursor::new(lost), "DSC_1.jpg").unwrap();
        assert_eq!(facts.taken, Taken::Unknown);
    }

    proptest! {
        #[test]
        fn no_bytes_break_it(
            noise in proptest::collection::vec(any::<u8>(), 0..300),
            at in 0usize..200,
            is_big: bool,
        ) {
            let mut exif = exif(is_big);
            let end = (at + noise.len()).min(exif.len());
            if at < end {
                exif[at..end].copy_from_slice(&noise[..end - at]);
            }
            for file in [jpeg(&exif), png(&exif), noise] {
                read(&mut Cursor::new(&file)).unwrap();
                assert_eq!(wash(&file).len(), file.len());
            }
        }
    }
}
