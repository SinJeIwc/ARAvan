//! What deserves attention: unread messages, mentions, muted channels.

use std::collections::HashMap;
use std::ops::Range;

use aravan_protocol::{ChannelId, EventId, Hlc, MAX_MENTIONS, OrderKey, ReadMark, UserId};
use rusqlite::types::FromSql;
use rusqlite::{OptionalExtension, params};

use crate::journal::{Journal, JournalError};
use crate::store::{Store, StoreError, Stored, key_of, pos};
use crate::view::{END, Message, Person};

/// What has come to a channel since it was read.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Unread {
    pub messages: usize,
    /// How many of them mention us or answer us.
    pub mentions: usize,
}

/// A message to show even if the window is closed.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Notice {
    pub channel: ChannelId,
    pub message: Message,
    pub mentions_me: bool,
}

/// Whoever comes back after a week does not want hundreds of notices at once.
/// The counters will tell about those messages.
const FRESH_MS: u64 = 2 * 60 * 1000;

/// What there is to read in a channel.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reading {
    Messages,
    Photos,
}

impl Reading {
    /// Whatever others have added to the channel `?1` since `?2`. The person is
    /// `?3`.
    fn unseen(self) -> &'static str {
        match self {
            Reading::Messages => {
                "FROM events AS message INDEXED BY events_arrived
                 WHERE message.channel = ?1 AND message.rowid > ?2
                 AND message.kind = 'message.create'
                 AND message.author <> ?3 AND message.status = ?4 AND NOT EXISTS (
                     SELECT 1 FROM events AS change WHERE change.target = message.id
                     AND change.kind = 'message.delete' AND change.status = ?4
                 )"
            }
            // Those that were deleted are not in this table.
            Reading::Photos => {
                "FROM photos JOIN events AS message ON message.rowid = photos.photo
                 WHERE photos.channel = ?1 AND photos.photo > ?2
                 AND message.author <> ?3 AND message.status = ?4"
            }
        }
    }

    /// Everything in the channel `?1`.
    fn all(self) -> &'static str {
        match self {
            Reading::Messages => {
                "FROM events AS message
                 WHERE message.channel = ?1 AND message.kind = 'message.create'"
            }
            Reading::Photos => {
                "FROM photos JOIN events AS message ON message.rowid = photos.photo
                 WHERE photos.channel = ?1"
            }
        }
    }
}

const ACCEPTED: i64 = Stored::Accepted as i64;

