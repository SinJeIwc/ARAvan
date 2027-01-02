//! The way from one group to another. Until the person is really there, they
//! can still go back, even if the program ends halfway.

use std::path::{Path, PathBuf};

use aravan_protocol::GroupId;

use super::enter::joined;
use super::{Config, CoreError};
use crate::identity::{IdentityError, Keys, Left};
use crate::store::Store;

pub(super) const HISTORY: &str = "history.db";
pub(super) const FILES: &str = "files";

pub(super) struct Way {
    /// Where the history goes that was here.
    old: Old,
    /// The keys that were here.
    left: Option<Left>,
}

impl Way {
    /// From now on these keys are ours. Whatever was in the key store before is
    /// kept next to them if `can_return`.
    pub fn begin(config: &Config, keys: &Keys, can_return: bool) -> Result<Way, CoreError> {
        let old = Old::next(&config.data_dir);
        let left = config.keys.load()?.filter(|_| can_return);
        let left = left.map(|record| Left {
            number: old.number,
            record,
        });
        keys.save_leaving(&*config.keys, left.as_ref())?;
        Ok(Way { old, left })
    }

    /// Makes room for the history of another group.
    pub async fn clear(&self, folder: &Path) -> Result<(), CoreError> {
        self.old.take(folder).await
    }

    /// The person is there, so an error must not look as if they were not. The
    /// next start will try again.
    pub fn end(config: &Config, keys: &Keys) {
        if let Err(e) = keys.save(&*config.keys) {
            tracing::warn!("cannot forget the keys of the old group: {e}");
        }
    }

    /// Everything is as it was. `false` if there were no keys.
    pub async fn back(&self, config: &Config) -> Result<bool, CoreError> {
        self.old.give_back(&config.data_dir).await?;
        if let Some(left) = &self.left {
            config.keys.save(&left.record)?;
        }
        Ok(self.left.is_some())
    }
}

/// A way that was cut short ends here: in the new group if it is on this
/// computer already, and otherwise in the old one.
pub(super) async fn settle(config: &Config) -> Result<(), CoreError> {
    let left = match Left::load(&*config.keys) {
        Ok(Some(left)) => left,
        // Whoever needs the keys will find that out.
        Ok(None) | Err(IdentityError::Damaged) => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    if let Some(keys) = Keys::load(&*config.keys)?
        && joined(config, &keys.identity)?.is_some()
    {
        Way::end(config, &keys);
        return Ok(());
    }
    let old = Old::at(&config.data_dir, left.number);
    old.give_back(&config.data_dir).await?;
    Ok(config.keys.save(&left.record)?)
}

pub(super) fn has_history(folder: &Path) -> Result<bool, CoreError> {
    let path = folder.join(HISTORY);
    Ok(path.exists() && !Store::open(&path)?.is_empty()?)
}

pub(super) fn group_here(folder: &Path) -> Result<Option<GroupId>, CoreError> {
    let path = folder.join(HISTORY);
    Ok(match path.exists() {
        true => Store::open(&path)?.group()?,
        false => None,
    })
}

/// Makes room for another history.
pub(super) async fn set_aside(folder: &Path) -> Result<(), CoreError> {
    Old::next(folder).take(folder).await
}

/// Where an old history lies. It is never deleted: it may be the only copy.
struct Old {
    number: u32,
    history: PathBuf,
    files: PathBuf,
}

impl Old {
    fn at(folder: &Path, number: u32) -> Old {
        Old {
            number,
            history: folder.join(format!("history-old-{number}.db")),
            files: folder.join(format!("files-old-{number}")),
        }
    }

    /// Where there is nothing yet.
    fn next(folder: &Path) -> Old {
        let mut all = (1..).map(|number| Old::at(folder, number));
        let free = all.find(|old| !old.history.exists() && !old.files.exists());
        free.expect("numbers do not end")
    }

    /// Nothing is left where the history was. An empty one is not worth keeping.
    async fn take(&self, folder: &Path) -> Result<(), CoreError> {
        let path = folder.join(HISTORY);
        if !path.exists() {
            return Ok(());
        }
        if !has_history(folder)? {
            for suffix in SIDE_FILES {
                match std::fs::remove_file(with_suffix(&path, suffix)) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                    _ => {}
                }
            }
            return Ok(());
        }
        // If this fails, everything is still in its place.
        rename(&folder.join(FILES), &self.files).await?;
        rename_history(&path, &self.history).await
    }

    /// Undoes [`Old::take`], even if that was cut short, and can be cut short
    /// itself.
    async fn give_back(&self, folder: &Path) -> Result<(), CoreError> {
        if self.history.exists() {
            Box::pin(set_aside(folder)).await?;
        }
        rename(&self.files, &folder.join(FILES)).await?;
        rename_history(&self.history, &folder.join(HISTORY)).await
    }
}

