//! The bot: a day told shortly and answers about a channel. The model runs on
//! this computer, and thinking over a day of talk takes it seconds, sometimes
//! a minute. So every question goes off on its own and the window lives on.

use std::future::Future;
use std::sync::Arc;

use aravan_core::{Core, CoreError};
use aravan_protocol::ChannelId;
use aravan_ui::link::{Said, Update};
use aravan_words::explain;

use super::Worker;

impl Worker {
    pub(super) fn sum_up_the_day(&mut self, core: Arc<Core>, channel: ChannelId) {
        let mind = self.mind.clone();
        self.think(async move { core.day_summary(&*mind, channel).await });
    }

    pub(super) fn ask_the_bot(&mut self, core: Arc<Core>, channel: ChannelId, question: String) {
        let mind = self.mind.clone();
        let asked = async move { core.bot_answer(&*mind, channel, &question).await };
        self.think(asked);
    }

    /// The person is not waiting for an answer any more. The model goes on
    /// chewing over there, but nobody listens to it.
    pub(super) fn forget_the_bot(&mut self) {
        self.thinking.abort_all();
    }

    /// One question at a time: there is one note, and it shows one answer.
    fn think(&mut self, asked: impl Future<Output = Result<String, CoreError>> + Send + 'static) {
        let Some(asker) = self.asker() else { return };
        self.thinking.abort_all();
        self.thinking.spawn(async move {
            let said = match asked.await {
                Ok(text) => Said::Answer(text),
                Err(e) => Said::Trouble(explain(&e)),
            };
            // The window may have been closed while it was thinking.
            let _ = asker.send(Update::Bot(said));
        });
    }
}
