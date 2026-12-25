//! How the person likes the window lies in a file of its own next to the
//! history: it is needed before there is a group, and it belongs to this
//! computer only.

use std::fs::{self, File};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use aravan_ui::look::Taste;
use tokio::time::{Instant, sleep_until};

const FILE: &str = "look.json";
/// There was only a name of a theme in it.
const OLD_FILE: &str = "theme";
/// Ours takes less than a page.
const LARGEST: u64 = 64 << 10;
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
    fs::create_dir_all(folder)?;
    // Whatever happens in the middle, one of the two files is whole.
    let new = folder.join("look.json.new");
    fs::write(&new, taste.to_json())?;
    fs::rename(new, folder.join(FILE))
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

    pub fn write(&mut self) -> io::Result<()> {
        match self.waiting.take() {
            Some((taste, _)) => write(&self.folder, &taste),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use aravan_ui::look::Sheet;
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
