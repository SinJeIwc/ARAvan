//! The search by meaning, as the window and the terminal see it.
//!
//! The numbers themselves are counted in the background, a handful of messages
//! at a time: on a history of years the first run takes a while, and nobody
//! should wait for it. Until it is done, the search finds what has been counted
//! already, and [`Core::meaning_progress`] says how much that is.

use std::sync::Arc;
use std::time::Duration;

use aravan_protocol::ChannelId;
use tokio::task::JoinHandle;

use super::{Core, CoreError};
use crate::net::Node;
use crate::search::{Meaning, MeaningError, Progress};
use crate::view::Message;

/// How many messages go to the model at once. Enough for it to be worth the
/// asking, few enough that a slow answer costs us little.
const BATCH: usize = 16;

/// Between two batches: the first run must not eat the whole computer.
const BREATH: Duration = Duration::from_millis(200);

/// When there is nothing to count, or the model is not there at all. Somebody
/// writes a message, or starts Ollama, and we find out soon enough.
const AGAIN: Duration = Duration::from_secs(30);

impl Core {
    /// Messages about the same thing as these words, the closest first. The
    /// words themselves may be in none of them.
    ///
    /// Needs a model on this computer: without it there is nothing to count a
    /// question with, and the search by words is the only one that works.
    pub async fn search_by_meaning(
        &self,
        about: &str,
        channel: Option<ChannelId>,
        limit: usize,
    ) -> Result<Vec<(ChannelId, Message)>, CoreError> {
        let Some(meaning) = self.meaning.clone() else {
            return Err(CoreError::NoMeaning);
        };
        let asked = meaning.measure(vec![about.to_string()]).await?;
        let Some(asked) = asked.into_iter().next() else {
            return Err(MeaningError::Strange.into());
        };
        self.read(move |journal| journal.search_by_meaning(&asked, channel.as_ref(), limit))
            .await
    }

    /// How much of the history the search by meaning knows about. `None` when
    /// there is no model on this computer.
    pub async fn meaning_progress(&self) -> Result<Option<Progress>, CoreError> {
        if self.meaning.is_none() {
            return Ok(None);
        }
        Ok(Some(self.read(|journal| journal.meaning_progress()).await?))
    }
}

/// Starts the counting that goes on for as long as the core does.
pub(super) fn keep_counting(node: Arc<Node>, meaning: Arc<dyn Meaning>) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut complained = false;
        loop {
            let rest = match count_some(&node, &*meaning).await {
                Ok(true) => BREATH,
                Ok(false) => AGAIN,
                Err(e) => {
                    // Once: it is the same answer every half minute, and the
                    // window says it better anyway.
                    if !complained {
                        tracing::info!("nothing counts the meaning of messages: {e}");
                        complained = true;
                    }
                    AGAIN
                }
            };
            tokio::time::sleep(rest).await;
        }
    })
}

/// One batch. Says whether there was anything to count.
async fn count_some(node: &Node, meaning: &dyn Meaning) -> Result<bool, CoreError> {
    let model = meaning.model();
    let waiting = node
        .journal(move |journal| journal.waiting_for(&model, BATCH))
        .await??;
    if waiting.is_empty() {
        return Ok(false);
    }
    let (rows, texts): (Vec<_>, Vec<_>) = waiting.into_iter().unzip();
    let how_many = rows.len();
    let vectors = match meaning.measure(texts).await {
        Ok(vectors) => vectors,
        Err(e) => {
            if matches!(e, MeaningError::Strange) {
                // The model is there and still cannot do anything with these
                // texts. Asking again forever would hold up all the rest.
                node.journal(move |journal| journal.put_off(&rows))
                    .await??;
            }
            return Err(e.into());
        }
    };
    let counted: Vec<_> = rows.into_iter().zip(vectors).collect();
    node.journal(move |journal| journal.keep_meanings(&counted))
        .await??;
    tracing::debug!("counted the meaning of {how_many} messages");
    Ok(true)
}
