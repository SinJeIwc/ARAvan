//! What is known about one channel, in the order it is read.

use aravan_protocol::EventId;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};

use crate::link::Message;

/// Messages of one person closer than this stand under one name.
const PAUSE_MS: u64 = 5 * 60 * 1000;

#[derive(Default)]
pub struct Feed {
    messages: Vec<Message>,
    /// The first message ever is here.
    whole: bool,
    /// The first page has come.
    pub loaded: bool,
    /// Waiting for the page before.
    pub asked: bool,
}

/// What happened to the rows of the feed.
#[derive(PartialEq, Eq, Debug)]
pub enum Change {
    None,
    /// The row looks different now.
    Changed(usize),
    Added(usize),
    /// This many rows appeared at the top.
    Before(usize),
    All,
}

/// How a message is shown among its neighbours.
#[derive(PartialEq, Eq, Debug)]
pub struct Place {
    /// The date to write above, if a new day begins.
    pub day: Option<Date>,
    /// Whether the name and the picture are needed.
    pub named: bool,
}

impl Feed {
    pub fn messages(&self) -> &[Message] {
        &self.messages
    }

    pub fn get(&self, id: EventId) -> Option<&Message> {
        self.messages.iter().find(|message| message.id == id)
    }

    pub fn is_whole(&self) -> bool {
        self.whole
    }

    /// A message that has come or changed.
    pub fn put(&mut self, message: Message) -> Change {
        if !self.loaded {
            return Change::None;
        }
        // An event keeps its time forever, so an edited message stays in place.
        let place = self
            .messages
            .binary_search_by_key(&message.order(), Message::order);
        match place {
            Ok(i) if self.messages[i] == message => Change::None,
            Ok(i) => {
                self.messages[i] = message;
                Change::Changed(i)
            }
            // It belongs to a page that is not here yet.
            Err(0) if !self.whole => Change::None,
            Err(i) => {
                self.messages.insert(i, message);
                Change::Added(i)
            }
        }
    }

    /// The last page, for the first time or again. When it only adds to what
    /// is here, the person does not lose their place.
    pub fn load(&mut self, messages: Vec<Message>, whole: bool) -> Vec<Change> {
        let mut new = messages.iter().map(|message| message.id);
        // Both are in the same order, so one pass is enough.
        let nothing_gone = self.messages.iter().all(|old| new.any(|new| new == old.id));
        if self.loaded && nothing_gone && !self.messages.is_empty() {
            // The page may start earlier than the feed.
            let changes = messages.into_iter().map(|message| self.put(message));
            return changes.filter(|change| *change != Change::None).collect();
        }
        self.loaded = true;
        self.whole = whole;
        self.messages = messages;
        vec![Change::All]
    }

    pub fn load_older(&mut self, mut messages: Vec<Message>, whole: bool) -> Change {
        self.asked = false;
        if !self.loaded || self.whole {
            return Change::None;
        }
        self.whole = whole;
        if let Some(first) = self.messages.first() {
            messages.retain(|message| message.order() < first.order());
        }
        let added = messages.len();
        messages.append(&mut self.messages);
        self.messages = messages;
        Change::Before(added)
    }

    pub fn place(&self, i: usize) -> Place {
        let message = &self.messages[i];
        let before = i.checked_sub(1).map(|i| &self.messages[i]);
        let new_day = before.is_none_or(|before| day(before.at.ms) != day(message.at.ms));
        let continues = before.is_some_and(|before| {
            before.author == message.author
                && message.at.ms.saturating_sub(before.at.ms) < PAUSE_MS
                && message.reply.is_none()
        });
        Place {
            day: new_day.then(|| day(message.at.ms)),
            named: new_day || !continues,
        }
    }
}

pub fn local(ms: u64) -> ZonedDateTime {
    let time = i64::try_from(ms).ok();
    let time = time.and_then(|ms| Timestamp::from_millisecond(ms).ok());
    time.unwrap_or_default()
        .to_zoned_datetime(TimeZone::system())
}