impl Store {
    /// The last thing that had come to a channel when it was read, or when it
    /// was created if nobody has opened it.
    fn seen(&self, channel: &ChannelId) -> Result<i64, StoreError> {
        let mark = "SELECT COALESCE((SELECT seen FROM reads WHERE channel = ?1),
                                    (SELECT rowid FROM events WHERE id = ?1), 0)";
        let mut query = self.db.prepare_cached(mark)?;
        let seen: i64 = query.query_row([&channel.0.0[..]], |row| row.get(0))?;
        Ok(seen.max(self.came()?))
    }

    /// The last thing that was here when the person came in. It is kept apart
    /// from `reads`: that it is old does not mean that anybody has read it, and
    /// the other computers of the person would believe that.
    fn came(&self) -> Result<i64, StoreError> {
        let sql = "SELECT value FROM meta WHERE key = 'came'";
        let mut query = self.db.prepare_cached(sql)?;
        let came = query.query_row([], |row| row.get(0)).optional()?;
        Ok(came.map_or(0, i64::from_be_bytes))
    }

    fn come_now(&self) -> Result<(), StoreError> {
        let last = "SELECT COALESCE(MAX(rowid), 0) FROM events";
        let last: i64 = self.db.query_row(last, [], |row| row.get(0))?;
        let sql = "INSERT INTO meta (key, value) VALUES ('came', ?1)
                   ON CONFLICT (key) DO UPDATE SET value = ?1";
        self.db.execute(sql, [last.to_be_bytes()])?;
        Ok(())
    }

    /// One value about what is [unseen](Reading::unseen).
    fn about_new<T: FromSql>(
        &self,
        what: &str,
        (channel, reading): (&ChannelId, Reading),
        since: i64,
        me: &UserId,
    ) -> Result<T, StoreError> {
        let sql = format!("SELECT {what} {}", reading.unseen());
        let mut query = self.db.prepare_cached(&sql)?;
        let who = params![&channel.0.0[..], since, &me.0[..], ACCEPTED];
        Ok(query.query_row(who, |row| row.get(0))?)
    }

    fn unread(
        &self,
        channel: &ChannelId,
        reading: Reading,
        me: &UserId,
    ) -> Result<Unread, StoreError> {
        let seen = self.seen(channel)?;
        let count = |count: i64| usize::try_from(count).unwrap_or(usize::MAX);
        let messages = self.about_new("COUNT(*)", (channel, reading), seen, me)?;
        // A deleted message mentions nobody, see `Store::describe`.
        let sql = "SELECT COUNT(*) FROM mentions JOIN events ON events.rowid = mentions.message
             WHERE mentions.user = ?3 AND mentions.message > ?2
             AND channel = ?1 AND status = ?4 AND author <> ?3";
        let who = params![&channel.0.0[..], seen, &me.0[..], ACCEPTED];
        let mut query = self.db.prepare_cached(sql)?;
        let mentions = query.query_row(who, |row| row.get(0))?;
        Ok(Unread {
            messages: count(messages),
            mentions: count(mentions),
        })
    }

    /// Up to where there is nothing new in a channel, by the time of the
    /// messages. `None` if nobody has opened it. The number is different
    /// whenever something has been read.
    fn read_until(
        &self,
        channel: &ChannelId,
        reading: Reading,
        me: &UserId,
    ) -> Result<Option<(OrderKey, i64)>, StoreError> {
        let sql = "SELECT seen FROM reads WHERE channel = ?1";
        let mut query = self.db.prepare_cached(sql)?;
        let seen = query.query_row([&channel.0.0[..]], |row| row.get(0));
        let Some(seen) = seen.optional()? else {
            return Ok(None);
        };
        let place = (channel, reading);
        let new: Option<Vec<u8>> = self.about_new("MIN(message.pos)", place, seen, me)?;
        let sql = format!(
            "SELECT MAX(message.pos) {} AND message.pos < ?2",
            reading.all()
        );
        let mut query = self.db.prepare_cached(&sql)?;
        let before = params![&channel.0.0[..], new.unwrap_or(END.to_vec())];
        let last: Option<Vec<u8>> = query.query_row(before, |row| row.get(0))?;
        let last = last.and_then(|pos| <[u8; 44]>::try_from(pos).ok());
        let nothing = (Hlc { ms: 0, c: 0 }, EventId([0; 32]));
        Ok(Some((last.map_or(nothing, |pos| key_of(&pos)), seen)))
    }

    /// The person has read everything up to here at another computer. Whatever
    /// was said later stays new, and so does what has come after it. Returns
    /// whether anything has changed.
    fn read_up_to(
        &self,
        mark: &ReadMark,
        reading: Reading,
        me: &UserId,
    ) -> Result<bool, StoreError> {
        let (channel, seen) = (&mark.channel, self.seen(&mark.channel)?);
        let new = reading.unseen();
        let sql = format!("SELECT MIN(message.rowid) {new} AND message.pos > ?5");
        let who = params![
            &channel.0.0[..],
            seen,
            &me.0[..],
            ACCEPTED,
            pos(&mark.until)
        ];
        let mut query = self.db.prepare_cached(&sql)?;
        let later: Option<i64> = query.query_row(who, |row| row.get(0))?;
        let sql = format!("SELECT MAX(message.rowid) {new} AND message.rowid < ?5");
        let later = later.unwrap_or(i64::MAX);
        let who = params![&channel.0.0[..], seen, &me.0[..], ACCEPTED, later];
        let mut query = self.db.prepare_cached(&sql)?;
        let last: Option<i64> = query.query_row(who, |row| row.get(0))?;
        let Some(last) = last else { return Ok(false) };
        let sql = "INSERT INTO reads (channel, seen) VALUES (?1, ?2)
                   ON CONFLICT (channel) DO UPDATE SET seen = excluded.seen";
        let mut query = self.db.prepare_cached(sql)?;
        query.execute(params![&channel.0.0[..], last])?;
        Ok(true)
    }

    /// Everything that is in the channel now has been seen.
    fn mark_read(&self, channel: &ChannelId, reading: Reading) -> Result<(), StoreError> {
        let sql = format!(
            "INSERT INTO reads (channel, seen)
             SELECT message.channel, message.rowid {}
             ORDER BY message.rowid DESC LIMIT 1
             ON CONFLICT (channel) DO UPDATE SET seen = excluded.seen",
            reading.all()
        );
        self.db.prepare_cached(&sql)?.execute([&channel.0.0[..]])?;
        Ok(())
    }

    fn mark_read_up_to(&self, message: &EventId) -> Result<(), StoreError> {
        let sql = "INSERT INTO reads (channel, seen)
                   SELECT channel, rowid FROM events
                   WHERE id = ?1 AND kind IN ('message.create', 'photo.add')
                   ON CONFLICT (channel) DO UPDATE SET seen = MAX(seen, excluded.seen)";
        self.db.prepare_cached(sql)?.execute([&message.0[..]])?;
        Ok(())
    }

    fn is_read(&self, channel: &ChannelId, message: &EventId) -> Result<bool, StoreError> {
        let sql = "SELECT EXISTS (SELECT 1 FROM events WHERE id = ?1 AND rowid <= ?2)";
        let mut query = self.db.prepare_cached(sql)?;
        let seen = self.seen(channel)?;
        Ok(query.query_row(params![&message.0[..], seen], |row| row.get(0))?)
    }

    pub(crate) fn is_muted(&self, channel: &ChannelId) -> Result<bool, StoreError> {
        let sql = "SELECT EXISTS (SELECT 1 FROM muted WHERE channel = ?1)";
        let mut query = self.db.prepare_cached(sql)?;
        Ok(query.query_row([&channel.0.0[..]], |row| row.get(0))?)
    }

    fn mute(&self, channel: &ChannelId, muted: bool) -> Result<(), StoreError> {
        let sql = match muted {
            true => "INSERT OR IGNORE INTO muted (channel) VALUES (?1)",
            false => "DELETE FROM muted WHERE channel = ?1",
        };
        self.db.execute(sql, [&channel.0.0[..]])?;
        Ok(())
    }
}

