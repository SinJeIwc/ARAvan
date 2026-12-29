//! Downloads the files that this computer should have and deletes the others.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aravan_protocol::BlobHash;
use tokio::sync::watch;
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::{Instant, sleep_until};

use super::blocking;
use super::download::{End, download};
use super::hub::Hub;
use crate::CoreEvent;
use crate::files::{FileState, MAX_AUTOMATIC, Shelf, Wanted, look};

/// Files at the same time. The small ones do not have to wait until a film
/// has come.
const SMALL: usize = 6;
const LARGE: usize = 2;

/// Messages may come by the thousand, and there is no need to look at the
/// files after each of them.
const CALM: Duration = Duration::from_millis(300);

pub(crate) struct Files {
    pub shelf: Arc<Shelf>,
    changed: watch::Sender<u64>,
    /// Those that should be here and are not.
    expected: Mutex<HashMap<BlobHash, Expected>>,
}

type Done = (Wanted, io::Result<End>);

struct Expected {
    size: u64,
    is_loading: bool,
}

impl Files {
    pub fn new(folder: PathBuf) -> io::Result<Files> {
        Ok(Files {
            shelf: Arc::new(Shelf::open(folder)?),
            changed: watch::channel(0).0,
            expected: Mutex::default(),
        })
    }

    /// Other files may be needed than before.
    pub fn look_again(&self) {
        self.changed.send_modify(|count| *count += 1);
    }

    pub fn state(&self, file: &BlobHash) -> FileState {
        let expected = self.expected.lock().unwrap();
        let expected = expected.get(file);
        let size = match expected {
            // Even with the last byte here, nobody knows yet what is inside.
            Some(Expected {
                size,
                is_loading: true,
            }) => *size,
            _ if self.shelf.size(file).is_some() => return FileState::Here,
            Some(_) => return FileState::Waiting,
            None => return FileState::Absent,
        };
        match self.shelf.part(file) {
            Some(part) => FileState::Loading {
                come: part.come(),
                size: part.pieces.size(),
            },
            None => FileState::Loading {
                come: self.shelf.size(file).unwrap_or(0),
                size,
            },
        }
    }

    /// Returns whether it is what was expected before.
    fn expect(&self, files: HashMap<BlobHash, Expected>) -> bool {
        let mut expected = self.expected.lock().unwrap();
        let is_same =
            expected.len() == files.len() && files.keys().all(|file| expected.contains_key(file));
        *expected = files;
        is_same
    }

    /// Returns whether it was different before.
    pub fn set_loading(&self, file: &BlobHash, is_loading: bool) -> bool {
        let mut expected = self.expected.lock().unwrap();
        let known = expected.get_mut(file);
        known.is_some_and(|file| std::mem::replace(&mut file.is_loading, is_loading) != is_loading)
    }
}

