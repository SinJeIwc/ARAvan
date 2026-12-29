//! The download of one file, from everyone who has something of it.

use std::collections::{HashMap, HashSet};
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aravan_protocol::{Ask, MAX_PIECES, MAX_STOCK_BYTES, PIECE_BYTES, Pieces, Stock};
use tokio::sync::{Notify, Semaphore};
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep_until, timeout};

use super::ask::{ask, in_turn};
use super::blocking;
use super::hub::{Friend, Hub, LANES};
use super::pace::Turn;
use crate::CoreEvent;
use crate::files::{Part, Wanted};

/// The next piece is one of so many, at random. Friends who download the same
/// file then have different parts of it and can help each other.
const CHOICE: usize = 32;

/// How often to ask a friend who is downloading it too what they have by now,
/// and how long to leave alone someone who sends nothing good.
const ROUND: Duration = Duration::from_secs(30);

/// How often to tell about the progress.
const TELL: Duration = Duration::from_millis(300);

/// How a download has ended.
pub(super) enum End {
    Whole,
    /// We talk, and it has to wait.
    Busy,
    /// Someone is still downloading it as well and will have more soon.
    More,
    /// None of these has it. Friends by their sessions.
    Nobody(HashSet<u64>),
}

/// What a friend had for us.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Visit {
    Nothing,
    /// They are still downloading it as well.
    Soon,
    /// What they send is wrong, or does not come.
    Wrong,
}

struct Download {
    hub: Arc<Hub>,
    file: Wanted,
    part: tokio::sync::Mutex<Option<Arc<Part>>>,
    /// Held by whoever sends us the beginning.
    beginning: Semaphore,
    /// Pieces that are on their way.
    asked: Mutex<HashMap<u64, Asked>>,
    is_whole: Notify,
    told: Mutex<Instant>,
}

struct Asked {
    /// When someone was asked for it the last time.
    at: Instant,
    /// By their sessions.
    friends: Vec<u64>,
}

enum Next {
    Piece(u64),
    /// Everything is on its way from others. If it takes them longer than
    /// that, we ask here as well.
    Wait(Instant),
    Nothing,
}

/// Every friend is on their own here, so a slow one holds up nobody else.
pub(super) async fn download(hub: &Arc<Hub>, file: &Wanted) -> io::Result<End> {
    let (shelf, hash) = (hub.files.shelf.clone(), file.hash);
    let resumed = blocking(move || shelf.resume(&hash)).await?;
    let is_whole = || hub.files.shelf.size(&file.hash).is_some();
    if is_whole() {
        return Ok(End::Whole);
    }
    let download = Arc::new(Download {
        hub: hub.clone(),
        file: *file,
        part: tokio::sync::Mutex::new(resumed),
        beginning: Semaphore::new(1),
        asked: Mutex::default(),
        is_whole: Notify::new(),
        told: Mutex::new(Instant::now()),
    });
    let mut sessions = hub.count_sessions();
    let mut visits = JoinSet::new();
    // What the friends had the last time, and when to ask them again.
    let mut before: HashMap<u64, Option<(Visit, Instant)>> = HashMap::new();
    loop {
        sessions.mark_unchanged();
        let now = Instant::now();
        let may_ask = reachable(hub, file);
        for friend in hub.friends() {
            let id = friend.session;
            if may_ask.contains(&id)
                && match before.get(&id) {
                    None => true,
                    Some(None) => false,
                    Some(Some((_, again))) => *again <= now,
                }
            {
                before.insert(id, None);
                let download = download.clone();
                visits.spawn(async move { (id, download.visit(&friend).await) });
            }
        }
        if visits.is_empty() {
            break;
        }
        let again = before.values().flatten().map(|(_, again)| *again);
        // Those who are not asked any more have a time that has passed.
        let again = again.filter(|again| *again > now).min();
        tokio::select! {
            () = download.is_whole.notified() => break,
            Some(done) = visits.join_next() => {
                let Ok((id, visit)) = done else { continue };
                let visit = visit?;
                let pause = match visit {
                    Visit::Wrong => ROUND,
                    Visit::Nothing | Visit::Soon => hub.config.patience / 2,
                };
                before.insert(id, Some((visit, Instant::now() + pause)));
            }
            Ok(()) = sessions.changed() => {}
            () = sleep_until(again.unwrap_or(now)), if again.is_some() => {}
        }
    }
    if is_whole() {
        return Ok(End::Whole);
    }
    let mut visits = before.values().flatten();
    Ok(match visits.any(|(visit, _)| *visit == Visit::Soon) {
        true => End::More,
        false => End::Nobody(before.into_keys().collect()),
    })
}

