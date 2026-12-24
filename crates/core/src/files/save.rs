//! Puts a copy of a file where the person wants it.

use std::fs::File;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use super::clean_name;

/// Never writes over another file. The system is told that this one has come
/// from the internet, so it checks it before opening.
pub(crate) fn save(source: &mut File, folder: &Path, name: &str) -> io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let name = clean_name(name);
    let (mut copy, path) = create(folder, &name)?;
    let written = io::copy(source, &mut copy).and_then(|_| mark(&path));
    if let Err(e) = written {
        drop(copy);
        let _ = std::fs::remove_file(&path);
        return Err(e);
    }
    Ok(path)
}

fn create(folder: &Path, name: &str) -> io::Result<(File, PathBuf)> {
    let (stem, ending) = match name.rfind('.') {
        Some(dot) => name.split_at(dot),
        None => (name, ""),
    };
    let mut path = folder.join(name);
    for n in 2.. {
        match File::create_new(&path) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                path = folder.join(format!("{stem} ({n}){ending}"));
            }
            created => return Ok((created?, path)),
        }
    }
    unreachable!("numbers do not end")
}

/// The same mark that browsers leave.
#[cfg(windows)]
fn mark(path: &Path) -> io::Result<()> {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    match std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n") {
        // A memory stick with FAT cannot have it.
        Err(e) => {
            tracing::warn!("cannot mark a file as downloaded: {e}");
            Ok(())
        }
        marked => marked,
    }
}

#[cfg(target_os = "macos")]
fn mark(path: &Path) -> io::Result<()> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let value = format!("0081;{:x};ARAvan;", now.unwrap_or_default().as_secs());
    let marked = std::process::Command::new("/usr/bin/xattr")
        .args(["-w", "com.apple.quarantine", &value])
        .arg(path)
        .status();
    if !marked.is_ok_and(|status| status.success()) {
        tracing::warn!("cannot mark a file as downloaded");
    }
    Ok(())
}

/// Linux has nothing like that.
#[cfg(not(any(windows, target_os = "macos")))]
fn mark(_: &Path) -> io::Result<()> {
    Ok(())
}
