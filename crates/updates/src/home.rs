//! Where the program lies on this computer, and how another one takes its
//! place while it is running.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

#[derive(Debug, PartialEq, Eq)]
pub enum Home {
    /// Nobody else looks after this file, or this folder on macOS.
    Alone(PathBuf),
    /// Somebody else has put the program here and knows how to renew it.
    Kept,
}

impl Home {
    pub fn find() -> Home {
        let Ok(program) = std::env::current_exe() else {
            return Home::Kept;
        };
        let variable = |name| std::env::var_os(name).map(PathBuf::from);
        match std::env::consts::OS {
            "windows" => Home::Alone(program),
            "macos" => bundle(&program),
            _ => image(&program, variable("APPIMAGE"), variable("APPDIR")),
        }
    }

    /// What the computer should start, today and after an update.
    pub fn program(&self) -> Option<PathBuf> {
        match self {
            // The folder that the program runs from is gone after it ends.
            Home::Alone(image) if cfg!(target_os = "linux") => Some(image.clone()),
            _ => std::env::current_exe().ok(),
        }
    }
}

fn bundle(program: &Path) -> Home {
    let is_app = |folder: &&Path| folder.extension().is_some_and(|end| end == "app");
    let Some(app) = program.ancestors().find(is_app) else {
        return Home::Kept;
    };
    // Started right from the disk image, or macOS runs a hidden copy of it.
    let is_borrowed = app.starts_with("/Volumes")
        || app
            .components()
            .any(|part| part.as_os_str() == "AppTranslocation");
    match is_borrowed {
        true => Home::Kept,
        false => Home::Alone(app.into()),
    }
}

/// Whatever is started from another AppImage inherits its variables, so they
/// are only about us if we lie inside.
fn image(program: &Path, image: Option<PathBuf>, inside: Option<PathBuf>) -> Home {
    match (image, inside) {
        (Some(image), Some(inside)) if program.starts_with(&inside) => Home::Alone(image),
        _ => Home::Kept,
    }
}

fn beside(place: &Path, ending: &str) -> PathBuf {
    let mut name = place.file_name().map(OsString::from).unwrap_or_default();
    name.push(ending);
    place.with_file_name(name)
}

/// Where to build the new program, so that it only has to be renamed.
pub(crate) fn draft(place: &Path) -> PathBuf {
    beside(place, ".new")
}

/// Whether this person may put anything there at all. It is better to know it
/// before the new version is fetched.
pub fn can_change(place: &Path) -> bool {
    let probe = beside(place, ".probe");
    let written = std::fs::File::create(&probe).is_ok();
    remove(&probe).is_ok() && written
}

/// Where the old program goes. Usually one name is enough, but another profile
/// may still run the program from before the last update.
fn aside(place: &Path) -> impl Iterator<Item = PathBuf> {
    let names = [".old", ".old2", ".old3", ".old4"];
    names.into_iter().map(|name| beside(place, name))
}

/// Puts `new` in the place of the program. The one that is running moves aside
/// and works on. If anything goes wrong, everything is as it was.
pub(crate) fn swap(place: &Path, new: &Path) -> io::Result<()> {
    let old = aside(place).find(|old| remove(old).is_ok());
    let old = old.ok_or(io::ErrorKind::ResourceBusy)?;
    rename(place, &old)?;
    rename(new, place).inspect_err(|_| {
        let _ = rename(&old, place);
    })
}

/// An antivirus likes to hold a program that has only just appeared.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let mut tries = 20;
    loop {
        match std::fs::rename(from, to) {
            Err(e) if cfg!(windows) && e.kind() == io::ErrorKind::PermissionDenied && tries > 0 => {
                tries -= 1;
                std::thread::sleep(Duration::from_millis(100));
            }
            renamed => return renamed,
        }
    }
}

/// Removes what the last update has left. The old program may still be running,
/// then it waits for another time.
pub fn tidy(place: &Path) {
    for left in aside(place).chain([draft(place)]) {
        let _ = remove(&left);
    }
}