/// Whom to ask for this file, by their sessions.
pub(super) fn reachable(hub: &Hub, file: &Wanted) -> HashSet<u64> {
    match file.is_slow {
        true => hub.idle(),
        false => hub.online(),
    }
}

impl Download {
    /// Takes from this friend for as long as they have something for us.
    async fn visit(self: Arc<Self>, friend: &Friend) -> io::Result<Visit> {
        loop {
            let Some(stock) = self.stock(friend).await else {
                return Ok(Visit::Nothing);
            };
            if self.hub.files.set_loading(&self.file.hash, true) {
                self.hub.emit(CoreEvent::File(self.file.hash));
            }
            let part = in_turn(&self.beginning, self.hurry(), self.part(friend, &stock));
            let Some(part) = part.await? else {
                return Ok(match stock.has(last(stock.size)) {
                    true => Visit::Wrong,
                    false => Visit::Soon,
                });
            };
            if part.pieces.size() != stock.size {
                return Ok(Visit::Wrong);
            }
            let is_all = stock.is_whole(part.pieces.count());
            let until = (!is_all).then(|| Instant::now() + ROUND);
            let stock = Arc::new(stock);
            let mut lanes = JoinSet::new();
            for _ in 0..LANES.min(part.left()) {
                let (friend, stock, part) = (friend.clone(), stock.clone(), part.clone());
                lanes.spawn(self.clone().lane(friend, stock, part, until));
            }
            let (mut have_come, mut is_good) = (0, true);
            while let Some(done) = lanes.join_next().await {
                let (pieces, is_lane_good) = done.unwrap_or(Ok((0, false)))?;
                have_come += pieces;
                is_good &= is_lane_good;
            }
            if have_come == 0 {
                return Ok(match (is_good, is_all) {
                    (false, _) => Visit::Wrong,
                    (true, true) => Visit::Nothing,
                    (true, false) => Visit::Soon,
                });
            }
        }
    }

    async fn stock(&self, friend: &Friend) -> Option<Stock> {
        let patience = self.hub.config.patience;
        let question = Ask::Stock(self.file.hash);
        let answer = ask(&friend.connection, question, MAX_STOCK_BYTES, patience);
        // It is short, even if the connection is slow.
        let answer = timeout(patience * 2, answer).await.ok()?;
        let stock = Stock::decode(&answer.ok()?)?;
        let fits = stock.size <= self.file.size && !stock.pieces.is_empty();
        fits.then_some(stock)
    }

    /// What has come already, or a new beginning.
    async fn part(&self, friend: &Friend, stock: &Stock) -> io::Result<Option<Arc<Part>>> {
        if let Some(part) = &*self.part.lock().await {
            return Ok(Some(part.clone()));
        }
        let Some((pieces, piece)) = self.beginning(friend, stock).await else {
            return Ok(None);
        };
        // Someone else may have been faster.
        let mut part = self.part.lock().await;
        if part.is_none() {
            let shelf = self.hub.files.shelf.clone();
            let begin = move || {
                let number = last(pieces.size());
                let part = shelf.begin(pieces)?;
                shelf.put(&part, number, &piece)?;
                Ok::<_, io::Error>(part)
            };
            *part = Some(blocking(begin).await?);
            if !self.file.has_place {
                self.hub.files.look_again();
            }
            self.piece_has_come();
        }
        Ok(part.clone())
    }

    /// The hashes of the pieces and the last piece. The hashes alone do not
    /// tell how long the last piece is, so without it we would have to believe
    /// what the friend says about the size.
    async fn beginning(&self, friend: &Friend, stock: &Stock) -> Option<(Pieces, Vec<u8>)> {
        let number = last(stock.size);
        if !stock.has(number) {
            return None;
        }
        let (connection, file) = (&friend.connection, self.file.hash);
        let patience = self.hub.config.patience;
        let hashes = if number == 0 {
            vec![]
        } else {
            let max = MAX_PIECES as usize * 32;
            let hashes = ask(connection, Ask::Hashes(file), max, patience).await;
            hashes.ok()?
        };
        let pieces = Pieces::check(file, stock.size, &hashes)?;
        if let Some(turn) = self.turn().await {
            turn.take(length(stock.size, number));
        }
        let _room = friend.pieces.acquire().await;
        let question = Ask::Piece { file, number };
        let piece = ask(connection, question, PIECE_BYTES, patience).await;
        let piece = piece.ok()?;
        pieces.fits(number, &piece).then_some((pieces, piece))
    }

