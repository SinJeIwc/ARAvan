//! Downloads the files that this computer should have and deletes the others.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aravan_protocol::{Ask, BlobHash, MAX_PIECES, MAX_STOCK_BYTES, PIECE_BYTES, Pieces, Stock};
use iroh::endpoint::Connection;
use tokio::sync::{Semaphore, watch};
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::{Instant, sleep_until, timeout_at};

use super::ask::ask;
use super::blocking;
use super::hub::Hub;
use crate::CoreEvent;
use crate::files::{FileState, MAX_AUTOMATIC, Part, Shelf, Wanted, look};

/// Files at the same time. The small ones do not have to wait until a film
/// has come.
const SMALL: usize = 6;
const LARGE: usize = 2;

/// Pieces at the same time, from one friend and altogether. All of them are in
/// the memory.
const LANES: usize = 4;
const PIECES: usize = 8;

/// The next piece is one of so many, at random. Friends who download the same
/// file then have different parts of it and can help each other.
const CHOICE: usize = 32;

/// How often to ask who else has the file by now.
const ROUND: Duration = Duration::from_secs(30);

/// Messages may come by the thousand, and there is no need to look at the
/// files after each of them.
const CALM: Duration = Duration::from_millis(300);

/// How often to tell about the progress.
const TELL: Duration = Duration::from_millis(300);

