//! What is inside a file. The name may lie.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use super::{Danger, pretends};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Look {
    pub mime: &'static str,
    pub danger: Option<Danger>,
}

/// What a file on the disk hides behind an ordinary name.
pub fn hidden(path: &Path) -> io::Result<Option<Danger>> {
    if !std::fs::metadata(path)?.is_file() {
        return Ok(None);
    }
    let inside = look(&mut File::open(path)?)?.danger;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    Ok(inside.filter(|_| pretends(&name, inside)))
}

const HEAD: usize = 64 * 1024;
/// The list of the files in a zip is at its end.
const TAIL: usize = 1024 * 1024;

pub fn look(file: &mut (impl Read + Seek)) -> io::Result<Look> {
    let mut head = vec![];
    file.take(HEAD as u64).read_to_end(&mut head)?;
    let size = file.seek(SeekFrom::End(0))?;
    file.seek(SeekFrom::Start(size.saturating_sub(TAIL as u64)))?;
    let mut tail = vec![];
    file.take(TAIL as u64).read_to_end(&mut tail)?;
    Ok(Look {
        mime: mime(&head),
        danger: danger(&head, &tail),
    })
}

pub fn is_heic(file: &[u8]) -> bool {
    mime(&file[..file.len().min(HEAD)]) == HEIC
}

const HEIC: &str = "image/heic";

fn danger(head: &[u8], tail: &[u8]) -> Option<Danger> {
    const PROGRAMS: [&[u8]; 13] = [
        b"MZ",
        b"\x7FELF",
        // macOS, for one processor and for several. Java has the last one too.
        b"\xCE\xFA\xED\xFE",
        b"\xCF\xFA\xED\xFE",
        b"\xFE\xED\xFA\xCE",
        b"\xFE\xED\xFA\xCF",
        b"\xCA\xFE\xBA\xBE",
        b"\xCA\xFE\xBA\xBF",
        b"#!",
        // A shortcut of Windows.
        b"L\0\0\0\x01\x14\x02\0",
        // Packages of Linux and macOS.
        b"!<arch>\ndebian",
        b"\xED\xAB\xEE\xDB",
        b"xar!",
    ];
    const ARCHIVES: [&[u8]; 7] = [
        b"Rar!\x1A\x07",
        b"7z\xBC\xAF\x27\x1C",
        b"\x1F\x8B",
        b"BZh",
        b"\xFD7zXZ\0",
        b"\x28\xB5\x2F\xFD",
        b"MSCF",
    ];
    let starts = |marks: &[&[u8]]| marks.iter().any(|mark| head.starts_with(mark));
    let has = |offset: usize, mark: &[u8]| {
        head.get(offset..)
            .is_some_and(|rest| rest.starts_with(mark))
    };
    let end = tail.len().checked_sub(512).map(|start| &tail[start..]);
    let ends = |mark: &[u8]| end.is_some_and(|end| end.starts_with(mark));
    if head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") {
        in_zip(tail)
    } else if starts(&PROGRAMS) {
        Some(Danger::Program)
    } else if head.starts_with(b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1") {
        // The format of the old Office. Installers use it too.
        Some(Danger::Macros)
    } else if starts(&ARCHIVES) || has(257, b"ustar") {
        Some(Danger::Archive)
    } else if starts(&[b"vhdxfile", b"conectix"])
        || [0x8001, 0x8801, 0x9001]
            .into_iter()
            .any(|at| has(at, b"CD001"))
        || ends(b"koly")
        || ends(b"conectix")
    {
        Some(Danger::Disk)
    } else {
        None
    }
}

/// Documents of Office are zips as well.
fn in_zip(tail: &[u8]) -> Option<Danger> {
    let has = |name: &str| {
        let name = name.as_bytes();
        tail.windows(name.len()).any(|part| part == name)
    };
    if has("vbaProject.bin") {
        Some(Danger::Macros)
    } else if has("AndroidManifest.xml") || has("META-INF/MANIFEST.MF") {
        Some(Danger::Program)
    } else if has("[Content_Types].xml") || has("mimetype") {
        None
    } else {
        Some(Danger::Archive)
    }
}

fn mime(head: &[u8]) -> &'static str {
    const STARTS: [(&[u8], &str); 11] = [
        (b"\x89PNG\r\n\x1A\n", "image/png"),
        (b"\xFF\xD8\xFF", "image/jpeg"),
        (b"GIF87a", "image/gif"),
        (b"GIF89a", "image/gif"),
        (b"\x1A\x45\xDF\xA3", "video/webm"),
        (b"ID3", "audio/mpeg"),
        (b"\xFF\xFB", "audio/mpeg"),
        (b"OggS", "audio/ogg"),
        (b"fLaC", "audio/flac"),
        (b"%PDF-", "application/pdf"),
        (b"PK\x03\x04", "application/zip"),
    ];
    if let Some((_, mime)) = STARTS.iter().find(|(start, _)| head.starts_with(start)) {
        return mime;
    }
    match (head.get(..4), head.get(4..8), head.get(8..12)) {
        (Some(b"RIFF"), _, Some(b"WEBP")) => "image/webp",
        (Some(b"RIFF"), _, Some(b"WAVE")) => "audio/wav",
        (Some(b"RIFF"), _, Some(b"AVI ")) => "video/x-msvideo",
        (_, Some(b"ftyp"), Some(kind)) => match kind {
            b"M4A " => "audio/mp4",
            b"qt  " => "video/quicktime",
            b"avif" | b"avis" => "image/avif",
            [b'h', b'e', ..] | b"mif1" | b"msf1" => HEIC,
            _ => "video/mp4",
        },
        _ if is_text(head) => "text/plain",
        _ => "application/octet-stream",
    }
}

