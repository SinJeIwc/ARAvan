//! The originals of the album: which of ours may go, because friends keep
//! them, and whether there is place for more.

use std::collections::HashSet;
use std::io;
use std::sync::{Arc, Mutex};

use aravan_protocol::{Ask, BlobHash, KEPT, UserId};
use iroh::endpoint::Connection;
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio::time::sleep;

use super::ask::ask;
use super::blocking;
use super::hub::Hub;
use crate::CoreEvent;
use crate::files::{AlbumFiles, Shelf};
use crate::journal::Journal;

/// So many others have to keep an original before we delete ours.
const KEEPERS: usize = 2;

/// Files to ask about at the same time.
const AT_ONCE: usize = 16;

/// How much of the album is on this computer.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct AlbumSize {
    /// Bytes, together with the small copies.
    pub taken: u64,
    /// Originals that will still come by themselves.
    pub coming: usize,
    /// They do not come, because the disk is almost full.
    pub is_tight: bool,
}

#[derive(Default)]
pub(crate) struct Originals {
    state: Mutex<State>,
    /// Changes when there is something to ask the friends about.
    questions: watch::Sender<u64>,
}

#[derive(Default)]
struct State {
    files: AlbumFiles,
    /// Friends keep them. True only for a moment, so it is used once.
    released: HashSet<BlobHash>,
    is_tight: bool,
}

impl Originals {
    pub fn set(&self, files: AlbumFiles) {
        let mut state = self.state.lock().unwrap();
        let is_new = !files.leaving.is_subset(&state.files.leaving);
        state.files = files;
        drop(state);
        if is_new {
            self.questions.send_modify(|count| *count += 1);
        }
    }

    /// Those that we could delete right now.
    pub fn take_released(&self) -> HashSet<BlobHash> {
        std::mem::take(&mut self.state.lock().unwrap().released)
    }

    /// Whether friends may delete theirs, as far as it depends on us.
    pub fn keeps(&self, shelf: &Shelf, file: &BlobHash) -> bool {
        self.state.lock().unwrap().files.kept.contains(file) && shelf.size(file).is_some()
    }

    pub fn size(&self, shelf: &Shelf) -> AlbumSize {
        let here = shelf.here();
        let state = self.state.lock().unwrap();
        let files = &state.files;
        AlbumSize {
            taken: files.all.iter().filter_map(|file| here.get(file)).sum(),
            coming: (files.coming.iter())
                .filter(|file| !here.contains_key(file))
                .count(),
            is_tight: state.is_tight,
        }
    }

    /// Returns whether it was different before.
    fn set_tight(&self, is_tight: bool) -> bool {
        let mut state = self.state.lock().unwrap();
        std::mem::replace(&mut state.is_tight, is_tight) != is_tight
    }
}

/// Whether one more original may come. Tells the window if that has changed.
pub(super) async fn has_place(hub: &Hub) -> bool {
    let (shelf, least) = (hub.files.shelf.clone(), hub.config.free_space);
    let free = blocking(move || shelf.free_space()).await;
    let has_place = free.unwrap_or_else(|e: io::Error| {
        // Some disks do not tell. If there is no place, writing will.
        tracing::warn!("no way to know how much place is left: {e}");
        u64::MAX
    }) >= least;
    tell_tight(hub, !has_place);
    has_place
}

pub(super) fn tell_tight(hub: &Hub, is_tight: bool) {
    if hub.files.album.set_tight(is_tight) {
        hub.emit(CoreEvent::Album);
    }
}

/// Runs as long as the node.
pub(super) async fn tend(hub: Arc<Hub>) {
    let album = &hub.files.album;
    let mut questions = album.questions.subscribe();
    let mut sessions = hub.count_sessions();
    let mut online = hub.online();
    loop {
        questions.mark_unchanged();
        let leaving: Vec<_> = {
            let state = album.state.lock().unwrap();
            state.files.leaving.iter().copied().collect()
        };
        for files in leaving.chunks(AT_ONCE) {
            let released = kept_by_others(&hub, files).await;
            if !released.is_empty() {
                album.state.lock().unwrap().released.extend(released);
                hub.files.look_again();
            }
        }
        loop {
            tokio::select! {
                Ok(()) = questions.changed() => break,
                Ok(()) = sessions.changed() => {
                    let before = std::mem::replace(&mut online, hub.online());
                    if !online.is_subset(&before) {
                        break;
                    }
                }
                // Friends load their originals slowly.
                () = sleep(hub.config.patience * 60), if !leaving.is_empty() => break,
                () = hub.left() => return,
            }
        }
    }
}

async fn kept_by_others(hub: &Arc<Hub>, files: &[BlobHash]) -> Vec<BlobHash> {
    let friends = Arc::new(others(hub).await);
    let mut questions = JoinSet::new();
    for file in files {
        let (hub, friends, file) = (hub.clone(), friends.clone(), *file);
        questions.spawn(async move { is_kept(&hub, &friends, file).await.then_some(file) });
    }
    questions.join_all().await.into_iter().flatten().collect()
}

/// Our other computers do not count: whoever loses one often loses both.
async fn others(hub: &Hub) -> Vec<(UserId, Connection)> {
    let me = hub.identity.user();
    let mut online = online(hub).await;
    online.retain(|(user, _)| *user != me);
    online
}

/// Everybody whom we could ask, and whose answer counts.
async fn online(hub: &Hub) -> Vec<(UserId, Connection)> {
    let friends = hub.friends();
    let find = move |journal: &mut Journal| {
        let suspended = journal.suspended_devices();
        let online = friends.into_iter().filter_map(|friend| {
            let user = journal.owner(&friend.device)?;
            let counts = !suspended.contains(&friend.device);
            counts.then_some((user, friend.connection))
        });
        online.collect()
    };
    hub.desk.run(find).await.unwrap_or_default()
}

/// Who has this file and is not going to delete it, of those who are online.
/// With our other computers.
pub(super) async fn keepers(hub: &Hub, file: BlobHash) -> HashSet<UserId> {
    answers(hub, &online(hub).await, file, usize::MAX).await
}

async fn is_kept(hub: &Hub, friends: &[(UserId, Connection)], file: BlobHash) -> bool {
    answers(hub, friends, file, KEEPERS).await.len() >= KEEPERS
}

/// Those who say that they keep it. So many are enough.
async fn answers(
    hub: &Hub,
    friends: &[(UserId, Connection)],
    file: BlobHash,
    enough: usize,
) -> HashSet<UserId> {
    let mut answers = JoinSet::new();
    for (user, connection) in friends {
        let (user, connection) = (*user, connection.clone());
        let patience = hub.config.patience;
        answers.spawn(async move {
            let answer = ask(&connection, Ask::Keeps(file), KEPT.len(), patience).await;
            (user, answer.is_ok_and(|answer| answer == KEPT))
        });
    }
    let mut keepers = HashSet::new();
    while keepers.len() < enough
        && let Some(answer) = answers.join_next().await
    {
        if let Ok((user, true)) = answer {
            keepers.insert(user);
        }
    }
    keepers
}