fn day(ms: u64) -> Date {
    local(ms).date()
}

#[cfg(test)]
mod tests {
    use aravan_protocol::{Hlc, UserId};

    use super::*;

    fn at(ms: u64, author: u8) -> Message {
        let mut id = [author; 32];
        id[..8].copy_from_slice(&ms.to_be_bytes());
        Message {
            id: EventId(id),
            author: UserId([author; 32]),
            at: Hlc { ms, c: 0 },
            text: Some(ms.to_string()),
            edited: false,
            reply: None,
            files: vec![],
            reactions: vec![],
            names: vec![],
            to_me: false,
        }
    }

    fn times(feed: &Feed) -> Vec<u64> {
        feed.messages()
            .iter()
            .map(|message| message.at.ms)
            .collect()
    }

    #[test]
    fn late_message_takes_its_place() {
        let mut feed = Feed::default();
        assert_eq!(feed.put(at(1, 1)), Change::None, "the page will bring it");
        let page = vec![at(10, 1), at(30, 1)];
        assert_eq!(feed.load(page, false), [Change::All]);
        assert_eq!(feed.put(at(20, 2)), Change::Added(1));
        assert_eq!(feed.put(at(20, 2)), Change::None);
        assert_eq!(feed.put(at(40, 2)), Change::Added(3));
        assert_eq!(feed.put(at(5, 2)), Change::None, "it is on an older page");
        assert_eq!(times(&feed), [10, 20, 30, 40]);
        let edited = Message {
            edited: true,
            ..at(20, 2)
        };
        assert_eq!(feed.put(edited), Change::Changed(1));
    }

    #[test]
    fn reload_only_adds() {
        let mut feed = Feed::default();
        feed.load(vec![at(20, 1), at(40, 1)], false);
        let page = vec![at(10, 1), at(20, 1), at(30, 1), at(40, 1), at(50, 1)];
        assert_eq!(feed.load(page, false), [Change::Added(1), Change::Added(3)]);
        assert_eq!(times(&feed), [20, 30, 40, 50]);
        assert_eq!(feed.load(vec![at(20, 1)], true), [Change::All]);
    }

    #[test]
    fn older_page_goes_before() {
        let mut feed = Feed::default();
        feed.load(vec![at(30, 1), at(40, 1)], false);
        let older = vec![at(10, 1), at(20, 1), at(30, 1)];
        assert_eq!(feed.load_older(older, true), Change::Before(2));
        assert_eq!(times(&feed), [10, 20, 30, 40]);
        assert_eq!(feed.put(at(5, 2)), Change::Added(0), "nothing is older");
        assert_eq!(feed.load_older(vec![at(1, 1)], true), Change::None);
    }

    #[test]
    fn strange_times_do_no_harm() {
        for ms in [0, 1, i64::MAX as u64, u64::MAX] {
            assert!(!crate::words::time(&local(ms)).is_empty());
        }
    }

    #[test]
    fn neighbours_share_one_name() {
        let noon = jiff::civil::date(2026, 12, 25).at(12, 0, 0, 0);
        let noon = noon.to_zoned_datetime(TimeZone::system()).unwrap();
        let noon = noon.timestamp().as_millisecond() as u64;
        let minute = 60_000;
        let mut answer = at(noon + 3 * minute, 2);
        answer.reply = Some(crate::link::Reply {
            to: EventId([0; 32]),
            author: None,
            text: None,
        });
        let mut feed = Feed::default();
        feed.load(
            vec![
                at(noon, 1),
                at(noon + minute, 1),
                at(noon + 2 * minute, 2),
                answer,
                at(noon + 10 * minute, 2),
                at(noon + 24 * 60 * minute, 2),
            ],
            true,
        );
        let named: Vec<_> = (0..6).map(|i| feed.place(i).named).collect();
        assert_eq!(named, [true, false, true, true, true, true]);
        let days: Vec<_> = (0..6).map(|i| feed.place(i).day.is_some()).collect();
        assert_eq!(days, [true, false, false, false, false, true]);
    }
}