impl Journal {
    /// Channels without news are not here.
    pub fn unread(&self, me: &UserId) -> Result<HashMap<ChannelId, Unread>, JournalError> {
        let mut unread = HashMap::new();
        for (channel, reading) in self.readable()? {
            let count = self.store().unread(&channel, reading, me)?;
            if count.messages > 0 {
                unread.insert(channel, count);
            }
        }
        Ok(unread)
    }

    /// The channels, and the album with them.
    fn readable(&self) -> Result<Vec<(ChannelId, Reading)>, JournalError> {
        let channels = self.channels()?.into_iter();
        let channels = channels.map(|channel| (channel.id, Reading::Messages));
        let album = self.stories_channel()?;
        let album = album.map(|album| (album.id, Reading::Photos));
        Ok(channels.chain(album).collect())
    }

    fn reading(&self, channel: &ChannelId) -> Result<Reading, JournalError> {
        Ok(match self.is_album(channel)? {
            true => Reading::Photos,
            false => Reading::Messages,
        })
    }

    /// The person has seen everything in this channel.
    pub fn mark_read(&self, channel: &ChannelId) -> Result<(), JournalError> {
        Ok(self.store().mark_read(channel, self.reading(channel)?)?)
    }

    /// The person has seen this message or this photo and what came to its
    /// channel earlier.
    pub fn mark_read_up_to(&self, message: &EventId) -> Result<(), JournalError> {
        Ok(self.store().mark_read_up_to(message)?)
    }

    /// What to tell another computer of the person, see [`Store::read_until`].
    pub(crate) fn read_marks(&self, me: &UserId) -> Result<Vec<(ReadMark, i64)>, JournalError> {
        let mut marks = vec![];
        for (channel, reading) in self.readable()? {
            if let Some((until, seen)) = self.store().read_until(&channel, reading, me)? {
                marks.push((ReadMark { channel, until }, seen));
            }
        }
        Ok(marks)
    }

