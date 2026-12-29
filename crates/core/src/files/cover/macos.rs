//! The same picture that Finder shows.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use image::{DynamicImage, ImageFormat};

use super::{PATIENCE, SIDE};

pub fn cover(film: &Path) -> Option<DynamicImage> {
    let folder = Folder::new()?;
    let mut work = Command::new("/usr/bin/qlmanage")
        .args(["-t", "-s", &SIDE.to_string(), "-o"])
        .args([folder.0.as_path(), film])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let end = Instant::now() + PATIENCE;
    while work.try_wait().ok()?.is_none() {
        if Instant::now() > end {
            let _ = work.kill();
            let _ = work.wait();
            tracing::warn!("the system thinks too long about a cover");
            return None;
        }
        thread::sleep(Duration::from_millis(20));
    }
    let made = fs::read_dir(&folder.0).ok()?.flatten().next()?;
    let picture = fs::read(made.path()).ok()?;
    image::load_from_memory_with_format(&picture, ImageFormat::Png).ok()
}

/// Disappears with everything that is in it.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Option<Folder> {
        let mut name = [0; 8];
        getrandom::fill(&mut name).ok()?;
        let name = format!("aravan-cover-{:x}", u64::from_ne_bytes(name));
        let folder = std::env::temp_dir().join(name);
        fs::create_dir(&folder).ok()?;
        Some(Folder(folder))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