/// SQLite keeps the newest changes in files next to the database.
const SIDE_FILES: [&str; 3] = ["", "-wal", "-shm"];

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

async fn rename_history(from: &Path, to: &Path) -> Result<(), CoreError> {
    for suffix in SIDE_FILES {
        rename(&with_suffix(from, suffix), &with_suffix(to, suffix)).await?;
    }
    Ok(())
}

/// If there is something to rename. Windows does not do it while someone is
/// reading there, an antivirus for example.
async fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut tries = 0;
    loop {
        match std::fs::rename(from, to) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) if tries < 20 => tries += 1,
            renamed => return renamed,
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use aravan_media::screen::Screens;

    use super::*;
    use crate::identity::{Founding, MemoryKeyStore};
    use crate::journal::Journal;
    use crate::net::NetConfig;
    use crate::sound::NoSound;
    use crate::speech::Deafness;

    /// The program may end after any step. Everything is as it was then, also
    /// if the way back is cut short as well.
    #[tokio::test]
    async fn every_step_can_be_the_last_one() {
        for steps in 0..=5 {
            for steps_back in 0..=2 {
                let home = tempfile::tempdir().unwrap();
                let folder = home.path();
                let config = Config {
                    data_dir: folder.into(),
                    keys: Arc::new(MemoryKeyStore::default()),
                    sound: Arc::new(NoSound),
                    speech: Arc::new(Deafness),
                    screens: Screens::none(),
                    computer: "Windows".into(),
                    net: NetConfig::default(),
                };
                let found = |name| {
                    let founding = Founding::new(1).unwrap();
                    let store = Store::open(&folder.join(HISTORY)).unwrap();
                    Journal::create(store, &founding, name).unwrap();
                    founding.keys
                };
                let keys = found("Друзья");
                keys.save(&*config.keys).unwrap();
                std::fs::create_dir(folder.join(FILES)).unwrap();
                std::fs::write(folder.join(FILES).join("mark"), "here").unwrap();

                let next = Founding::new(1).unwrap().keys;
                let Old { history, files, .. } = Old::next(folder);
                if steps > 0 {
                    Way::begin(&config, &next, true).unwrap();
                }
                if steps > 1 {
                    std::fs::rename(folder.join(FILES), &files).unwrap();
                }
                if steps > 2 {
                    std::fs::rename(folder.join(HISTORY), &history).unwrap();
                }
                if steps == 4 {
                    Store::open(&folder.join(HISTORY)).unwrap();
                }
                if steps == 5 {
                    found("Другие");
                }
                if steps == 3 && steps_back > 0 {
                    std::fs::rename(&files, folder.join(FILES)).unwrap();
                }
                if steps == 3 && steps_back > 1 {
                    std::fs::rename(&history, folder.join(HISTORY)).unwrap();
                }

                settle(&config).await.unwrap();
                let step = format!("{steps}, {steps_back}");
                let back = Keys::load(&*config.keys).unwrap().unwrap().identity;
                assert_eq!(back.device.id(), keys.identity.device.id(), "{step}");
                assert!(Left::load(&*config.keys).unwrap().is_none());
                let journal = joined(&config, &back).unwrap().expect(&step);
                assert_eq!(journal.group_name().unwrap(), "Друзья");
                let mark = std::fs::read(folder.join(FILES).join("mark"));
                assert_eq!(mark.expect(&step), b"here");
            }
        }
    }
}
