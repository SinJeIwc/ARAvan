//! How the person likes the window lies in a file of its own next to the
//! history: it is needed before there is a group, and it belongs to this
//! computer only.

use std::fs::{self, File};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use aravan_ui::look::{Set, Taste, sets_from_json, sets_to_json};
use tokio::time::{Instant, sleep_until};

const FILE: &str = "look.json";
const SETS: &str = "looks.json";
/// There was only a name of a theme in it.
const OLD_FILE: &str = "theme";
/// Ours takes less than a page.
const LARGEST: u64 = 64 << 10;
const PICTURE: &str = "background.jpg";
/// Ours takes a couple of megabytes.
const LARGEST_PICTURE: u64 = 32 << 20;
/// Someone who drags a slider changes their mind a hundred times.
const PATIENCE: Duration = Duration::from_millis(500);

/// Anything unclear means that nothing has been chosen.
pub fn read(folder: &Path) -> Taste {
    if let Ok(text) = text(&folder.join(FILE)) {
        return Taste::from_json(&text);
    }
    let theme = text(&folder.join(OLD_FILE)).unwrap_or_default();
    Taste::from_theme(theme.trim())
}

fn text(path: &Path) -> io::Result<String> {
    let mut text = vec![];
    File::open(path)?.take(LARGEST).read_to_end(&mut text)?;
    Ok(String::from_utf8_lossy(&text).into_owned())
}

fn write(folder: &Path, taste: &Taste) -> io::Result<()> {
    replace(&folder.join(FILE), taste.to_json().as_bytes())
}

/// Whatever happens in the middle, the file is whole: the old one or the new
/// one.
pub fn replace(file: &Path, with: &[u8]) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = file.with_added_extension("new");
    let mut written = File::create(&new)?;
    written.write_all(with)?;
    // Otherwise the name may reach the disk before what is in the file.
    written.sync_all()?;
    drop(written);
    fs::rename(new, file)
}

/// Writes the taste a moment after it has changed.
pub struct Keeper {
    folder: PathBuf,
    waiting: Option<(Taste, Instant)>,
}

impl Keeper {
    pub fn new(folder: &Path) -> Keeper {
        Keeper {
            folder: folder.into(),
            waiting: None,
        }
    }

    pub fn put(&mut self, taste: Taste) {
        let due = self.waiting.take().map(|(_, due)| due);
        let due = due.unwrap_or_else(|| Instant::now() + PATIENCE);
        self.waiting = Some((taste, due));
    }

    /// Comes back when there is something to write, and maybe never.
    pub async fn due(&self) {
        match &self.waiting {
            Some((_, due)) => sleep_until(*due).await,
            None => std::future::pending().await,
        }
    }

    pub fn sets(&self) -> Vec<Set> {
        let text = text(&self.folder.join(SETS)).unwrap_or_default();
        sets_from_json(&text)
    }

    pub fn write_sets(&self, sets: &[Set]) -> io::Result<()> {
        replace(&self.folder.join(SETS), sets_to_json(sets).as_bytes())
    }

    /// The person's own picture behind the window.
    pub fn picture(&self) -> Option<Vec<u8>> {
        let file = File::open(self.folder.join(PICTURE)).ok()?;
        let mut picture = vec![];
        let read = file.take(LARGEST_PICTURE + 1).read_to_end(&mut picture);
        (read.ok()? as u64 <= LARGEST_PICTURE).then_some(picture)
    }

    pub fn hang(&self, picture: &[u8]) -> io::Result<()> {
        replace(&self.folder.join(PICTURE), picture)
    }

    pub fn write(&mut self) -> io::Result<()> {
        match self.waiting.take() {
            Some((taste, _)) => write(&self.folder, &taste),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use aravan_ui::look::{MOST_SETS, SET_NAME, Sheet};
    use tokio::time::sleep;

    use super::*;

    fn dense(glass: u8) -> Taste {
        Taste {
            glass,
            ..Taste::default()
        }
    }

    #[test]
    fn taste_is_kept_next_to_the_history() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path().join("not here yet");
        assert_eq!(read(&folder), Taste::default());
        write(&folder, &dense(75)).unwrap();
        write(&folder, &dense(80)).unwrap();
        assert_eq!(read(&folder), dense(80));
        assert_eq!(
            std::fs::read_dir(&folder).unwrap().count(),
            1,
            "nothing is left behind"
        );
        for damaged in [&b""[..], b"\xff\xfe\0", b"{\"glass\": "] {
            std::fs::write(folder.join(FILE), damaged).unwrap();
            assert_eq!(read(&folder), Taste::default());
        }
        let endless = vec![b' '; 100 << 20];
        std::fs::write(folder.join(FILE), endless).unwrap();
        assert_eq!(read(&folder), Taste::default());
    }

    #[test]
    fn as_many_sets_as_there_may_be_are_read_back() {
        let folder = tempfile::tempdir().unwrap();
        let keeper = Keeper::new(&folder.path().join("not here yet"));
        assert_eq!(keeper.sets(), []);
        let sets = (0..MOST_SETS).map(|number| {
            let name = format!("{number}{}", "\u{1f42a}".repeat(SET_NAME));
            Set::named(&name, dense(75)).unwrap()
        });
        let sets: Vec<_> = sets.collect();
        keeper.write_sets(&sets).unwrap();
        assert_eq!(keeper.sets(), sets);
        keeper.write_sets(&[]).unwrap();
        assert_eq!(keeper.sets(), []);
    }

    #[test]
    fn picture_is_replaced_and_a_huge_one_is_not_read() {
        let folder = tempfile::tempdir().unwrap();
        let keeper = Keeper::new(&folder.path().join("not here yet"));
        assert_eq!(keeper.picture(), None);
        keeper.hang(b"first").unwrap();
        keeper.hang(b"second").unwrap();
        assert_eq!(keeper.picture().unwrap(), b"second");
        keeper.hang(&vec![0; 33 << 20]).unwrap();
        assert_eq!(keeper.picture(), None);
    }

    #[test]
    fn old_theme_is_worn_until_something_is_changed() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path();
        std::fs::write(folder.join("theme"), "day\n").unwrap();
        assert_eq!(read(folder).sheet, Sheet::Light);
        write(folder, &dense(80)).unwrap();
        assert_eq!(read(folder), dense(80));
        assert!(folder.join("theme").exists(), "it is not ours to delete");
    }

    #[tokio::test(start_paused = true)]
    async fn dragging_a_slider_writes_once() {
        let folder = tempfile::tempdir().unwrap();
        let mut keeper = Keeper::new(folder.path());
        let mut writes = 0;
        for change in 0..100 {
            keeper.put(dense(70 + change % 30));
            tokio::select! {
                () = keeper.due() => {
                    keeper.write().unwrap();
                    writes += 1;
                }
                () = sleep(Duration::from_millis(4)) => {}
            }
        }
        assert_eq!(writes, 0, "the hand is still on it");
        keeper.due().await;
        keeper.write().unwrap();
        assert_eq!(read(folder.path()), dense(79));
        let nothing_more = sleep(Duration::from_secs(3600));
        tokio::select! {
            () = keeper.due() => panic!("there is nothing to write"),
            () = nothing_more => {}
        }
    }
}
