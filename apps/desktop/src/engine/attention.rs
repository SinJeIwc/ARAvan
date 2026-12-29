//! Whether the person sits at this computer. If they have several, only the one
//! they sit at calls them and only this one reads for them.

use std::sync::Arc;
use std::time::Duration;

use aravan_core::{Core, CoreError};
use aravan_protocol::ChannelId;
use aravan_ui::link::Update;
use aravan_words::explain;
use tokio::time::{Instant, sleep_until};

use super::Worker;
use crate::fingers::Fingers;

/// Whoever reads or watches a film does not touch anything for a while.
const RESTS: Duration = Duration::from_secs(3 * 60);
const LOOK_AGAIN: Duration = Duration::from_secs(2);

pub struct Attention {
    fingers: Arc<dyn Fingers>,
    is_in_front: bool,
    /// Something has come to the open channel while nobody was there.
    has_missed: bool,
    looked: Instant,
}

impl Attention {
    pub fn new(fingers: Arc<dyn Fingers>) -> Attention {
        Attention {
            fingers,
            is_in_front: false,
            has_missed: false,
            looked: Instant::now(),
        }
    }

    /// Where the system does not tell about the hands, our window has to do.
    fn is_here(&self) -> bool {
        match self.fingers.idle() {
            Some(idle) => idle < RESTS,
            None => self.is_in_front,
        }
    }

    /// If they are nowhere, all of the computers call.
    pub fn may_call(&self, core: &Core) -> bool {
        self.is_here() || !core.is_used_elsewhere()
    }

    pub async fn due(&self) {
        sleep_until(self.looked + LOOK_AGAIN).await;
    }
}

impl Worker {
    pub async fn set_in_front(&mut self, is_in_front: bool) {
        self.attention.is_in_front = is_in_front;
        self.look_for_the_person().await;
    }

    pub async fn look_for_the_person(&mut self) {
        self.attention.looked = Instant::now();
        let Some(core) = self.core() else { return };
        let is_here = self.attention.is_here();
        core.set_used(is_here);
        if is_here
            && std::mem::take(&mut self.attention.has_missed)
            && let Err(e) = self.catch_up(&core).await
        {
            self.tell(Update::Trouble(explain(&e)));
        }
    }

    async fn catch_up(&mut self, core: &Core) -> Result<(), CoreError> {
        if let Some(channel) = self.seen {
            core.mark_read(channel).await?;
        }
        self.count_unread(core).await
    }

    /// The channel in which a message is read as soon as it comes. Whoever has
    /// another computer may be there and has forgotten to close this window.
    pub async fn read_at_once(&mut self, core: &Core) -> Result<Option<ChannelId>, CoreError> {
        let is_alone = async || Ok::<_, CoreError>(core.computers().await?.len() < 2);
        if self.seen.is_none() || self.attention.is_here() || is_alone().await? {
            return Ok(self.seen);
        }
        self.attention.has_missed = true;
        Ok(None)
    }
}
