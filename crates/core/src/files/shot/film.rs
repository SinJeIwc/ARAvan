//! What an MP4 or a MOV knows about itself. All of it is in one box, `moov`, and
//! the picture and the sound are elsewhere, so a long film is not read whole.

use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;

use aravan_protocol::Taken;

use super::exif::written_place;
use super::{Patch, part, when};

pub struct Film {
    /// By the clock of the phone.
    pub taken: Taken,
    /// By the clock of the whole world, in seconds since 1970.
    pub made: Option<i64>,
    pub seconds: Option<u32>,
    pub has_picture: bool,
    pub place: Vec<Patch>,
}

const MAX_MOOV: u64 = 64 * 1024 * 1024;
/// Of the boxes that lie in the file itself and in `moov`.
const MAX_BOXES: usize = 100_000;
const MAX_DEPTH: usize = 8;
/// Films count time from the beginning of 1904.
const SINCE_1904: i64 = 2_082_844_800;

pub fn read(file: &mut (impl Read + Seek)) -> io::Result<Film> {
    let mut film = Film {
        taken: Taken::Unknown,
        made: None,
        seconds: None,
        has_picture: false,
        place: vec![],
    };
    let size = file.seek(SeekFrom::End(0))?;
    let mut at = 0;
    for _ in 0..MAX_BOXES {
        let head = part(file, at, 16)?;
        let Some((kind, skipped, len)) = head_of(&head, size - at) else {
            break;
        };
        let body = len - skipped;
        if matches!(&kind, b"moov" | b"uuid" | b"meta") && body <= MAX_MOOV {
            let bytes = part(file, at + skipped, body as usize)?;
            let base = at + skipped;
            film.place.extend(written_place(&bytes, bytes.len(), base));
            if &kind == b"moov" {
                let mut moov = Moov {
                    bytes: &bytes,
                    base,
                    left: MAX_BOXES,
                    film: &mut film,
                };
                moov.walk(0..bytes.len(), 0);
            }
        }
        at += len;
    }
    Ok(film)
}

/// The kind of a box, how long its head is, and how long all of it is. `room` is
/// how much there is until the end.
fn head_of(bytes: &[u8], room: u64) -> Option<([u8; 4], u64, u64)> {
    let (len, rest) = bytes.split_first_chunk()?;
    let (kind, rest) = rest.split_first_chunk()?;
    let (skipped, len) = match u32::from_be_bytes(*len) {
        // Until the end of the file.
        0 => (8, room),
        1 => (16, u64::from_be_bytes(*rest.first_chunk()?)),
        len => (8, u64::from(len)),
    };
    (skipped <= len && len <= room).then_some((*kind, skipped, len))
}

struct Moov<'a> {
    bytes: &'a [u8],
    /// Where they lie in the file.
    base: u64,
    /// How many boxes may still be opened.
    left: usize,
    film: &'a mut Film,
}