    /// Returns whether anything is not new any more.
    pub(crate) fn read_elsewhere(
        &self,
        me: &UserId,
        marks: &[ReadMark],
    ) -> Result<bool, JournalError> {
        let mut changed = false;
        for mark in marks {
            let reading = self.reading(&mark.channel)?;
            changed |= self.store().read_up_to(mark, reading, me)?;
        }
        Ok(changed)
    }

    /// For someone who has just come: what was said before them is not news.
    pub fn begin_from_here(&self) -> Result<(), JournalError> {
        Ok(self.store().come_now()?)
    }

    /// Only mentions are told about in a muted channel. It is a choice of this
    /// computer, the others do not know.
    pub fn mute(&self, channel: &ChannelId, muted: bool) -> Result<(), JournalError> {
        Ok(self.store().mute(channel, muted)?)
    }

    /// `None` if a message that has just come is not worth a notice.
    pub fn notice(
        &self,
        me: &UserId,
        message: &EventId,
        now_ms: u64,
    ) -> Result<Option<Notice>, JournalError> {
        let Some((channel, message)) = self.message(message)? else {
            return Ok(None);
        };
        let age = now_ms.saturating_sub(message.at.ms);
        if message.author == *me || message.text.is_none() || age > FRESH_MS {
            return Ok(None);
        }
        let channels = self.channels()?;
        let Some(place) = channels.into_iter().find(|other| other.id == channel) else {
            return Ok(None);
        };
        let mentions_me = message.mentions.contains(me);
        if place.muted && !mentions_me || self.store().is_read(&channel, &message.id)? {
            return Ok(None);
        }
        Ok(Some(Notice {
            channel,
            message,
            mentions_me,
        }))
    }
}

/// Whom the text calls with an `@` and a name. If two people have the same
/// name, it is both of them.
pub fn mentioned(text: &str, people: &[Person]) -> Vec<UserId> {
    let mut found = vec![];
    for (_, user) in names(text, people) {
        if !found.contains(&user) && found.len() < MAX_MENTIONS {
            found.push(user);
        }
    }
    found
}

/// Where in the text those names are, together with the sign. They only
/// overlap if they are the same.
pub fn names(text: &str, people: &[Person]) -> Vec<(Range<usize>, UserId)> {
    let mut found: Vec<(Range<usize>, UserId)> = vec![];
    for (at, _) in text.match_indices('@') {
        // Somebody may have the sign in their name.
        let is_inside = found.last().is_some_and(|(last, _)| at < last.end);
        // Otherwise it is an address of a mailbox.
        if is_inside || text[..at].ends_with(char::is_alphanumeric) {
            continue;
        }
        let rest = &text[at + 1..];
        let called = people
            .iter()
            .filter(|person| starts_with_name(rest, &person.name));
        let length = |person: &Person| person.name.chars().count();
        // Of "Аня" and "Аня Б" the longer one is meant.
        let Some(longest) = called.clone().map(length).max() else {
            continue;
        };
        let end = at
            + 1
            + rest
                .chars()
                .take(longest)
                .map(char::len_utf8)
                .sum::<usize>();
        let called = called.filter(|person| length(person) == longest);
        found.extend(called.map(|person| (at..end, person.user)));
    }
    found
}

fn starts_with_name(text: &str, name: &str) -> bool {
    let mut text = text.chars();
    let same =
        |(a, b): (char, Option<char>)| b.is_some_and(|b| a.to_lowercase().eq(b.to_lowercase()));
    let begins = !name.is_empty() && name.chars().map(|a| (a, text.next())).all(same);
    begins && !text.next().is_some_and(char::is_alphanumeric)
}

#[cfg(test)]
mod tests {
    use aravan_protocol::testkit::Actor;
    use aravan_protocol::{Body, ChannelKind, Hlc, Role, VerifiedEvent};

    use super::*;
    use crate::testchat::{CHANNEL, Chat, NOW, message};

    fn mention(user: UserId, text: &str) -> Body {
        Body::MessageCreate {
            text: text.into(),
            reply_to: None,
            mentions: vec![user],
            attachments: vec![],
        }
    }

