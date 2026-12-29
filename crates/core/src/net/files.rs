//! Downloads the files that this computer should have and deletes the others.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aravan_protocol::{BlobHash, DeviceId};
use tokio::sync::watch;
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::{Instant, sleep_until};

use super::album::{Originals, has_place, tell_tight};
use super::blocking;
use super::download::{End, download, reachable};
use super::hub::Hub;
use super::pace::Pace;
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
    pub album: Originals,
    pub pace: Pace,
    changed: watch::Sender<u64>,
    /// Those that should be here and are not.
    expected: Mutex<HashMap<BlobHash, Expected>>,
}

type Done = (Wanted, io::Result<End>);
type Running = HashMap<BlobHash, (Wanted, AbortHandle)>;

struct Expected {
    size: u64,
    is_loading: bool,
}

impl Files {
    pub fn new(folder: PathBuf, album_speed: u64) -> io::Result<Files> {
        Ok(Files {
            shelf: Arc::new(Shelf::open(folder)?),
            album: Originals::default(),
            pace: Pace::new(album_speed),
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
    let mut moves = hub.moves.subscribe();
    // Not just how many there are: one may have taken the place of another.
    let (mut online, mut idle) = (hub.online(), hub.idle());
    let mut downloads: JoinSet<Done> = JoinSet::new();
    let mut running = Running::new();
    // Until when not to try again.
    let mut paused: HashMap<BlobHash, Instant> = HashMap::new();
    // How often in a row nobody had it.
    let mut missed: HashMap<BlobHash, u32> = HashMap::new();
    // Until when not to look how much place there is.
    let mut tight: Option<Instant> = None;
    loop {
        changed.mark_unchanged();
        let calm = Instant::now() + CALM;
        hub.files.shelf.before_the_list();
        let mut here = hub.files.shelf.lying();
        // The last byte of these may be here, but nobody has looked inside.
        for file in running.keys() {
            here.begun.extend(here.whole.remove_entry(file));
        }
        let (now_ms, released) = (hub.now_ms(), hub.files.album.take_released());
        let wanted = hub.try_journal(move |journal| journal.wanted_files(&here, &released, now_ms));
        let Ok((mut wanted, album)) = wanted.await else {
            return;
        };
        hub.files.album.set(album);
        // If everyone began with the same ones, all of them would come from
        // whoever has added them.
        let us = hub.identity.device.id();
        wanted.sort_by_key(|file| file.is_slow.then(|| distance(&us, &file.hash)));
        let all: HashSet<BlobHash> = wanted.iter().map(|file| file.hash).collect();
        let slow = wanted.iter().filter(|file| file.is_slow);
        let slow: HashSet<BlobHash> = slow.map(|file| file.hash).collect();
        let mut hurried = HashSet::new();
        running.retain(|hash, (file, task)| {
            // The person has opened it and waits for it now.
            let is_hurried = file.is_slow && all.contains(hash) && !slow.contains(hash);
            if is_hurried {
                hurried.insert(*hash);
            }
            let stays = all.contains(hash) && !is_hurried;
            if !stays {
                task.abort();
            }
            stays
        });
        paused.retain(|hash, _| all.contains(hash));
        missed.retain(|hash, _| all.contains(hash));
        let shelf = hub.files.shelf.clone();
        let (deleted, here) = blocking(move || (shelf.keep_only(&all), shelf.here())).await;
        let mut queue = wanted;
        // One that has just come is still being looked into.
        queue.retain(|Wanted { hash, .. }| {
            running.contains_key(hash) || hurried.contains(hash) || !here.contains_key(hash)
        });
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
            if tight.is_none() && !idle.is_empty() && !hub.is_in_room() {
                let is_running = running.values().any(|(file, _)| file.is_slow);
                let is_next = |file: &Wanted| file.is_slow && !paused.contains_key(&file.hash);
                let next = queue.iter().position(is_next).filter(|_| !is_running);
                if let Some(next) = next {
                    match has_place(&hub).await {
                        true => run(&hub, queue.remove(next), &mut running, &mut downloads),
                        false => tight = Some(Instant::now() + hub.config.patience * 6),
                    }
                }
            }
            if !queue.iter().any(|file| file.is_slow) {
                tell_tight(&hub, false);
            }
            let wake = paused.values().chain(&tight).min().copied();
            tokio::select! {
                changed = changed.changed() => match changed {
                    Ok(()) => break,
                    Err(_) => return,
                },
                Some(done) = downloads.join_next() => {
                    // The others were stopped.
                    let Ok((file, end)) = done else { continue };
                    let is_known = running.get(&file.hash).is_some_and(|(it, _)| *it == file);
                    if !is_known {
                        continue;
                    }
                    running.remove(&file.hash);
                    hub.files.set_loading(&file.hash, false);
                    let patience = hub.config.patience;
                    let pause = match end {
                        Ok(End::Whole) => None,
                        // It does not start before the talk is over.
                        Ok(End::Busy) => Some(Duration::ZERO),
                        Ok(End::More) => Some(patience / 2),
                        // Someone has come in the meantime.
                        Ok(End::Nobody(asked)) if !reachable(&hub, &file).is_subset(&asked) => {
                            Some(Duration::ZERO)
                        }
                        Ok(End::Nobody(_)) => {
                            let missed = missed.entry(file.hash).or_default();
                            *missed += 1;
                            Some(until_again(patience, *missed))
                        }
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
                Ok(()) = moves.changed() => {
                    let before = (online, idle);
                    (online, idle) = (hub.online(), hub.idle());
                    if !online.is_subset(&before.0) || !idle.is_subset(&before.1) {
                        // The new one may have everything.
                        paused.clear();
                        missed.clear();
                    }
                }
                () = sleep_until(wake.unwrap_or(calm)), if wake.is_some() => {
                    let now = Instant::now();
                    paused.retain(|_, until| *until > now);
                    tight = tight.filter(|until| *until > now);
                }
                () = hub.left() => return,
            }
        }
        sleep_until(calm).await;
    }
}

/// A friend who hears about a file with us may have it a moment later, so we
/// ask soon at first and then less and less often.
fn until_again(patience: Duration, missed: u32) -> Duration {
    let doubled = 2_u32.saturating_pow(missed.saturating_sub(1));
    (patience / 2).saturating_mul(doubled).min(patience * 60)
}

/// Begins everything that may be in the way of something else.
fn start(
    hub: &Arc<Hub>,
    queue: &mut Vec<Wanted>,
    paused: &HashMap<BlobHash, Instant>,
    running: &mut Running,
    downloads: &mut JoinSet<Done>,
) {
    let place = |file: &Wanted| usize::from(file.size > MAX_AUTOMATIC);
    let mut free = [SMALL, LARGE];
    for (file, _) in running.values().filter(|(file, _)| !file.is_slow) {
        free[place(file)] -= 1;
    }
    queue.retain(|file| {
        let free = &mut free[place(file)];
        if file.is_slow || *free == 0 || paused.contains_key(&file.hash) {
            return true;
        }
        *free -= 1;
        run(hub, *file, running, downloads);
        false
    });
}

fn run(hub: &Arc<Hub>, file: Wanted, running: &mut Running, downloads: &mut JoinSet<Done>) {
    let hub = hub.clone();
    let task = downloads.spawn(async move { (file, get(&hub, &file).await) });
    running.insert(file.hash, (file, task));
}

/// Different for everyone, and always the same.
fn distance(device: &DeviceId, file: &BlobHash) -> [u8; 32] {
    std::array::from_fn(|i| device.0[i] ^ file.0[i])
}

async fn get(hub: &Arc<Hub>, file: &Wanted) -> io::Result<End> {
    let end = tokio::select! {
        end = download(hub, file) => end?,
        () = hub.enters_room(), if file.is_slow => End::Busy,
    };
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
    fn friends_are_asked_less_and_less_often() {
        let patience = Duration::from_secs(10);
        let pauses = [1, 2, 3, 7, 8, 9, u32::MAX].map(|n| until_again(patience, n).as_secs());
        assert_eq!(pauses, [5, 10, 20, 320, 600, 600, 600]);
    }

    #[test]
    fn file_is_here_when_it_is_known_what_it_is() {
        let folder = tempfile::tempdir().unwrap();
        let files = Files::new(folder.path().into(), 1).unwrap();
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
