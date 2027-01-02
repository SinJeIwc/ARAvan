//! Messages by page, from every side, and those that are searched for.

use aravan_core::view::Message as Said;
use aravan_core::{Core, CoreError};
use aravan_protocol::{ChannelId, EventId, OrderKey};
use aravan_ui::link::{Counting, Find, Message, Part, Update};

use super::Worker;
use super::news::shown;

/// Even one-line messages fill the tallest screen.
const PAGE: usize = 100;
const FOUND: usize = 40;

impl Worker {
    pub(super) async fn last_page(
        &mut self,
        core: &Core,
        channel: ChannelId,
        count: usize,
    ) -> Result<(), CoreError> {
        let count = count.max(PAGE);
        let (said, whole) = before(core, channel, None, count).await?;
        self.tell_page(core, channel, said, whole, Part::Last).await
    }

    pub(super) async fn older_page(
        &mut self,
        core: &Core,
        channel: ChannelId,
        key: OrderKey,
    ) -> Result<(), CoreError> {
        let (said, whole) = before(core, channel, Some(key), PAGE).await?;
        let part = Part::Older { before: key };
        self.tell_page(core, channel, said, whole, part).await
    }

    pub(super) async fn newer_page(
        &mut self,
        core: &Core,
        channel: ChannelId,
        key: OrderKey,
    ) -> Result<(), CoreError> {
        let (said, last) = after(core, channel, key, PAGE).await?;
        let part = Part::Newer { after: key, last };
        self.tell_page(core, channel, said, false, part).await
    }

    /// The last page if there is no such message here.
    pub(super) async fn page_around(
        &mut self,
        core: &Core,
        channel: ChannelId,
        id: EventId,
    ) -> Result<(), CoreError> {
        let found = core.message(id).await?;
        let Some((_, message)) = found.filter(|(place, _)| *place == channel) else {
            return self.last_page(core, channel, 0).await;
        };
        let key = (message.at, message.id);
        let (mut said, whole) = before(core, channel, Some(key), PAGE / 2).await?;
        let (newer, last) = after(core, channel, key, PAGE / 2).await?;
        said.push(message);
        said.extend(newer);
        let part = Part::Around { message: id, last };
        self.tell_page(core, channel, said, whole, part).await
    }

    async fn tell_page(
        &mut self,
        core: &Core,
        channel: ChannelId,
        said: Vec<Said>,
        whole: bool,
        part: Part,
    ) -> Result<(), CoreError> {
        self.tell_files_of(core, &said);
        let mut messages: Vec<Message> = vec![];
        for message in said {
            messages.push(shown(core, &self.people, message).await?);
        }
        self.tell(Update::Page {
            channel,
            messages,
            whole,
            part,
        });
        Ok(())
    }

    pub(super) async fn search(
        &self,
        core: &Core,
        words: String,
        channel: Option<ChannelId>,
        before: Option<OrderKey>,
        find: Find,
    ) -> Result<(), CoreError> {
        let mut found = match find {
            Find::Words => core.search(&words, channel, before, FOUND + 1).await?,
            Find::Meaning => match core.search_by_meaning(&words, channel, FOUND).await {
                Ok(found) => {
                    self.tell_counting(core).await;
                    found
                }
                // Not a word about the model here: the person types letter
                // after letter, and a complaint at each one would be in the
                // way. The window says once, in its own place, that the
                // search by meaning is not set up.
                Err(e) => {
                    tracing::debug!("the search by meaning: {e}");
                    self.tell(Update::Counting(None));
                    vec![]
                }
            },
        };
        let more = found.len() > FOUND;
        found.truncate(FOUND);
        let mut messages = vec![];
        for (place, message) in found {
            messages.push((place, shown(core, &self.people, message).await?));
        }
        self.tell(Update::Found {
            words,
            channel,
            find,
            messages,
            more,
            first: before.is_none(),
        });
        Ok(())
    }

    /// How far the counting of meanings has got, or that there is nothing on
    /// this computer to count them with.
    pub(super) async fn tell_counting(&self, core: &Core) {
        let counting = core.meaning_progress().await.ok().flatten();
        let counting = counting.map(|progress| Counting {
            counted: progress.counted,
            left: progress.left,
        });
        self.tell(Update::Counting(counting));
    }
}

/// And whether there is nothing before them.
async fn before(
    core: &Core,
    channel: ChannelId,
    key: Option<OrderKey>,
    count: usize,
) -> Result<(Vec<Said>, bool), CoreError> {
    // One more than needed tells whether there is anything else.
    let mut said = core.messages(channel, key, count + 1).await?;
    let whole = said.len() <= count;
    if !whole {
        said.remove(0);
    }
    Ok((said, whole))
}

/// And whether there is nothing after them.
async fn after(
    core: &Core,
    channel: ChannelId,
    key: OrderKey,
    count: usize,
) -> Result<(Vec<Said>, bool), CoreError> {
    let mut said = core.messages_after(channel, key, count + 1).await?;
    let last = said.len() <= count;
    said.truncate(count);
    Ok((said, last))
}