    fn unread_in(chat: &Chat, channel: ChannelId) -> (usize, usize) {
        let unread = chat.journal.unread(&chat.anya.user.id()).unwrap();
        let unread = unread.get(&channel).copied().unwrap_or_default();
        (unread.messages, unread.mentions)
    }

    fn games(chat: &mut Chat) -> ChannelId {
        let (name, kind) = ("игры".into(), ChannelKind::Text);
        ChannelId(chat.emit(true, None, Body::ChannelCreate { name, kind }))
    }

    #[test]
    fn mentions_are_counted_until_read() {
        let mut chat = Chat::new();
        let games = games(&mut chat);
        let (anya, borya) = (chat.anya.user.id(), chat.borya.user.id());
        chat.emit(false, Some(games), mention(anya, "@Аня, ты где?"));
        chat.emit(false, Some(games), mention(borya, "это я себе"));
        chat.emit(true, Some(games), mention(anya, "а это она себе"));
        let gone = chat.emit(false, Some(games), mention(anya, "@Аня"));
        assert_eq!(unread_in(&chat, games), (3, 2));
        chat.emit(false, Some(games), Body::MessageDelete { target: gone });
        assert_eq!(unread_in(&chat, games), (2, 1));
        chat.journal.mark_read(&games).unwrap();
        assert_eq!(unread_in(&chat, games), (0, 0));
        chat.emit(false, Some(games), mention(anya, "@Аня!"));
        assert_eq!(unread_in(&chat, games), (1, 1));
    }

    #[test]
    fn what_came_after_the_seen_message_stays_unread() {
        let mut chat = Chat::new();
        let games = games(&mut chat);
        let seen = chat.emit(false, Some(games), message("вижу"));
        let next = chat.emit(false, Some(games), message("ушла?"));
        chat.journal.mark_read_up_to(&seen).unwrap();
        assert_eq!(unread_in(&chat, games), (1, 0));
        chat.journal.mark_read_up_to(&next).unwrap();
        chat.journal.mark_read_up_to(&seen).unwrap();
        assert_eq!(unread_in(&chat, games), (0, 0));
    }

    /// What a computer would say about this channel to another one of its owner.
    fn mark(chat: &Chat, channel: ChannelId) -> ReadMark {
        let marks = chat.journal.read_marks(&chat.anya.user.id()).unwrap();
        let mut marks = marks.into_iter().map(|(mark, _)| mark);
        marks.find(|mark| mark.channel == channel).unwrap()
    }

    fn take(chat: &Chat, mark: ReadMark) -> bool {
        let me = chat.anya.user.id();
        chat.journal.read_elsewhere(&me, &[mark]).unwrap()
    }

    /// Borya has written it without a network, so it comes later than others.
    fn from_another_computer(
        chat: &mut Chat,
        channel: ChannelId,
        body: Body,
        at: Hlc,
    ) -> VerifiedEvent {
        let mut computer = Actor::new(2, 3);
        chat.give(&[computer.add_device(chat.group, 4_000)]);
        computer.emit_at(chat.group, Some(channel), body, at)
    }

    #[test]
    fn mark_is_the_last_message_before_anything_new() {
        let mut chat = Chat::new();
        let games = games(&mut chat);
        let me = chat.anya.user.id();
        assert_eq!(chat.journal.read_marks(&me).unwrap(), []);
        let first = chat.emit(false, Some(games), message("раз"));
        let second = chat.emit(false, Some(games), message("два"));
        chat.emit(false, Some(games), message("три"));
        chat.journal.mark_read_up_to(&second).unwrap();
        assert_eq!(mark(&chat, games).until.1, second);

        // Written earlier, and nobody has seen it.
        let late = Hlc {
            ms: chat.now - 15,
            c: 0,
        };
        let body = message("из поезда");
        let late = from_another_computer(&mut chat, games, body, late);
        chat.give(&[late]);
        assert_eq!(mark(&chat, games).until.1, first);
        chat.journal.mark_read(&games).unwrap();
        assert!(mark(&chat, games).until.0.ms >= chat.now);
    }