impl Moov<'_> {
    /// The box that begins here: its kind and what is in it.
    fn next(&mut self, at: usize, end: usize) -> Option<([u8; 4], Range<usize>)> {
        self.left = self.left.checked_sub(1)?;
        let bytes = self.bytes.get(at..end)?;
        let (kind, skipped, len) = head_of(bytes, bytes.len() as u64)?;
        Some((kind, at + skipped as usize..at + len as usize))
    }

    fn each(
        &mut self,
        inside: Range<usize>,
        mut see: impl FnMut(&mut Self, [u8; 4], Range<usize>),
    ) {
        let mut at = inside.start;
        while let Some((kind, body)) = self.next(at, inside.end) {
            at = body.end;
            see(self, kind, body);
        }
    }

    fn walk(&mut self, inside: Range<usize>, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        self.each(inside, |this, kind, body| match &kind {
            b"trak" | b"mdia" | b"udta" => this.walk(body, depth + 1),
            b"mvhd" => this.header(body),
            b"hdlr" => {
                let what = this.bytes.get(body.start + 8..body.start + 12);
                this.film.has_picture |= what == Some(b"vide");
            }
            b"meta" => this.notes(body),
            b"loci" => {
                let at = this.base + body.start as u64;
                this.film.place.push(Patch::zeros(at, body.len()));
            }
            _ => {}
        });
    }

    fn number(&self, at: usize, is_long: bool) -> Option<u64> {
        let bytes = self.bytes.get(at..)?;
        Some(match is_long {
            true => u64::from_be_bytes(*bytes.first_chunk()?),
            false => u32::from_be_bytes(*bytes.first_chunk()?).into(),
        })
    }

    fn header(&mut self, body: Range<usize>) {
        let is_long = self.bytes.get(body.start) == Some(&1);
        let [scale, length] = match is_long {
            true => [20, 24],
            false => [12, 16],
        };
        let number = |at, is_long| self.number(body.start + at, is_long);
        let made = number(4, is_long).filter(|made| *made != 0);
        let made = made.and_then(|made| i64::try_from(made).ok());
        let nobody_knows = match is_long {
            true => u64::MAX,
            false => u32::MAX.into(),
        };
        let length = number(length, is_long).filter(|length| *length != nobody_knows);
        let seconds = length
            .zip(number(scale, false))
            .and_then(|(length, scale)| {
                let seconds = length.saturating_add(scale / 2).checked_div(scale)?;
                u32::try_from(seconds).ok()
            });
        self.film.made = made.map(|made| made - SINCE_1904);
        self.film.seconds = seconds.filter(|seconds| *seconds > 0);
    }

    /// Notes of an iPhone: a list of names, and a list of values by the numbers
    /// of the names.
    fn notes(&mut self, body: Range<usize>) {
        // In an MP4 there are four more bytes in front.
        let is_bare = self.bytes.get(body.start + 4..body.start + 8) == Some(b"hdlr");
        let start = match is_bare {
            true => body.start,
            false => body.start + 4,
        };
        let (mut names, mut values) = (vec![], vec![]);
        self.each(start..body.end, |this, kind, body| match &kind {
            b"keys" => {
                this.each(body.start + 8..body.end, |_, _, name| names.push(name));
            }
            b"ilst" => {
                this.each(body, |this, number, item| {
                    let number = u32::from_be_bytes(number) as usize;
                    if let Some((_, value)) = this.next(item.start, item.end) {
                        // The type and the language stand before it.
                        values.push((number, value.start + 8..value.end));
                    }
                });
            }
            _ => {}
        });
        for (number, value) in values {
            let name = number.checked_sub(1).and_then(|number| names.get(number));
            let name = name.and_then(|name| self.bytes.get(name.clone()));
            let (Some(name), Some(text)) = (name, self.bytes.get(value.clone())) else {
                continue;
            };
            if name == b"com.apple.quicktime.creationdate" {
                self.film.taken = when::taken(&String::from_utf8_lossy(text));
            }
            if name.windows(8).any(|part| part == b"location") {
                let at = self.base + value.start as u64;
                self.film.place.push(Patch::zeros(at, value.len()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use jiff::tz::{TimeZone, offset};
    use proptest::prelude::*;

    use super::super::exif::tests::THEN;
    use super::super::{Facts, Washed, facts_in};
    use super::*;

    const SECRET: &[u8] = b"+55.7522+037.6156/";

    fn boxed(kind: &[u8; 4], body: &[&[u8]]) -> Vec<u8> {
        let body = body.concat();
        let len = (body.len() as u32 + 8).to_be_bytes();
        [&len[..], kind, &body].concat()
    }

    fn track(what: &[u8; 4]) -> Vec<u8> {
        let hdlr = boxed(b"hdlr", &[&[0; 8], what, &[0; 13]]);
        boxed(b"trak", &[&boxed(b"mdia", &[&hdlr])])
    }

    /// 34 seconds long and made at 12:30:12 in London, which is 15:30:12 in
    /// the zone of the tests.
    fn header(is_long: bool) -> Vec<u8> {
        let Taken::Moment(then) = THEN else {
            unreachable!()
        };
        let made = then - 3 * 3600 + SINCE_1904;
        let (scale, length) = (600u32, 34 * 600 + 100u32);
        match is_long {
            true => boxed(
                b"mvhd",
                &[
                    &[1, 0, 0, 0],
                    &made.to_be_bytes(),
                    &made.to_be_bytes(),
                    &scale.to_be_bytes(),
                    &u64::from(length).to_be_bytes(),
                    &[0; 80],
                ],
            ),
            false => {
                let made = (made as u32).to_be_bytes();
                let (scale, length) = (scale.to_be_bytes(), length.to_be_bytes());
                boxed(b"mvhd", &[&[0; 4], &made, &made, &scale, &length, &[0; 80]])
            }
        }
    }

    fn notes(notes: &[(&str, &[u8])]) -> Vec<u8> {
        let names = notes
            .iter()
            .map(|(name, _)| boxed(b"mdta", &[name.as_bytes()]));
        let names: Vec<u8> = names.flatten().collect();
        let count = (notes.len() as u32).to_be_bytes();
        let values = notes.iter().zip(1u32..).map(|((_, value), number)| {
            let data = boxed(b"data", &[&[0, 0, 0, 1, 0, 0, 0, 0], value]);
            boxed(&number.to_be_bytes(), &[&data])
        });
        let values: Vec<u8> = values.flatten().collect();
        let hdlr = boxed(b"hdlr", &[&[0; 8], b"mdta", &[0; 13]]);
        let keys = boxed(b"keys", &[&[0; 4], &count, &names]);
        boxed(b"meta", &[&hdlr, &keys, &boxed(b"ilst", &[&values])])
    }

    fn film(moov: &[&[u8]]) -> Vec<u8> {
        let head = boxed(b"ftyp", &[b"mp42\0\0\0\0mp42isom"]);
        // The picture itself, with a length of eight bytes.
        let picture = [
            &[0, 0, 0, 1][..],
            b"mdat",
            &1016u64.to_be_bytes(),
            &[7; 1000],
        ];
        [head, picture.concat(), boxed(b"moov", moov)].concat()
    }

    fn told(file: &[u8], name: &str) -> Facts {
        let zone = TimeZone::fixed(offset(3));
        facts_in(&zone, &mut Cursor::new(file), name).unwrap()
    }

    fn has(file: &[u8], what: &[u8]) -> bool {
        file.windows(what.len()).any(|part| part == what)
    }

    fn wash(file: &[u8]) -> Vec<u8> {
        let mut washed = vec![];
        let mut reader = Washed::new(file, told(file, "").place);
        reader.read_to_end(&mut washed).unwrap();
        washed
    }

    #[test]
    fn film_tells_when_and_how_long() {
        for is_long in [false, true] {
            let file = film(&[&header(is_long), &track(b"soun"), &track(b"vide")]);
            let facts = told(&file, "VID_0001.mp4");
            assert_eq!((facts.taken, facts.seconds), (THEN, Some(34)));
            assert!(facts.has_film);
            // The name was given by the phone where it happened.
            let facts = told(&file, "VID_20260620_203012.mp4");
            assert_eq!(facts.taken, when::taken("2026-06-20 20:30:12"));
            // A day alone is worse than a moment.
            let facts = told(&file, "VID-20260621-WA0001.mp4");
            assert_eq!(facts.taken, THEN);
        }
        let apple = notes(&[
            ("com.apple.quicktime.make", b"Apple"),
            (
                "com.apple.quicktime.creationdate",
                b"2026-06-20T15:30:12+0600",
            ),
        ]);
        let file = film(&[&header(false), &track(b"vide"), &apple]);
        assert_eq!(told(&file, "IMG_20200101_101010.mov").taken, THEN);
    }

    #[test]
    fn place_of_a_film_is_erased() {
        let place = notes(&[
            ("com.apple.quicktime.make", b"Apple"),
            ("com.apple.quicktime.location.ISO6709", SECRET),
        ]);
        let words = boxed(b"\xA9xyz", &[&[0, 18, 0x15, 0xC7], SECRET]);
        let loci = boxed(b"loci", &[&[0; 6], SECRET]);
        let user = boxed(b"udta", &[&words, &loci]);
        let file = film(&[&header(false), &track(b"vide"), &user, &place]);
        assert!(has(&file, SECRET));
        let washed = wash(&file);
        assert!(!has(&washed, SECRET) && !has(&washed, b"55.75"));
        assert_eq!(washed.len(), file.len());
        assert!(has(&washed, b"Apple"));
        let facts = told(&washed, "");
        assert_eq!((facts.taken, facts.seconds), (THEN, Some(34)));
        let plain = film(&[&header(false), &track(b"vide")]);
        assert_eq!(wash(&plain), plain);
    }

    #[test]
    fn sound_alone_is_no_film() {
        assert!(!told(&film(&[&header(false), &track(b"soun")]), "").has_film);
        assert!(told(b"\x1A\x45\xDF\xA3 and so on", "a.webm").has_film);
    }

    #[test]
    fn broken_film_knows_nothing() {
        let good = film(&[&header(false), &track(b"vide")]);
        for len in 12..good.len() {
            told(&good[..len], "");
        }
        // Boxes in boxes in boxes.
        let mut deep = track(b"vide");
        for _ in 0..1000 {
            deep = boxed(b"udta", &[&deep]);
        }
        assert!(!told(&film(&[&deep]), "").has_film);
        let endless = [boxed(b"ftyp", &[b"mp42"]), vec![0; 5000]].concat();
        assert_eq!(told(&endless, "").seconds, None);
        let mut frozen = header(false);
        frozen[20..24].fill(0);
        assert_eq!(told(&film(&[&frozen]), "").seconds, None);
    }

    proptest! {
        #[test]
        fn no_bytes_break_it(
            noise in proptest::collection::vec(any::<u8>(), 0..200),
            at in 0usize..1500,
        ) {
            let apple = notes(&[("com.apple.quicktime.location.ISO6709", SECRET)]);
            let mut file = film(&[&header(true), &track(b"vide"), &apple]);
            let at = at.min(file.len());
            let end = (at + noise.len()).min(file.len());
            file[at..end].copy_from_slice(&noise[..end - at]);
            assert_eq!(wash(&file).len(), file.len());
        }
    }
}