/// Runs as long as the node.
pub(super) async fn tend(hub: Arc<Hub>) {
    let mut changed = hub.files.changed.subscribe();
    let mut sessions = hub.count_sessions();
    // Not just how many there are: one may have taken the place of another.
    let mut online = hub.online();
    let mut downloads: JoinSet<Done> = JoinSet::new();
    let mut running: HashMap<BlobHash, (Wanted, AbortHandle)> = HashMap::new();
    // Until when not to try again.
    let mut paused: HashMap<BlobHash, Instant> = HashMap::new();
    loop {
        changed.mark_unchanged();
        let calm = Instant::now() + CALM;
        hub.files.shelf.before_the_list();
        let mut here = hub.files.shelf.lying();
        // The last byte of these may be here, but nobody has looked inside.
        for file in running.keys() {
            here.begun.extend(here.whole.remove_entry(file));
        }
        let now_ms = hub.now_ms();
        let wanted = hub.try_journal(move |journal| journal.wanted_files(&here, now_ms));
        let Ok(wanted) = wanted.await else {
            return;
        };
        let all: HashSet<BlobHash> = wanted.iter().map(|file| file.hash).collect();
        running.retain(|hash, (_, task)| {
            let is_wanted = all.contains(hash);
            if !is_wanted {
                task.abort();
            }
            is_wanted
        });
        paused.retain(|hash, _| all.contains(hash));
        let shelf = hub.files.shelf.clone();
        let (deleted, here) = blocking(move || (shelf.keep_only(&all), shelf.here())).await;
        let mut queue = wanted;
        // One that has just come is still being looked into.
        queue.retain(|file| running.contains_key(&file.hash) || !here.contains_key(&file.hash));
        let expected = queue.iter().map(|file| {
            let expected = Expected {
                size: file.size,
                is_loading: running.contains_key(&file.hash),
            };
            (file.hash, expected)
        });
        let is_same = hub.files.expect(expected.collect());
        if !deleted.is_empty() || !is_same {
            hub.emit(CoreEvent::Files);
        }
        queue.retain(|file| !running.contains_key(&file.hash));

        loop {
            if !online.is_empty() {
                start(&hub, &mut queue, &paused, &mut running, &mut downloads);
            }
            let wake = paused.values().min().copied();
            tokio::select! {
                changed = changed.changed() => match changed {
                    Ok(()) => break,
                    Err(_) => return,
                },
                Some(done) = downloads.join_next() => {
                    // The others were stopped.
                    let Ok((file, end)) = done else { continue };
                    running.remove(&file.hash);
                    hub.files.set_loading(&file.hash, false);
                    let patience = hub.config.patience;
                    let pause = match end {
                        Ok(End::Whole) => None,
                        Ok(End::More) => Some(patience / 2),
                        // Someone has come in the meantime.
                        Ok(End::Nobody(asked)) if !hub.online().is_subset(&asked) => {
                            Some(Duration::ZERO)
                        }
                        Ok(End::Nobody(_)) => Some(patience * 60),
                        // The disk is full, for example.
                        Err(e) => {
                            tracing::warn!("cannot keep a file: {e}");
                            hub.emit(CoreEvent::FilesFailed(e.to_string()));
                            Some(patience * 60)
                        }
                    };
                    if let Some(pause) = pause {
                        paused.insert(file.hash, Instant::now() + pause);
                        queue.push(file);
                    }
                    hub.emit(CoreEvent::File(file.hash));
                }
                Ok(()) = sessions.changed() => {
                    let before = std::mem::replace(&mut online, hub.online());
                    if !online.is_subset(&before) {
                        // The new one may have everything.
                        paused.clear();
                    }
                }
                () = sleep_until(wake.unwrap_or(calm)), if wake.is_some() => {
                    let now = Instant::now();
                    paused.retain(|_, until| *until > now);
                }
                () = hub.left() => return,
            }
        }
        sleep_until(calm).await;
    }
}

fn start(
    hub: &Arc<Hub>,
    queue: &mut Vec<Wanted>,
    paused: &HashMap<BlobHash, Instant>,
    running: &mut HashMap<BlobHash, (Wanted, AbortHandle)>,
    downloads: &mut JoinSet<Done>,
) {
    let is_large = |file: &Wanted| file.size > MAX_AUTOMATIC;
    let large = running.values().filter(|(file, _)| is_large(file)).count();
    let mut free = [SMALL - (running.len() - large), LARGE - large];
    queue.retain(|file| {
        let free = &mut free[usize::from(is_large(file))];
        if *free == 0 || paused.contains_key(&file.hash) {
            return true;
        }
        *free -= 1;
        let (hub, file) = (hub.clone(), *file);
        let task = downloads.spawn(async move { (file, get(&hub, &file).await) });
        running.insert(file.hash, (file, task));
        false
    });
}

async fn get(hub: &Arc<Hub>, file: &Wanted) -> io::Result<End> {
    let end = download(hub, file).await?;
    if let End::Whole = end {
        look_inside(hub, file.hash).await;
    }
    Ok(end)
}

async fn look_inside(hub: &Hub, hash: BlobHash) {
    let shelf = hub.files.shelf.clone();
    let inside = blocking(move || look(&mut shelf.read(&hash)?)).await;
    let (danger, now_ms) = (inside.ok().and_then(|look| look.danger), hub.now_ms());
    let keep = hub.try_journal(move |journal| journal.file_came(&hash, danger, now_ms));
    let _ = keep.await;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Its last byte is here, but nobody has looked inside yet.
    #[test]
    fn file_is_here_when_it_is_known_what_it_is() {
        let folder = tempfile::tempdir().unwrap();
        let files = Files::new(folder.path().into()).unwrap();
        let held = files.shelf.add(&mut &b"MZ"[..]).unwrap();
        let expected = |is_loading| Expected {
            size: 2,
            is_loading,
        };
        files.expect(HashMap::from([(held.hash, expected(true))]));
        let coming = FileState::Loading { come: 2, size: 2 };
        assert_eq!(files.state(&held.hash), coming);
        files.set_loading(&held.hash, false);
        assert_eq!(files.state(&held.hash), FileState::Here);
    }
}