    #[test]
    fn mark_from_elsewhere_covers_only_what_was_before_it() {
        let mut chat = Chat::new();
        let games = games(&mut chat);
        for text in ["раз", "два", "три"] {
            chat.emit(false, Some(games), message(text));
        }
        let at = |ms| ReadMark {
            channel: games,
            until: (Hlc { ms, c: 0 }, EventId([0xFF; 32])),
        };
        let second = chat.now - 10;
        assert!(take(&chat, at(second)));
        assert_eq!(unread_in(&chat, games), (1, 0));
        assert!(!take(&chat, at(second)), "nothing new in it");
        assert!(!take(&chat, at(0)));
        assert_eq!(unread_in(&chat, games), (1, 0));
        assert!(take(&chat, at(u64::MAX)));
        assert_eq!(unread_in(&chat, games), (0, 0));
        let nowhere = ReadMark {
            channel: ChannelId(EventId([9; 32])),
            ..at(u64::MAX)
        };
        assert!(!take(&chat, nowhere));
    }

    /// It has come after a message that nobody has read yet.
    #[test]
    fn mark_does_not_jump_over_a_later_message() {
        let mut chat = Chat::new();
        let games = games(&mut chat);
        chat.emit(false, Some(games), message("раз"));
        let first = chat.now;
        chat.emit(false, Some(games), message("новое"));
        let at = Hlc { ms: first, c: 1 };
        let body = message("из поезда");
        let late = from_another_computer(&mut chat, games, body, at);
        let until = late.order_key();
        chat.give(&[late]);
        let channel = games;
        assert!(take(&chat, ReadMark { channel, until }));
        assert_eq!(unread_in(&chat, games), (2, 0));
    }

    #[test]
    fn notice_is_for_fresh_messages_of_others() {
        let mut chat = Chat::new();
        let games = games(&mut chat);
        let me = chat.anya.user.id();
        let notice = |chat: &Chat, id, now_ms| chat.journal.notice(&me, &id, now_ms).unwrap();
        let said = chat.emit(false, Some(games), message("привет"));
        let shown = notice(&chat, said, chat.now).unwrap();
        assert_eq!((shown.channel, shown.mentions_me), (games, false));
        assert_eq!(shown.message.text.as_deref(), Some("привет"));
        assert!(notice(&chat, said, chat.now + FRESH_MS).is_some());
        assert_eq!(notice(&chat, said, chat.now + FRESH_MS + 1), None);

        let own = chat.emit(true, Some(games), message("своё"));
        assert_eq!(notice(&chat, own, chat.now), None);
        let deleted = chat.emit(false, Some(games), message("ой"));
        chat.emit(false, Some(games), Body::MessageDelete { target: deleted });
        assert_eq!(notice(&chat, deleted, chat.now), None);
        let read = chat.emit(false, Some(games), message("вижу"));
        chat.journal.mark_read(&games).unwrap();
        assert_eq!(notice(&chat, read, chat.now), None);
        // There is no such channel, so there is nothing to open.
        let lost = chat.emit(false, Some(CHANNEL), message("ау"));
        assert_eq!(notice(&chat, lost, chat.now), None);
        assert_eq!(notice(&chat, games.0, NOW), None);
    }

    #[test]
    fn muted_channel_tells_only_about_mentions() {
        let mut chat = Chat::new();
        let games = games(&mut chat);
        let me = chat.anya.user.id();
        let notice = |chat: &Chat, id| chat.journal.notice(&me, &id, chat.now).unwrap();
        let is_muted = |chat: &Chat| chat.journal.channels().unwrap()[0].muted;
        assert!(!is_muted(&chat));
        chat.journal.mute(&games, true).unwrap();
        chat.journal.mute(&games, true).unwrap();
        assert!(is_muted(&chat));
        let said = chat.emit(false, Some(games), message("шум"));
        assert_eq!(notice(&chat, said), None);
        assert_eq!(unread_in(&chat, games), (1, 0));
        let called = chat.emit(false, Some(games), mention(me, "@Аня"));
        assert!(notice(&chat, called).unwrap().mentions_me);
        chat.journal.mute(&games, false).unwrap();
        assert!(!is_muted(&chat));
        assert!(notice(&chat, said).is_some());
    }

