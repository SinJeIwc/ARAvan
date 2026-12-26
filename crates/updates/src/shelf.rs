//! A folder where a new program lies from the moment it has been fetched until
//! it is put on, which may be days later.

use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use ed25519_dalek::VerifyingKey;
use flate2::read::GzDecoder;
use semver::Version;

use crate::home::{draft, remove, swap};
use crate::release::{MOST_BYTES, Part, Release, SEALED, unseal};

/// No program of ours is larger than this when it is unpacked.
const LARGEST: u64 = 1024 * 1024 * 1024;

pub struct Shelf(PathBuf);

/// Has been checked and only waits to be put on.
pub struct Ready {
    pub release: Release,
    part: Part,
    bytes: Vec<u8>,
}

impl Shelf {
    pub fn new(folder: PathBuf) -> Shelf {
        Shelf(folder)
    }

    /// The description comes last: without it nothing here counts.
    pub fn keep(&self, sealed: &[u8], part: &Part, bytes: &[u8]) -> io::Result<()> {
        self.clear()?;
        std::fs::create_dir_all(&self.0)?;
        write(&self.0.join(&part.file), bytes)?;
        write(&self.0.join(SEALED), sealed)
    }

    pub fn clear(&self) -> io::Result<()> {
        remove(&self.0)
    }

    /// What can take the place of the program of this version. Whatever cannot
    /// is thrown away.
    pub fn take(&self, keys: &[VerifyingKey], target: &str, running: &Version) -> Option<Ready> {
        let sealed = match read(&self.0.join(SEALED), MOST_BYTES as u64) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return None,
            sealed => sealed.ok(),
        };
        let ready = sealed.and_then(|sealed| {
            let release = unseal(&sealed, keys).ok()?;
            let part = release.part(target)?.clone();
            let bytes = read(&self.0.join(&part.file), part.size).ok()?;
            let is_good = release.version > *running && part.fits(&bytes);
            is_good.then_some(Ready {
                release,
                part,
                bytes,
            })
        });
        if ready.is_none() {
            let _ = self.clear();
        }
        ready
    }
}

impl Ready {
    /// The program that is running stays alive and moves aside.
    pub fn put_on(&self, place: &Path) -> io::Result<()> {
        let draft = draft(place);
        remove(&draft)?;
        let swapped = self
            .unpack(&draft)
            .and_then(|new| swap(place, &new.unwrap_or_else(|| draft.clone())));
        let _ = remove(&draft);
        swapped
    }

    /// Returns where the new program is, if that is not the draft itself.
    fn unpack(&self, draft: &Path) -> io::Result<Option<PathBuf>> {
        if self.part.file.ends_with(".app.tar.gz") {
            return unpack_app(&self.bytes, draft).map(Some);
        }
        let mut file = std::fs::File::create_new(draft)?;
        match self.part.file.ends_with(".gz") {
            true => {
                let mut bytes = GzDecoder::new(&self.bytes[..]).take(LARGEST);
                io::copy(&mut bytes, &mut file)?;
            }
            false => file.write_all(&self.bytes)?,
        }
        file.sync_all()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            file.set_permissions(std::fs::Permissions::from_mode(0o755))?;
        }
        Ok(None)
    }
}

/// Every Mac has a program that does it, with all the links and rights.
fn unpack_app(bytes: &[u8], folder: &Path) -> io::Result<PathBuf> {
    std::fs::create_dir(folder)?;
    let mut tar = Command::new("/usr/bin/tar")
        .args(["-xzf", "-", "-C"])
        .arg(folder)
        .stdin(Stdio::piped())
        .spawn()?;
    let fed = tar.stdin.take().map(|mut mouth| mouth.write_all(bytes));
    if !tar.wait()?.success() {
        return Err(io::Error::other("the archive could not be unpacked"));
    }
    fed.transpose()?;
    let inside = std::fs::read_dir(folder)?.collect::<io::Result<Vec<_>>>()?;
    match &inside[..] {
        [app] if app.path().extension().is_some_and(|end| end == "app") => Ok(app.path()),
        _ => Err(io::Error::other("there is no application in the archive")),
    }
}