    /// Asks a friend for one piece after another. Returns how many have come
    /// and whether there was nothing wrong with them.
    async fn lane(
        self: Arc<Self>,
        friend: Friend,
        stock: Arc<Stock>,
        part: Arc<Part>,
        until: Option<Instant>,
    ) -> io::Result<(usize, bool)> {
        let id = friend.session;
        let mut have_come = 0;
        while until.is_none_or(|until| Instant::now() < until) {
            let turn = self.turn().await;
            if self.file.is_slow && !self.hub.idle().contains(&id) {
                break;
            }
            let room = friend.pieces.acquire().await;
            let number = match self.choose(&stock, &part, id) {
                Next::Piece(number) => number,
                Next::Wait(until) => {
                    drop((room, turn));
                    sleep_until(until).await;
                    continue;
                }
                Next::Nothing => break,
            };
            if let Some(turn) = turn {
                turn.take(length(stock.size, number));
            }
            let is_good = self.take(&friend, &part, number).await;
            self.forget(number, id);
            if !is_good? {
                return Ok((have_come, false));
            }
            have_come += 1;
        }
        Ok((have_come, true))
    }

    /// The originals of the album share one speed.
    async fn turn(&self) -> Option<Turn<'_>> {
        match self.file.is_slow {
            true => Some(self.hub.files.pace.turn().await),
            false => None,
        }
    }

    fn choose(&self, stock: &Stock, part: &Part, id: u64) -> Next {
        let mut asked = self.asked.lock().unwrap();
        let useful = |number: &u64| stock.has(*number) && !asked.contains_key(number);
        let next = part.next(CHOICE, useful);
        let now = Instant::now();
        if !next.is_empty() {
            let mut byte = [0];
            let _ = getrandom::fill(&mut byte);
            let number = next[usize::from(byte[0]) % next.len()];
            let friends = vec![id];
            asked.insert(number, Asked { at: now, friends });
            return Next::Piece(number);
        }
        let others = |number: &u64| {
            let is_from_others = |asked: &Asked| !asked.friends.contains(&id);
            stock.has(*number) && asked.get(number).is_some_and(is_from_others)
        };
        let next = part.next(usize::MAX, others).into_iter();
        let Some(number) = next.min_by_key(|number| asked[number].at) else {
            return Next::Nothing;
        };
        let asked = asked.get_mut(&number).expect("it was found there");
        let until = asked.at + self.hurry();
        if now < until {
            return Next::Wait(until);
        }
        asked.at = now;
        asked.friends.push(id);
        Next::Piece(number)
    }

    fn forget(&self, number: u64, id: u64) {
        let mut asked = self.asked.lock().unwrap();
        if let Some(piece) = asked.get_mut(&number) {
            piece.friends.retain(|friend| *friend != id);
            if piece.friends.is_empty() {
                asked.remove(&number);
            }
        }
    }

    /// Returns whether it was the right piece.
    async fn take(&self, friend: &Friend, part: &Arc<Part>, number: u64) -> io::Result<bool> {
        let file = self.file.hash;
        let question = Ask::Piece { file, number };
        let patience = self.hub.config.patience;
        let Ok(piece) = ask(&friend.connection, question, PIECE_BYTES, patience).await else {
            return Ok(false);
        };
        let (shelf, part) = (self.hub.files.shelf.clone(), part.clone());
        let is_good = blocking(move || shelf.put(&part, number, &piece)).await?;
        if is_good {
            self.piece_has_come();
        }
        Ok(is_good)
    }

    fn piece_has_come(&self) {
        let file = self.file.hash;
        if self.hub.files.shelf.size(&file).is_some() {
            self.is_whole.notify_one();
        }
        let mut told = self.told.lock().unwrap();
        if told.elapsed() > TELL {
            *told = Instant::now();
            self.hub.emit(CoreEvent::File(file));
        }
    }

    /// How long a friend may take before we ask another one for the same.
    fn hurry(&self) -> Duration {
        self.hub.config.patience / 5
    }
}

/// The number of the last piece of a file of this size.
fn last(size: u64) -> u64 {
    size.div_ceil(PIECE_BYTES as u64).max(1) - 1
}

/// How long a piece of a file of this size is.
fn length(size: u64, number: u64) -> u64 {
    let before = number * PIECE_BYTES as u64;
    size.saturating_sub(before).min(PIECE_BYTES as u64)
}
