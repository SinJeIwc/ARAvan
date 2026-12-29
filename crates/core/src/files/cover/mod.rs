//! A picture from a film. The system knows how to play films and makes such
//! pictures for its own folders, so we ask it.

use std::path::Path;

use image::DynamicImage;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

/// How long the system may think. Some films are too much for it.
#[cfg(any(windows, target_os = "macos"))]
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(20);
/// Of the longer side.
#[cfg(any(windows, target_os = "macos"))]
const SIDE: u32 = 1024;

/// To be asked only about a film: about other files the system may think
/// forever. `None` if it does not know, which is always so on Linux.
pub fn cover(film: &Path) -> Option<DynamicImage> {
    let film = std::path::absolute(film).ok()?;
    #[cfg(windows)]
    return windows::cover(film);
    #[cfg(target_os = "macos")]
    return macos::cover(&film);
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = film;
        None
    }
}

#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests {
    use super::*;

    /// One second of orange.
    const FILM: &[u8] = include_bytes!("../../../testdata/film.mp4");

    /// The Windows of GitHub is a server and does not make them.
    fn system_makes_covers() -> bool {
        std::env::var_os("ARAVAN_NO_COVERS").is_none()
    }

    #[test]
    fn film_has_a_cover() {
        if !system_makes_covers() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let film = dir.path().join("-наш фильм.mp4");
        std::fs::write(&film, FILM).unwrap();
        let cover = cover(&film).unwrap().into_rgb8();
        let middle = cover.get_pixel(cover.width() / 2, cover.height() / 2).0;
        let far = middle.iter().zip([230, 120, 40]);
        assert!(
            far.clone().all(|(is, was)| is.abs_diff(was) < 25),
            "{middle:?}"
        );
        let (width, height) = (cover.width() as f32, cover.height() as f32);
        assert!((width / height - 16. / 9.).abs() < 0.1, "{width} {height}");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    /// The system keeps covers that it has made before, in another format.
    #[test]
    fn cover_is_the_same_the_second_time() {
        if !system_makes_covers() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let film = dir.path().join("фильм.mp4");
        std::fs::write(&film, FILM).unwrap();
        for time in 1..=4 {
            assert!(cover(&film).is_some(), "time {time}");
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
    }

    #[test]
    fn what_is_not_a_film_has_no_cover() {
        let dir = tempfile::tempdir().unwrap();
        let broken = dir.path().join("обрывок.mp4");
        std::fs::write(&broken, &FILM[..100]).unwrap();
        assert!(cover(&broken).is_none());
        assert!(cover(&dir.path().join("нет такого.mp4")).is_none());
    }
}
