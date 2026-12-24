//! Avatars go beside the history, each in a stream of its own: the hash there,
//! the picture back. An empty answer means "I do not have it".

use std::sync::Arc;

use aravan_protocol::{BlobHash, MAX_AVATAR_BYTES};
use iroh::endpoint::Connection;
use tokio::time::timeout;

use super::hub::Hub;
use super::{SessionEnd, frame};
use crate::CoreEvent;
use crate::journal::Journal;

/// Gives our pictures to a peer, one at a time.
pub(super) async fn give(hub: Arc<Hub>, connection: Connection) {
    while let Ok((mut send, mut recv)) = connection.accept_bi().await {
        let question = timeout(hub.config.patience, frame::read(&mut recv, 32)).await;
        let Ok(Ok(Some(hash))) = question else {
            continue;
        };
        let Ok(hash) = hash.try_into().map(BlobHash) else {
            continue;
        };
        let find = move |journal: &mut Journal| journal.picture(&hash);
        let Ok(found) = hub.desk.run(find).await else {
            return;
        };
        let picture = found.ok().flatten().unwrap_or_default();
        if frame::write(&mut send, &picture).await.is_ok() {
            let _ = send.finish();
        }
    }
}

/// Asks a peer for the pictures that we lack, now and whenever someone changes
/// theirs.
pub(super) async fn take(hub: Arc<Hub>, connection: Connection) {
    let mut people = hub.people.subscribe();
    loop {
        people.mark_unchanged();
        let Ok(complete) = take_missing(&hub, &connection).await else {
            return;
        };
        let changed = if complete {
            people.changed().await
        } else {
            // The peer may get it from someone else in the meantime.
            let changed = timeout(hub.config.patience * 6, people.changed()).await;
            changed.unwrap_or(Ok(()))
        };
        if changed.is_err() {
            return;
        }
    }
}

/// Returns whether nothing is missing any more.
async fn take_missing(hub: &Hub, connection: &Connection) -> Result<bool, SessionEnd> {
    // Otherwise every friend would send us the same picture.
    let _turn = hub.pictures.lock().await;
    let missing = hub.try_journal(|journal| journal.missing_pictures()).await;
    let missing = missing.map_err(|_| SessionEnd::Stopped)?;
    let mut complete = true;
    for hash in missing {
        let answer = timeout(hub.config.patience, ask(connection, hash)).await;
        let picture = answer.unwrap_or(Ok(vec![]))?;
        if picture.is_empty() || BlobHash::of(&picture) != hash {
            complete = false;
            continue;
        }
        let keep = hub.try_journal(move |journal| journal.keep_picture(&picture));
        keep.await.map_err(|_| SessionEnd::Stopped)?;
        hub.emit(CoreEvent::GroupChanged);
    }
    Ok(complete)
}

async fn ask(connection: &Connection, hash: BlobHash) -> Result<Vec<u8>, SessionEnd> {
    let streams = connection.open_bi().await;
    let (mut send, mut recv) = streams.map_err(|e| SessionEnd::from_close(&e))?;
    frame::write(&mut send, &hash.0).await?;
    let _ = send.finish();
    let picture = frame::read(&mut recv, MAX_AVATAR_BYTES).await?;
    Ok(picture.unwrap_or_default())
}