fn is_text(head: &[u8]) -> bool {
    let is_whole = match std::str::from_utf8(head) {
        Ok(_) => true,
        // The last letter may be cut.
        Err(e) => e.error_len().is_none() && head.len() == HEAD,
    };
    is_whole && !head.is_empty() && !head.contains(&0)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn seen(bytes: &[u8]) -> Look {
        look(&mut Cursor::new(bytes)).unwrap()
    }

    /// Only the names of the files inside matter, so this is enough of a zip.
    fn zip(names: &[&str]) -> Vec<u8> {
        let mut bytes = b"PK\x03\x04".to_vec();
        bytes.resize(3 << 20, 7);
        for name in names {
            bytes.extend(b"PK\x01\x02");
            bytes.extend(name.as_bytes());
        }
        bytes
    }

    #[test]
    fn content_tells_what_the_name_hides() {
        let at = |offset: usize, mark: &[u8]| {
            let mut bytes = vec![0; offset];
            bytes.extend(mark);
            bytes
        };
        let mut dmg = vec![0; 1024];
        dmg.extend(b"koly");
        dmg.resize(1024 + 512, 0);
        for (bytes, expected) in [
            (b"MZ\x90\0".to_vec(), Some(Danger::Program)),
            (b"\x7FELF\x02".to_vec(), Some(Danger::Program)),
            (b"\xCF\xFA\xED\xFE".to_vec(), Some(Danger::Program)),
            (b"\xCA\xFE\xBA\xBE".to_vec(), Some(Danger::Program)),
            (b"#!/bin/sh\nrm".to_vec(), Some(Danger::Program)),
            (b"L\0\0\0\x01\x14\x02\0".to_vec(), Some(Danger::Program)),
            (
                b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1".to_vec(),
                Some(Danger::Macros),
            ),
            (
                zip(&["[Content_Types].xml", "word/vbaProject.bin"]),
                Some(Danger::Macros),
            ),
            (zip(&["[Content_Types].xml", "word/document.xml"]), None),
            (zip(&["mimetype", "content.xml", "styles.xml"]), None),
            (zip(&["AndroidManifest.xml"]), Some(Danger::Program)),
            (zip(&["META-INF/MANIFEST.MF"]), Some(Danger::Program)),
            (zip(&["setup.exe"]), Some(Danger::Archive)),
            (b"Rar!\x1A\x07".to_vec(), Some(Danger::Archive)),
            (b"7z\xBC\xAF\x27\x1C".to_vec(), Some(Danger::Archive)),
            (b"\x1F\x8B\x08".to_vec(), Some(Danger::Archive)),
            (at(0x8001, b"CD001"), Some(Danger::Disk)),
            (b"vhdxfile".to_vec(), Some(Danger::Disk)),
            (b"conectix".to_vec(), Some(Danger::Disk)),
            (dmg, Some(Danger::Disk)),
            ("просто текст, MZ".as_bytes().to_vec(), None),
            (vec![], None),
        ] {
            let start = &bytes[..bytes.len().min(8)];
            assert_eq!(seen(&bytes).danger, expected, "{start:?}");
        }
    }

    #[test]
    fn sender_learns_what_a_file_hides() {
        let folder = tempfile::tempdir().unwrap();
        let hides = |name: &str, bytes: &[u8]| {
            let path = folder.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            hidden(&path).unwrap()
        };
        assert_eq!(hides("котик.jpg", b"MZ\x90\0"), Some(Danger::Program));
        assert_eq!(hides("котик.jpg", b"\xFF\xD8\xFF\xE0"), None);
        assert_eq!(hides("игра.exe", b"MZ\x90\0"), None);
        assert!(hidden(&folder.path().join("нет такого")).is_err());
    }

    #[test]
    fn type_is_known_by_the_content() {
        for (bytes, expected) in [
            (&b"\x89PNG\r\n\x1A\n...."[..], "image/png"),
            (b"\xFF\xD8\xFF\xE0", "image/jpeg"),
            (b"GIF89a", "image/gif"),
            (b"RIFF\x10\0\0\0WEBPVP8 ", "image/webp"),
            (b"RIFF\x10\0\0\0WAVEfmt ", "audio/wav"),
            (b"RIFF\x10\0\0\0AVI LIST", "video/x-msvideo"),
            (b"\0\0\0\x20ftypisom", "video/mp4"),
            (b"\0\0\0\x14ftypqt  ", "video/quicktime"),
            (b"\0\0\0\x20ftypM4A ", "audio/mp4"),
            // A photo from an iPhone is not a film.
            (b"\0\0\0\x20ftypheic", "image/heic"),
            (b"\0\0\0\x20ftypmif1", "image/heic"),
            (b"\0\0\0\x20ftypavif", "image/avif"),
            (b"\x1A\x45\xDF\xA3", "video/webm"),
            (b"ID3\x04", "audio/mpeg"),
            (b"OggS\0", "audio/ogg"),
            (b"fLaC", "audio/flac"),
            (b"%PDF-1.7", "application/pdf"),
            ("просто текст".as_bytes(), "text/plain"),
            (b"\0\x01\x02\xFF", "application/octet-stream"),
            (b"", "application/octet-stream"),
        ] {
            assert_eq!(seen(bytes).mime, expected);
        }
        // The first piece that we read ends in the middle of a letter.
        let long = "a".to_string() + &"я".repeat(100_000);
        assert_eq!(seen(long.as_bytes()).mime, "text/plain");
    }
}