    #[test]
    fn names_after_the_sign_are_mentions() {
        let person = |n: u8, name: &str| Person {
            user: UserId([n; 32]),
            name: name.into(),
            avatar: None,
            look: None,
            role: Role::Member,
            suspended: false,
        };
        let people = [
            person(1, "Аня"),
            person(2, "Аня Б"),
            person(3, "Боря"),
            person(4, "боря"),
        ];
        for (text, expected) in [
            ("@Аня привет", vec![1]),
            ("привет, @аня!", vec![1]),
            ("@Аня Б, глянь", vec![2]),
            ("@Аня Батьковна", vec![1]),
            ("@Анята", vec![]),
            ("Аня", vec![]),
            ("pochta@Аня", vec![]),
            ("(@Боря) и @Аня, @Аня", vec![3, 4, 1]),
            ("@", vec![]),
            ("@@Боря", vec![3, 4]),
        ] {
            let expected: Vec<_> = expected.iter().map(|n| UserId([*n; 32])).collect();
            assert_eq!(mentioned(text, &people), expected, "{text}");
        }
    }

    #[test]
    fn names_are_found_where_they_stand() {
        let person = |n: u8, name: &str| Person {
            user: UserId([n; 32]),
            name: name.into(),
            avatar: None,
            look: None,
            role: Role::Member,
            suspended: false,
        };
        let people = [person(1, "Аня"), person(2, "Аня Б")];
        let found = |text: &str| -> Vec<_> {
            let found = names(text, &people).into_iter();
            found.map(|(at, _)| text[at].to_string()).collect()
        };
        assert_eq!(found("ну @АНЯ, и @Аня Б!"), ["@АНЯ", "@Аня Б"]);
        assert!(found("почта@Аня").is_empty());
    }

    /// Runs of text that overlap bring the window down on Windows.
    #[test]
    fn name_inside_another_name_is_not_called() {
        let person = |n: u8, name: &str| Person {
            user: UserId([n; 32]),
            name: name.into(),
            avatar: None,
            look: None,
            role: Role::Member,
            suspended: false,
        };
        let people = [person(1, "Аня"), person(2, "Боря @Аня"), person(3, "Боря")];
        let found = |text: &str| -> Vec<_> {
            let found = names(text, &people).into_iter();
            found
                .map(|(at, user)| (text[at].to_string(), user.0[0]))
                .collect()
        };
        assert_eq!(found("@Боря @Аня, привет"), [("@Боря @Аня".into(), 2)]);
        assert_eq!(
            found("@Боря, @Аня"),
            [("@Боря".into(), 3), ("@Аня".into(), 1)]
        );
    }

    #[test]
    fn new_messages_are_unread_until_read() {
        let mut chat = Chat::new();
        let games = games(&mut chat);
        let unread = |chat: &Chat, channel| unread_in(chat, channel).0;
        let body = |text: &str| Body::MessageCreate {
            text: text.into(),
            reply_to: None,
            mentions: vec![],
            attachments: vec![],
        };
        let first = chat.emit(false, Some(games), body("раз"));
        chat.emit(false, Some(games), body("два"));
        chat.emit(true, Some(games), body("своё"));
        assert_eq!(unread(&chat, games), 2);
        chat.emit(false, Some(games), Body::MessageDelete { target: first });
        assert_eq!(unread(&chat, games), 1, "a deleted message is not news");

        chat.journal.mark_read(&games).unwrap();
        assert_eq!(unread(&chat, games), 0);
        chat.emit(false, Some(games), body("три"));
        assert_eq!(unread(&chat, games), 1);
    }

    /// Borya wrote it without a connection, while the others went on talking.
    #[test]
    fn message_that_comes_late_is_unread() {
        let mut chat = Chat::new();
        let games = games(&mut chat);
        let body = Body::MessageCreate {
            text: "пишу из поезда".into(),
            reply_to: None,
            mentions: vec![],
            attachments: vec![],
        };
        let late = chat
            .borya
            .emit(chat.group, Some(games), body.clone(), chat.now + 1);
        chat.now += 1_000;
        chat.emit(true, Some(games), body);
        chat.journal.mark_read(&games).unwrap();
        chat.give(&[late]);
        assert_eq!(unread_in(&chat, games), (1, 0));
    }
}
