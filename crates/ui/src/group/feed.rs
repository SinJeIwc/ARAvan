//! What is known about one channel, in the order it is read.

use aravan_protocol::{EventId, OrderKey};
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
    /// And so is the very last one.
    end: bool,
    /// The first page has come.
    pub loaded: bool,
    /// Waiting for the page before.
    pub asked: bool,
    /// Waiting for the page after.
    pub asked_newer: bool,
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
    /// And this many at the bottom.
    After(usize),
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

    pub fn position(&self, id: EventId) -> Option<usize> {
        self.messages.iter().position(|message| message.id == id)
    }

    pub fn is_whole(&self) -> bool {
        self.whole
    }

    pub fn has_end(&self) -> bool {
        self.end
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
            Err(i) if i == self.messages.len() && !self.end => Change::None,
            Err(i) => {
                self.messages.insert(i, message);
                Change::Added(i)
            }
        }
    }

    /// The last page, for the first time or again. When it only adds to what
    /// is here, the person does not lose their place.
    pub fn load(&mut self, messages: Vec<Message>, whole: bool) -> Vec<Change> {
        if !self.is_part_of(&messages) {
            return vec![self.turn_to(messages, whole, true)];
        }
        self.end = true;
        self.put_all(messages)
    }

    /// The same for a page from the middle.
    pub fn load_around(&mut self, messages: Vec<Message>, whole: bool, last: bool) -> Vec<Change> {
        match self.is_part_of(&messages) {
            true => self.put_all(messages),
            false => vec![self.turn_to(messages, whole, last)],
        }
    }

    /// This page instead of what is here.
    pub fn turn_to(&mut self, messages: Vec<Message>, whole: bool, end: bool) -> Change {
        *self = Feed {
            messages,
            whole,
            end,
            loaded: true,
            ..Feed::default()
        };
        Change::All
    }

    fn is_part_of(&self, page: &[Message]) -> bool {
        let mut page = page.iter().map(|message| message.id);
        // Both are in the same order, so one pass is enough.
        let mut messages = self.messages.iter();
        let nothing_gone = messages.all(|old| page.any(|new| new == old.id));
        self.loaded && nothing_gone && !self.messages.is_empty()
    }

    /// The page may start earlier than the feed and end later.
    fn put_all(&mut self, messages: Vec<Message>) -> Vec<Change> {
        let changes = messages.into_iter().map(|message| self.put(message));
        changes.filter(|change| *change != Change::None).collect()
    }

    pub fn load_older(
        &mut self,
        before: OrderKey,
        mut messages: Vec<Message>,
        whole: bool,
    ) -> Change {
        self.asked = false;
        let first = self.messages.first().map(Message::order);
        if self.whole || first != Some(before) {
            return Change::None;
        }
        self.whole = whole;
        messages.retain(|message| message.order() < before);
        let added = messages.len();
        messages.append(&mut self.messages);
        self.messages = messages;
        Change::Before(added)
    }

    pub fn load_newer(
        &mut self,
        after: OrderKey,
        mut messages: Vec<Message>,
        last: bool,
    ) -> Change {
        self.asked_newer = false;
        let end = self.messages.last().map(Message::order);
        if self.end || end != Some(after) {
            return Change::None;
        }
        self.end = last;
        messages.retain(|message| message.order() > after);
        let added = messages.len();
        self.messages.append(&mut messages);
        Change::After(added)
    }

    /// From which row to show this one, so that there is something before it.
    pub fn with_some_before(&self, row: usize) -> usize {
        // Nobody knows how high they are until they are drawn.
        const ROOM: usize = 200;
        let height = |message: &Message| {
            let text = message.text.as_deref().unwrap_or_default();
            let lines = text.lines().map(|line| line.chars().count() / 40 + 1);
            let files = if message.files.is_empty() { 0 } else { ROOM };
            40 + lines.sum::<usize>() * 24 + files
        };
        let mut taken = 0;
        let before = self.messages[..row].iter().rev().take_while(|message| {
            taken += height(message);
            taken <= ROOM
        });
        row - before.count()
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
            pinned: false,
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
        let first = at(30, 1).order();
        assert_eq!(feed.load_older(first, older, true), Change::Before(2));
        assert_eq!(times(&feed), [10, 20, 30, 40]);
        assert_eq!(feed.put(at(5, 2)), Change::Added(0), "nothing is older");
        let first = at(5, 2).order();
        assert_eq!(feed.load_older(first, vec![at(1, 1)], true), Change::None);
    }

    /// The person may have gone elsewhere while the page was on its way.
    #[test]
    fn page_for_another_place_leaves_no_hole() {
        let mut feed = Feed::default();
        feed.load(vec![at(30, 1), at(40, 1)], false);
        let older = vec![at(10, 1), at(20, 1)];
        let elsewhere = at(21, 1).order();
        assert_eq!(feed.load_older(elsewhere, older, true), Change::None);
        assert!(!feed.is_whole());
        feed.load_around(vec![at(5, 1), at(6, 1)], false, false);
        let newer = vec![at(50, 1)];
        let elsewhere = at(40, 1).order();
        assert_eq!(feed.load_newer(elsewhere, newer, true), Change::None);
        assert!(!feed.has_end());
        assert_eq!(times(&feed), [5, 6]);
    }

    #[test]
    fn old_page_grows_to_the_end() {
        let mut feed = Feed::default();
        assert!(!feed.has_end());
        let page = vec![at(10, 1), at(20, 1)];
        assert_eq!(feed.load_around(page, false, false), [Change::All]);
        assert_eq!(feed.put(at(30, 1)), Change::None, "there is more between");
        assert_eq!(feed.put(at(15, 1)), Change::Added(1));
        let newer = |times: &[u64]| times.iter().map(|ms| at(*ms, 1)).collect::<Vec<_>>();
        let after = at(20, 1).order();
        let added = feed.load_newer(after, newer(&[25, 30]), false);
        assert_eq!(added, Change::After(2));
        assert_eq!(feed.put(at(40, 1)), Change::None);
        let after = at(30, 1).order();
        assert_eq!(feed.load_newer(after, vec![], true), Change::After(0));
        assert!(feed.has_end());
        assert_eq!(feed.put(at(40, 1)), Change::Added(5));
        assert_eq!(times(&feed), [10, 15, 20, 25, 30, 40]);
    }

    #[test]
    fn reload_of_an_old_page_only_adds() {
        let mut feed = Feed::default();
        feed.load_around(vec![at(20, 1), at(40, 1)], false, false);
        let page = || [10, 20, 30, 40, 50].map(|ms| at(ms, 1)).to_vec();
        assert_eq!(feed.load_around(page(), false, true), [Change::Added(1)]);
        assert_eq!(times(&feed), [20, 30, 40]);
        assert!(!feed.has_end(), "50 is not here yet");
        // The last page goes right on from what is here.
        assert_eq!(feed.load(page(), false), [Change::Added(3)]);
        assert!(feed.has_end());
        assert_eq!(times(&feed), [20, 30, 40, 50]);
    }

    #[test]
    fn found_message_has_something_before_it() {
        let mut feed = Feed::default();
        let mut page: Vec<_> = (0..20).map(|ms| at(ms, 1)).collect();
        page[9].text = Some("слово ".repeat(200));
        feed.load(page, true);
        assert_eq!(feed.with_some_before(0), 0);
        assert_eq!(feed.with_some_before(1), 0);
        assert!((14..17).contains(&feed.with_some_before(18)));
        assert_eq!(feed.with_some_before(11), 10, "the long one would hide it");
        assert_eq!(feed.with_some_before(10), 10);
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