/// Everything is on the disk when this returns.
fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = std::fs::File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn read(path: &Path, most: u64) -> io::Result<Vec<u8>> {
    let mut bytes = vec![];
    let file = std::fs::File::open(path)?;
    // One more, so that a longer file does not look like a good one.
    file.take(most + 1).read_to_end(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use ed25519_dalek::SigningKey;
    use flate2::Compression;
    use flate2::write::GzEncoder;

    use super::*;
    use crate::release::seal;

    const HERE: &str = "windows-x86_64";
    const RUNNING: Version = Version::new(0, 1, 0);

    fn key() -> SigningKey {
        SigningKey::from_bytes(&[1; 32])
    }

    fn known() -> [VerifyingKey; 1] {
        [key().verifying_key()]
    }

    fn packed(program: &[u8]) -> Vec<u8> {
        let mut gz = GzEncoder::new(vec![], Compression::fast());
        gz.write_all(program).unwrap();
        gz.finish().unwrap()
    }

    struct Room {
        folder: tempfile::TempDir,
        shelf: Shelf,
    }

    impl Room {
        fn new() -> Room {
            let folder = tempfile::tempdir().unwrap();
            let shelf = Shelf::new(folder.path().join("update"));
            Room { folder, shelf }
        }

        fn program(&self) -> PathBuf {
            self.folder.path().join("aravan.exe")
        }

        fn keep(&self, version: Version, program: &[u8]) {
            let bytes = packed(program);
            let part = Part::of(HERE, "aravan.exe.gz", &bytes);
            let release = Release {
                version,
                news: String::new(),
                parts: vec![part.clone()],
            };
            self.shelf
                .keep(&seal(&release, &key()), &part, &bytes)
                .unwrap();
        }

        fn take(&self, running: &Version) -> Option<Ready> {
            self.shelf.take(&known(), HERE, running)
        }

        fn is_bare(&self) -> bool {
            !self.shelf.0.exists()
        }
    }

    #[test]
    fn kept_program_is_put_on() {
        let room = Room::new();
        assert!(room.take(&RUNNING).is_none());
        std::fs::write(room.program(), "old").unwrap();
        room.keep(Version::new(0, 2, 0), b"new");
        let ready = room.take(&RUNNING).unwrap();
        assert_eq!(ready.release.version, Version::new(0, 2, 0));
        ready.put_on(&room.program()).unwrap();
        assert_eq!(std::fs::read(room.program()).unwrap(), b"new");
    }

    #[test]
    fn what_is_put_on_is_not_put_on_again() {
        for old in [Version::new(0, 2, 0), Version::new(0, 1, 9)] {
            let room = Room::new();
            room.keep(old, b"new");
            assert!(room.take(&Version::new(0, 2, 0)).is_none());
            assert!(room.is_bare());
        }
    }

    #[test]
    fn changed_file_is_not_put_on() {
        let changes: [fn(&mut Vec<u8>); 2] = [|bytes| bytes[12] ^= 1, |bytes| bytes.push(0)];
        for change in changes {
            let room = Room::new();
            room.keep(Version::new(0, 2, 0), b"new");
            let path = room.shelf.0.join("aravan.exe.gz");
            let mut bytes = std::fs::read(&path).unwrap();
            change(&mut bytes);
            std::fs::write(&path, bytes).unwrap();
            assert!(room.take(&RUNNING).is_none());
            assert!(room.is_bare());
        }
    }

    #[test]
    fn half_of_a_download_does_not_count() {
        let room = Room::new();
        room.keep(Version::new(0, 2, 0), b"new");
        std::fs::remove_file(room.shelf.0.join(SEALED)).unwrap();
        assert!(room.take(&RUNNING).is_none());
        // Another key, for example after the old one was taken away.
        room.keep(Version::new(0, 2, 0), b"new");
        let other = [SigningKey::from_bytes(&[2; 32]).verifying_key()];
        assert!(room.shelf.take(&other, HERE, &RUNNING).is_none());
        assert!(room.is_bare());
    }

    #[test]
    fn broken_archive_leaves_the_old_program() {
        let room = Room::new();
        std::fs::write(room.program(), "old").unwrap();
        let bytes = packed(b"a long enough program");
        let half = &bytes[..bytes.len() / 2];
        let ready = Ready {
            release: Release {
                version: Version::new(0, 2, 0),
                news: String::new(),
                parts: vec![],
            },
            part: Part::of(HERE, "aravan.exe.gz", half),
            bytes: half.to_vec(),
        };
        assert!(ready.put_on(&room.program()).is_err());
        assert_eq!(std::fs::read(room.program()).unwrap(), b"old");
        assert_eq!(std::fs::read_dir(room.folder.path()).unwrap().count(), 1);
    }

    /// The real thing, with a program that is running while it is replaced.
    #[test]
    fn running_program_can_be_replaced() {
        let room = Room::new();
        let us = std::env::current_exe().unwrap();
        std::fs::copy(&us, room.program()).unwrap();
        let mut old = Command::new(room.program())
            .args(["--ignored", "--exact", "shelf::tests::sleeps"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        room.keep(Version::new(0, 2, 0), &std::fs::read(&us).unwrap());
        room.take(&RUNNING)
            .unwrap()
            .put_on(&room.program())
            .unwrap();
        assert!(old.try_wait().unwrap().is_none());
        let new = Command::new(room.program()).arg("--list").output().unwrap();
        assert!(new.status.success());
        // It is still there for the one that is running.
        crate::home::tidy(&room.program());
        old.kill().unwrap();
        old.wait().unwrap();
        crate::home::tidy(&room.program());
        let left = std::fs::read_dir(room.folder.path()).unwrap().count();
        assert_eq!(left, 2, "the program and the shelf");
    }

    #[test]
    #[ignore = "only stands for a program that is running"]
    fn sleeps() {
        std::thread::sleep(std::time::Duration::from_secs(60));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn bundle_is_replaced_whole() {
        let room = Room::new();
        let make = |folder: &Path, version: &str| {
            let inside = folder.join("ARAvan.app/Contents/MacOS");
            std::fs::create_dir_all(&inside).unwrap();
            std::fs::write(inside.join("aravan"), version).unwrap();
        };
        let source = room.folder.path().join("source");
        make(&source, "new");
        make(room.folder.path(), "old");
        let archive = room.folder.path().join("app.tar.gz");
        let packed = Command::new("/usr/bin/tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(&source)
            .arg("ARAvan.app")
            .status();
        assert!(packed.unwrap().success());
        let bytes = std::fs::read(archive).unwrap();
        let app = room.folder.path().join("ARAvan.app");
        let ready = Ready {
            release: Release {
                version: Version::new(0, 2, 0),
                news: String::new(),
                parts: vec![],
            },
            part: Part::of("macos", "aravan.app.tar.gz", &bytes),
            bytes,
        };
        ready.put_on(&app).unwrap();
        let program = std::fs::read(app.join("Contents/MacOS/aravan")).unwrap();
        assert_eq!(program, b"new");
    }
}
