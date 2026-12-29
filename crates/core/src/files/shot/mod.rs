//! What a photo or a video knows about itself: when it was taken and where.
//! The first is worth telling the friends, and the second is nobody's business.

mod exif;
mod film;
mod when;

use std::io::{self, Read, Seek, SeekFrom};

use aravan_protocol::Taken;
use jiff::tz::TimeZone;

use super::look;

/// What was found inside. A file that is damaged knows less, and that is all.
#[derive(Clone, Debug)]
pub struct Facts {
    pub taken: Taken,
    /// How long a video is.
    pub seconds: Option<u32>,
    /// There is something to see in a video, and not only to hear.
    pub has_film: bool,
    /// Covers the place where it was taken.
    pub(crate) place: Vec<Patch>,
}

/// Bytes to put over those of a file. The file stays as long as it was.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Patch {
    at: u64,
    bytes: Vec<u8>,
}

impl Patch {
    fn zeros(at: u64, len: usize) -> Patch {
        let bytes = vec![0; len];
        Patch { at, bytes }
    }

    /// `part` is what the file has from `from` on.
    fn put_on(&self, part: &mut [u8], from: u64) {
        let skipped = from.saturating_sub(self.at);
        let start = self.at.saturating_sub(from);
        let under = usize::try_from(start).ok();
        let under = under.and_then(|start| part.get_mut(start..));
        let over = usize::try_from(skipped).ok();
        let over = over.and_then(|skipped| self.bytes.get(skipped..));
        if let (Some(under), Some(over)) = (under, over) {
            let len = under.len().min(over.len());
            under[..len].copy_from_slice(&over[..len]);
        }
    }
}

/// Reads a file with the patches on it.
pub(crate) struct Washed<R> {
    file: R,
    at: u64,
    patches: Vec<Patch>,
}

impl<R: Read> Washed<R> {
    pub fn new(file: R, patches: Vec<Patch>) -> Washed<R> {
        Washed {
            file,
            at: 0,
            patches,
        }
    }
}

impl<R: Read> Read for Washed<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let len = self.file.read(buffer)?;
        for patch in &self.patches {
            patch.put_on(&mut buffer[..len], self.at);
        }
        self.at += len as u64;
        Ok(len)
    }
}

/// `name` helps if the file itself does not know when it was made: messengers
/// throw that away.
pub(crate) fn facts(file: &mut (impl Read + Seek), name: &str) -> io::Result<Facts> {
    facts_in(&TimeZone::system(), file, name)
}

fn facts_in(zone: &TimeZone, file: &mut (impl Read + Seek), name: &str) -> io::Result<Facts> {
    let named = when::taken(name);
    let mut facts = Facts {
        taken: named,
        seconds: None,
        has_film: false,
        place: vec![],
    };
    file.seek(SeekFrom::Start(0))?;
    let mime = look(file)?.mime;
    match mime {
        "video/mp4" | "video/quicktime" | "audio/mp4" => {
            let film = film::read(file)?;
            let world = film.made.map(|second| when::here(second, zone));
            let named_moment = Some(named).filter(|taken| matches!(taken, Taken::Moment(_)));
            // A phone writes the time of the whole world into the film, and its
            // own into the name.
            let known = [Some(film.taken), named_moment, world, Some(named)];
            facts.taken = first_known(known.into_iter().flatten());
            facts.seconds = film.seconds;
            facts.has_film = film.has_picture;
            facts.place = film.place;
        }
        _ if mime.starts_with("image/") || exif::is_raw(file)? => {
            let found = exif::read(file)?;
            facts.taken = first_known([found.taken, named]);
            facts.place = found.place;
        }
        _ => facts.has_film = mime.starts_with("video/"),
    }
    Ok(facts)
}

fn first_known(taken: impl IntoIterator<Item = Taken>) -> Taken {
    let mut known = taken.into_iter().filter(|taken| *taken != Taken::Unknown);
    known.next().unwrap_or(Taken::Unknown)
}

/// Up to `len` bytes from this place, fewer if the file ends.
fn part(file: &mut (impl Read + Seek), at: u64, len: usize) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(at))?;
    let mut bytes = vec![];
    file.take(len as u64).read_to_end(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn washed_file_is_the_same_whatever_the_reader_takes_at_once() {
        let bytes: Vec<u8> = (1..=40).collect();
        let patches = vec![
            Patch::zeros(0, 3),
            Patch {
                at: 9,
                bytes: vec![99; 12],
            },
            Patch::zeros(38, 10),
            Patch::zeros(1000, 1),
        ];
        let mut expected = bytes.clone();
        expected[..3].fill(0);
        expected[9..21].fill(99);
        expected[38..].fill(0);
        for step in 1..45 {
            let mut washed = Washed::new(Cursor::new(&bytes), patches.clone());
            let (mut all, mut buffer) = (vec![0u8; 0], vec![0; step]);
            loop {
                let len = washed.read(&mut buffer).unwrap();
                if len == 0 {
                    break;
                }
                all.extend(&buffer[..len]);
            }
            assert_eq!(all, expected, "{step}");
        }
    }

    #[test]
    fn what_is_neither_a_photo_nor_a_video_knows_nothing() {
        let mut text = Cursor::new("просто текст".as_bytes());
        let facts = facts(&mut text, "отчёт 2026-06-20.txt").unwrap();
        assert_eq!(facts.taken, Taken::Day(20_624));
        assert!(!facts.has_film && facts.place.is_empty());
    }
}
