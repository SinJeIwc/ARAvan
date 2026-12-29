//! Pictures and files go beside the history. Every question has a stream of
//! its own, and an empty answer means "I do not have it".

use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use aravan_protocol::{Ask, BlobHash, DeviceId, KEPT, MAX_ASK_BYTES, Pieces, Stock};
use iroh::endpoint::{Connection, RecvStream, SendStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::timeout;

use super::hub::Hub;
use super::{SessionEnd, blocking, frame, screen};
use crate::journal::Journal;

/// Questions of one peer that we answer at the same time. An honest one does
/// not ask for that many pieces at once, so there is always room for the
/// small questions.
const ANSWERS: usize = 16;

/// How many times longer than one part the whole answer may take. A piece of a
/// file comes in two minutes even if four of them share 300 kbit/s.
const WHOLE: u32 = 12;

/// Messages go first, files take what is left of the connection.
const FILE_PRIORITY: i32 = -1;

/// `patience` is for each part of the answer. The whole of it may take much
/// longer, because the connection may be slow, but not for ever.
pub(super) async fn ask(
    connection: &Connection,
    question: Ask,
    max: usize,
    patience: Duration,
) -> Result<Vec<u8>, SessionEnd> {
    let begin = async {
        let streams = connection.open_bi().await;
        let (mut send, recv) = streams.map_err(|e| SessionEnd::from_close(&e))?;
        frame::write(&mut send, &question.encode()).await?;
        let _ = send.finish();
        Ok::<_, SessionEnd>(recv)
    };
    let mut recv = timeout(patience, begin)
        .await
        .map_err(|_| SessionEnd::Silent)??;
    let answer = frame::read_slowly(&mut recv, max, patience);
    let answer = timeout(patience * WHOLE, answer).await;
    let answer = answer.map_err(|_| SessionEnd::Silent)??;
    Ok(answer.unwrap_or_default())
}

/// The others wait until it is done, but not for someone who is slow: after
/// `hurry` the next one may begin as well.
pub(super) async fn in_turn<T>(
    turn: &Semaphore,
    hurry: Duration,
    work: impl Future<Output = T>,
) -> T {
    let permit = turn.acquire().await;
    let mut work = pin!(work);
    if let Ok(done) = timeout(hurry, &mut work).await {
        return done;
    }
    drop(permit);
    work.await
}

pub(super) async fn answer(hub: Arc<Hub>, device: DeviceId, connection: Connection) {
    let turns = Arc::new(Semaphore::new(ANSWERS));
    loop {
        let turn = turns.clone().acquire_owned().await;
        let (Ok(turn), Ok((send, recv))) = (turn, connection.accept_bi().await) else {
            return;
        };
        tokio::spawn(answer_one(hub.clone(), device, (send, recv), turn));
    }
}

async fn answer_one(
    hub: Arc<Hub>,
    device: DeviceId,
    (send, mut recv): (SendStream, RecvStream),
    turn: OwnedSemaphorePermit,
) -> Option<()> {
    let question = timeout(hub.config.patience, frame::read(&mut recv, MAX_ASK_BYTES));
    let question = Ask::decode(&question.await.ok()?.ok()??)?;
    if let Ask::Screen { take, codecs, fps } = question {
        screen::perform(hub, device, (send, recv), (take, codecs, fps), turn).await;
        return Some(());
    }
    // The peer may stop reading in the middle.
    let limit = hub.config.patience * 60;
    timeout(limit, give(&hub, question, send)).await.ok()?
}

async fn give(hub: &Hub, question: Ask, mut send: SendStream) -> Option<()> {
    let found = match question {
        Ask::Picture(hash) => {
            let find = move |journal: &mut Journal| journal.picture(&hash);
            hub.desk.run(find).await.ok()?.ok()?
        }
        Ask::Stock(file) => hub.files.shelf.stock(&file).as_ref().map(Stock::encode),
        Ask::Hashes(file) => pieces(hub, file).await,
        Ask::Piece { file, number } => {
            let _ = send.set_priority(FILE_PRIORITY);
            piece(hub, file, number).await
        }
        Ask::Keeps(file) => {
            let is_kept = hub.files.album.keeps(&hub.files.shelf, &file);
            is_kept.then(|| KEPT.to_vec())
        }
        // It is not one answer, but a whole conversation.
        Ask::Screen { .. } => return None,
    };
    let answer = found.unwrap_or_default();
    frame::write(&mut send, &answer).await.ok()?;
    send.finish().ok()
}

async fn pieces(hub: &Hub, file: BlobHash) -> Option<Vec<u8>> {
    let shelf = hub.files.shelf.clone();
    let pieces = blocking(move || shelf.pieces(&file)).await?;
    Some(Pieces::to_bytes(&pieces))
}

async fn piece(hub: &Hub, file: BlobHash, number: u64) -> Option<Vec<u8>> {
    let shelf = hub.files.shelf.clone();
    let was_whole = shelf.size(&file).is_some();
    let piece = blocking(move || shelf.piece(&file, number)).await;
    if was_whole && hub.files.shelf.size(&file).is_none() {
        // It turned out to be damaged. Someone else may have a good one.
        hub.files.look_again();
    }
    piece
}
