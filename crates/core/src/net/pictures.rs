//! Avatars of the people in the group.

use std::sync::Arc;

use aravan_protocol::{Ask, BlobHash, MAX_AVATAR_BYTES};
use iroh::endpoint::Connection;
use tokio::time::timeout;

use super::SessionEnd;
use super::ask::{ask, in_turn};
use super::hub::Hub;
use crate::CoreEvent;

/// Asks a peer for the pictures that we lack, now and whenever someone changes
/// theirs.
pub(super) async fn take(hub: Arc<Hub>, connection: Connection) {
    let mut people = hub.people.subscribe();
    loop {
        people.mark_unchanged();
        // Otherwise every friend would send us the same picture.
        let taking = take_missing(&hub, &connection);
        let Ok(complete) = in_turn(&hub.pictures, hub.config.patience / 5, taking).await else {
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
    let missing = hub.try_journal(|journal| journal.missing_pictures()).await;
    let missing = missing.map_err(|_| SessionEnd::Stopped)?;
    let mut complete = true;
    for hash in missing {
        let question = Ask::Picture(hash);
        let answer = ask(connection, question, MAX_AVATAR_BYTES, hub.config.patience).await;
        let picture = match answer {
            Err(SessionEnd::Silent) => vec![],
            answer => answer?,
        };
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