pub(crate) struct Files {
    pub shelf: Arc<Shelf>,
    changed: watch::Sender<u64>,
    /// Those that should be here and are not.
    expected: Mutex<HashMap<BlobHash, Expected>>,
    pieces: Semaphore,
}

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
            pieces: Semaphore::new(PIECES),
        })
    }

    /// Other files may be needed than before.
    pub fn look_again(&self) {
        self.changed.send_modify(|count| *count += 1);
    }

    pub fn state(&self, file: &BlobHash) -> FileState {
        if self.shelf.size(file).is_some() {
            return FileState::Here;
        }
        match self.expected.lock().unwrap().get(file) {
            None => FileState::Absent,
            Some(Expected { is_loading, .. }) if !is_loading => FileState::Waiting,
            Some(Expected { size, .. }) => match self.shelf.part(file) {
                None => FileState::Loading {
                    come: 0,
                    size: *size,
                },
                Some(part) => FileState::Loading {
                    come: part.come(),
                    size: part.pieces.size(),
                },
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

    fn set_loading(&self, file: &BlobHash, is_loading: bool) {
        if let Some(expected) = self.expected.lock().unwrap().get_mut(file) {
            expected.is_loading = is_loading;
        }
    }
}

/// How a download has ended.
enum End {
    Whole,
    /// Someone is still downloading it as well and will have more soon.
    More,
    Nobody,
    /// The disk is full, for example.
    Failed(io::Error),
}

/// Runs as long as the node.
pub(super) async fn tend(hub: Arc<Hub>) {
    let mut changed = hub.files.changed.subscribe();
    let mut sessions = hub.count_sessions();
    let mut online = *sessions.borrow_and_update();
    let mut downloads: JoinSet<(Wanted, End)> = JoinSet::new();
    let mut running: HashMap<BlobHash, (Wanted, AbortHandle)> = HashMap::new();
    // Until when not to try again.
    let mut paused: HashMap<BlobHash, Instant> = HashMap::new();
    loop {
        changed.mark_unchanged();
        let calm = Instant::now() + CALM;
        let Ok(wanted) = hub.try_journal(|journal| journal.wanted_files()).await else {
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
        queue.retain(|file| !here.contains(&file.hash));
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
            if online > 0 {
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
                        End::Whole => None,
                        End::More => Some(patience / 2),
                        End::Nobody => Some(patience * 60),
                        End::Failed(e) => {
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
                    let before = online;
                    online = *sessions.borrow_and_update();
                    if online > before {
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
    downloads: &mut JoinSet<(Wanted, End)>,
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
        let task = downloads.spawn(async move { (file, download(&hub, &file).await) });
        running.insert(file.hash, (file, task));
        false
    });
}

async fn download(hub: &Arc<Hub>, file: &Wanted) -> End {
    loop {
        match round(hub, file).await {
            Ok(Round::Progress) => {}
            Ok(Round::End(End::Whole)) => return whole(hub, file).await,
            Ok(Round::End(end)) => return end,
            Err(e) => return End::Failed(e),
        }
    }
}

async fn whole(hub: &Hub, file: &Wanted) -> End {
    let (shelf, hash) = (hub.files.shelf.clone(), file.hash);
    let inside = blocking(move || look(&mut shelf.read(&hash)?)).await;
    if let Ok(danger) = inside.map(|look| look.danger)
        && danger.is_some()
    {
        let keep = hub.try_journal(move |journal| journal.file_is(&hash, danger));
        let _ = keep.await;
    }
    End::Whole
}

enum Round {
    Progress,
    End(End),
}

#[derive(Clone)]
struct Holder {
    connection: Connection,
    stock: Arc<Stock>,
}

/// Takes the file from everyone who has something of it, for a while.
async fn round(hub: &Arc<Hub>, file: &Wanted) -> io::Result<Round> {
    let mut holders = find_holders(hub, file).await;
    if holders.is_empty() {
        return Ok(Round::End(End::Nobody));
    }
    hub.files.set_loading(&file.hash, true);
    hub.emit(CoreEvent::File(file.hash));
    let part = find_part(hub, file, &holders).await?;
    if hub.files.shelf.size(&file.hash).is_some() {
        return Ok(Round::End(End::Whole));
    }
    let Some(part) = part else {
        return Ok(Round::End(End::Nobody));
    };
    holders.retain(|holder| holder.stock.size == part.pieces.size());
    let before = part.left();
    let taking = Arc::new(Taking {
        hub: hub.clone(),
        part: part.clone(),
        asked: Mutex::default(),
        until: Instant::now() + ROUND,
        told: Mutex::new(Instant::now()),
    });
    let mut lanes = JoinSet::new();
    for holder in &holders {
        for _ in 0..LANES.min(before) {
            lanes.spawn(taking.clone().lane(holder.clone()));
        }
    }
    while let Some(done) = lanes.join_next().await {
        done.unwrap_or(Ok(()))?;
    }
    let count = part.pieces.count();
    let is_downloading = |holder: &Holder| !holder.stock.is_whole(count);
    Ok(match part.left() {
        0 => Round::End(End::Whole),
        left if left < before => Round::Progress,
        _ if holders.iter().any(is_downloading) => Round::End(End::More),
        _ => Round::End(End::Nobody),
    })
}

async fn find_holders(hub: &Hub, file: &Wanted) -> Vec<Holder> {
    let (hash, limit, patience) = (file.hash, file.size, hub.config.patience);
    let mut asking = JoinSet::new();
    for connection in hub.connections() {
        asking.spawn(async move {
            let question = Ask::Stock(hash);
            let answer = ask(&connection, question, MAX_STOCK_BYTES, patience).await;
            let stock = Stock::decode(&answer.ok()?)?;
            let fits = stock.size <= limit && !stock.pieces.is_empty();
            let stock = Arc::new(stock);
            fits.then_some(Holder { connection, stock })
        });
    }
    let mut holders = vec![];
    let mut deadline = Instant::now() + patience * 2;
    while let Ok(Some(answer)) = timeout_at(deadline, asking.join_next()).await {
        if let Ok(Some(holder)) = answer {
            holders.push(holder);
            // Whoever is slower than that gets into the next round.
            deadline = deadline.min(Instant::now() + patience / 10);
        }
    }
    holders
}

/// What we have of the file already, or a new beginning. `None` if nobody can
/// say what it consists of.
async fn find_part(hub: &Hub, file: &Wanted, holders: &[Holder]) -> io::Result<Option<Arc<Part>>> {
    let (shelf, hash) = (hub.files.shelf.clone(), file.hash);
    let resumed = blocking(move || shelf.resume(&hash)).await?;
    if hub.files.shelf.size(&hash).is_some() {
        return Ok(None);
    }
    let has_size = |part: &Arc<Part>| {
        let mut sizes = holders.iter().map(|holder| holder.stock.size);
        sizes.any(|size| size == part.pieces.size())
    };
    // Whoever told us the size the last time may have been wrong.
    if let Some(part) = resumed.filter(has_size) {
        return Ok(Some(part));
    }
    for Holder { connection, stock } in holders {
        let hashes = if stock.size <= PIECE_BYTES as u64 {
            Ok(vec![])
        } else {
            let max = MAX_PIECES as usize * 32;
            ask(connection, Ask::Hashes(hash), max, hub.config.patience).await
        };
        let pieces = hashes
            .ok()
            .and_then(|hashes| Pieces::check(hash, stock.size, &hashes));
        if let Some(pieces) = pieces {
            let shelf = hub.files.shelf.clone();
            return blocking(move || shelf.begin(pieces)).await.map(Some);
        }
    }
    Ok(None)
}

/// One round of a download.
struct Taking {
    hub: Arc<Hub>,
    part: Arc<Part>,
    /// Pieces that are on their way.
    asked: Mutex<HashSet<u64>>,
    until: Instant,
    told: Mutex<Instant>,
}

impl Taking {
    /// Asks a friend for one piece after another.
    async fn lane(self: Arc<Self>, holder: Holder) -> io::Result<()> {
        while Instant::now() < self.until {
            let _room = self.hub.files.pieces.acquire().await;
            let Some(number) = self.choose(&holder.stock) else {
                break;
            };
            let is_good = self.take(&holder.connection, number).await;
            self.asked.lock().unwrap().remove(&number);
            if !is_good? {
                break;
            }
        }
        Ok(())
    }

    fn choose(&self, stock: &Stock) -> Option<u64> {
        let mut asked = self.asked.lock().unwrap();
        let useful = |number: &u64| stock.has(*number) && !asked.contains(number);
        let next = self.part.next(CHOICE, useful);
        let mut byte = [0];
        let _ = getrandom::fill(&mut byte);
        let number = *next.get(usize::from(byte[0]) % next.len().max(1))?;
        asked.insert(number);
        Some(number)
    }

    /// Returns whether there is any sense in asking this friend again.
    async fn take(&self, connection: &Connection, number: u64) -> io::Result<bool> {
        let file = self.part.pieces.file();
        let question = Ask::Piece { file, number };
        let patience = self.hub.config.patience;
        let Ok(piece) = ask(connection, question, PIECE_BYTES, patience).await else {
            return Ok(false);
        };
        let (shelf, part) = (self.hub.files.shelf.clone(), self.part.clone());
        let is_good = blocking(move || shelf.put(&part, number, &piece)).await?;
        let mut told = self.told.lock().unwrap();
        if is_good && told.elapsed() > TELL {
            *told = Instant::now();
            self.hub.emit(CoreEvent::File(file));
        }
        Ok(is_good)
    }
}