pub(crate) fn remove(path: &Path) -> io::Result<()> {
    let removed = match path.symlink_metadata() {
        Ok(there) if there.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
        Err(e) => Err(e),
    };
    match removed {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Starts what is in this place now. It lives on when we end.
pub fn start(place: &Path, args: &[OsString]) -> io::Result<()> {
    let mut command = match cfg!(target_os = "macos") {
        true => {
            let mut open = Command::new("/usr/bin/open");
            open.arg("-n").arg(place).arg("--args");
            open
        }
        false => Command::new(place),
    };
    // Whatever macOS has started by itself, it ends with all its group, and
    // `open` would not have the time to do its work.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command.args(args).spawn().map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appimage_of_another_program_is_not_ours() {
        let there = |path: &str| Some(PathBuf::from(path));
        let ours = image(
            Path::new("/tmp/.mount_a/usr/bin/aravan"),
            there("/home/a/ARAvan.AppImage"),
            there("/tmp/.mount_a"),
        );
        assert_eq!(ours, Home::Alone("/home/a/ARAvan.AppImage".into()));
        // Our program from the package was started in a terminal that is an
        // AppImage itself.
        let kept = image(
            Path::new("/usr/bin/aravan"),
            there("/home/a/Terminal.AppImage"),
            there("/tmp/.mount_t"),
        );
        assert_eq!(kept, Home::Kept);
        assert_eq!(image(Path::new("/usr/bin/aravan"), None, None), Home::Kept);
    }

    #[test]
    fn application_is_its_whole_folder() {
        let inside = |folder: &str| {
            let path = format!("{folder}/ARAvan.app/Contents/MacOS/aravan");
            bundle(Path::new(&path))
        };
        assert_eq!(
            inside("/Applications"),
            Home::Alone("/Applications/ARAvan.app".into())
        );
        assert_eq!(inside("/Volumes/ARAvan"), Home::Kept);
        assert_eq!(
            inside("/private/var/folders/x/AppTranslocation/y/d"),
            Home::Kept
        );
        assert_eq!(bundle(Path::new("/usr/local/bin/aravan")), Home::Kept);
    }

    #[test]
    fn new_program_takes_the_place_of_the_old() {
        let folder = tempfile::tempdir().unwrap();
        let place = folder.path().join("aravan.exe");
        for version in ["two", "three"] {
            std::fs::write(&place, "old").unwrap();
            std::fs::write(draft(&place), version).unwrap();
            // The one before the last may have been left there.
            swap(&place, &draft(&place)).unwrap();
            assert_eq!(std::fs::read_to_string(&place).unwrap(), version);
            assert!(!draft(&place).exists());
        }
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 2);
        tidy(&place);
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    /// Another profile may still run the program from before the last update.
    #[cfg(windows)]
    #[test]
    fn old_program_that_still_runs_is_in_nobodys_way() {
        use std::os::windows::fs::OpenOptionsExt as _;
        let folder = tempfile::tempdir().unwrap();
        let place = folder.path().join("aravan.exe");
        let mut running = vec![];
        for version in ["one", "two", "three"] {
            std::fs::write(&place, "old").unwrap();
            std::fs::write(draft(&place), version).unwrap();
            swap(&place, &draft(&place)).unwrap();
            assert_eq!(std::fs::read_to_string(&place).unwrap(), version);
            for file in std::fs::read_dir(folder.path()).unwrap() {
                let path = file.unwrap().path();
                if path != place {
                    let mut held = std::fs::OpenOptions::new();
                    running.extend(held.read(true).share_mode(0).open(path));
                }
            }
        }
        tidy(&place);
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 4);
        drop(running);
        tidy(&place);
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    #[test]
    fn place_has_to_let_us_in() {
        let folder = tempfile::tempdir().unwrap();
        assert!(can_change(&folder.path().join("aravan.exe")));
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
        assert!(!can_change(&folder.path().join("nowhere/aravan.exe")));
    }

    #[test]
    fn failed_swap_leaves_the_old_program() {
        let folder = tempfile::tempdir().unwrap();
        let place = folder.path().join("aravan.exe");
        std::fs::write(&place, "old").unwrap();
        assert!(swap(&place, &draft(&place)).is_err());
        assert_eq!(std::fs::read_to_string(&place).unwrap(), "old");
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
    }
}
