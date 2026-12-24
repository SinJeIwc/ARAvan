//! Pictures and files go beside the history. Every question has a stream of
//! its own, and an empty answer means "I do not have it".

use std::sync::Arc;
use std::time::Duration;

use aravan_protocol::{Ask, BlobHash, MAX_ASK_BYTES, Pieces, Stock};
use iroh::endpoint::{Connection, RecvStream, SendStream};
use tokio::sync::Semaphore;
use tokio::time::timeout;

use super::hub::Hub;
use super::{SessionEnd, blocking, frame};
use crate::journal::Journal;

/// Questions of one peer that we answer at the same time. An honest one does
/// not ask for that many pieces at once, so there is always room for the
/// small questions.
const ANSWERS: usize = 16;

/// Messages go first, files take what is left of the connection.
const FILE_PRIORITY: i32 = -1;

/// `patience` is for each part of the answer, not for the whole of it: the
/// connection may be slow.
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
    let answer = frame::read_slowly(&mut recv, max, patience).await?;
    Ok(answer.unwrap_or_default())
}

pub(super) async fn answer(hub: Arc<Hub>, connection: Connection) {
    let turns = Arc::new(Semaphore::new(ANSWERS));
    loop {
        let turn = turns.clone().acquire_owned().await;
        let Ok((send, recv)) = connection.accept_bi().await else {
            return;
        };
        let hub = hub.clone();
        tokio::spawn(async move {
            let _turn = turn;
            // The peer may stop reading in the middle.
            let limit = hub.config.patience * 60;
            let _ = timeout(limit, answer_one(&hub, send, recv)).await;
        });
    }
}

async fn answer_one(hub: &Hub, mut send: SendStream, mut recv: RecvStream) -> Option<()> {
    let question = timeout(hub.config.patience, frame::read(&mut recv, MAX_ASK_BYTES));
    let question = Ask::decode(&question.await.ok()?.ok()??)?;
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
