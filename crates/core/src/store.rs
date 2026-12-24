//! The history on disk.

use std::path::Path;

use aravan_protocol::{
    BlobHash, Body, ChannelId, DeviceId, EventId, GroupId, Head, Hlc, OrderKey, ProtocolVersion,
    SeqRange, SignedEvent, UserId, VerifiedEvent, VersionVector,
};
use rusqlite::{Connection, OptionalExtension, Row, params};

const SCHEMA_VERSION: i64 = 3;

/// `pos` sorts like `(hlc, id)`, see [`pos`]. `target` is the message that an
/// edit, a deletion or a reaction is about.
const SCHEMA: &str = "
    CREATE TABLE events (
        id      BLOB PRIMARY KEY,
        author  BLOB NOT NULL,
        device  BLOB NOT NULL,
        seq     INTEGER NOT NULL,
        pos     BLOB NOT NULL,
        kind    TEXT NOT NULL,
        channel BLOB,
        target  BLOB,
        status  INTEGER NOT NULL,
        raw     BLOB NOT NULL,
        UNIQUE (author, device, seq)
    ) STRICT;
    CREATE INDEX events_pos ON events (pos);
    CREATE INDEX events_channel ON events (channel, pos);
    CREATE INDEX events_target ON events (target);
    CREATE TABLE meta (key TEXT PRIMARY KEY, value BLOB NOT NULL) STRICT;
";

/// `reads` is how far the person has read a channel, on this computer only. `seen` is the
/// rowid of an event: rowids grow in the order of arrival, so a message that
/// was written long ago but came just now is still new. (`VACUUM` would
/// renumber them, do not run it.) `pictures` are avatars.
const SCHEMA_2: &str = "
    CREATE TABLE reads (channel BLOB PRIMARY KEY, seen INTEGER NOT NULL) STRICT;
    CREATE TABLE pictures (hash BLOB PRIMARY KEY, data BLOB NOT NULL) STRICT;
";

/// The beginning of a query for anything but messages and what is said about
/// them. There is not much of it in the longest history, and it has an index
/// of its own.
pub(crate) const RARE: &str =
    "INDEXED BY events_rare WHERE kind <> 'message.create' AND target IS NULL";

/// `events_arrived` ends with the rowid, like every index, and so has the
/// messages of a channel in the order of arrival.
const SCHEMA_3: &str = "
    DROP INDEX events_channel;
    DROP INDEX events_target;
    CREATE INDEX events_messages ON events (channel, pos) WHERE kind = 'message.create';
    CREATE INDEX events_arrived ON events (channel) WHERE kind = 'message.create';
    CREATE INDEX events_rare ON events (kind, pos)
        WHERE kind <> 'message.create' AND target IS NULL;
    CREATE INDEX events_target ON events (target) WHERE target IS NOT NULL;
";

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("the history was written by a newer version of ARAvan")]
    NewerSchema,
    #[error("another event of this device already has this number")]
    NumberTaken,
    #[error("the history file is damaged")]
    Damaged,
    #[error("cannot use the history file: {0}")]
    Sqlite(#[from] rusqlite::Error),
}

/// The device that keeps a log and the last event in it.
type Log = ((UserId, DeviceId), Head);

/// What we think of a stored event. It can change when an older control event
/// arrives, so events are kept whatever it is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stored {
    Accepted,
    /// From a newer version, not shown.
    Hidden,
    /// About an event that has not arrived.
    Waiting,
    Rejected,
}

pub struct Store {
    pub(crate) db: Connection,
}

impl Store {
    pub fn open(path: &Path) -> Result<Store, StoreError> {
        Store::prepare(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Store, StoreError> {
        Store::prepare(Connection::open_in_memory()?)
    }

    fn prepare(mut db: Connection) -> Result<Store, StoreError> {
        // FULL: a power loss must not take back an event that was already
        // sent, or its number would be used again.
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "FULL")?;
        // macOS: also flush the cache of the drive itself.
        db.pragma_update(None, "fullfsync", "ON")?;
        db.pragma_update(None, "checkpoint_fullfsync", "ON")?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if !(0..=SCHEMA_VERSION).contains(&version) {
            return Err(StoreError::NewerSchema);
        }
        if version < SCHEMA_VERSION {
            let tx = db.transaction()?;
            if version < 1 {
                tx.execute_batch(SCHEMA)?;
            }
            if version < 2 {
                tx.execute_batch(SCHEMA_2)?;
            }
            tx.execute_batch(SCHEMA_3)?;
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            tx.commit()?;
        }
        Ok(Store { db })
    }

    pub fn is_empty(&self) -> Result<bool, StoreError> {
        let sql = "SELECT NOT EXISTS (SELECT 1 FROM events)";
        Ok(self.db.query_row(sql, [], |row| row.get(0))?)
    }

    pub fn set_group(&mut self, group: GroupId) -> Result<(), StoreError> {
        let sql = "INSERT INTO meta (key, value) VALUES ('group', ?1)
                   ON CONFLICT (key) DO UPDATE SET value = ?1";
        self.db.execute(sql, [&group.0[..]])?;
        Ok(())
    }

    pub fn group(&self) -> Result<Option<GroupId>, StoreError> {
        let sql = "SELECT value FROM meta WHERE key = 'group'";
        let value = self.db.query_row(sql, [], |row| row.get(0)).optional()?;
        Ok(value.map(GroupId))
    }

    /// The version of the rules that the statuses come from.
    pub fn judged_by(&self) -> Result<Option<ProtocolVersion>, StoreError> {
        let sql = "SELECT value FROM meta WHERE key = 'judged_by'";
        let value: Option<[u8; 4]> = self.db.query_row(sql, [], |row| row.get(0)).optional()?;
        Ok(value.map(|[a, b, c, d]| ProtocolVersion {
            major: u16::from_be_bytes([a, b]),
            minor: u16::from_be_bytes([c, d]),
        }))
    }

    pub fn set_judged_by(&mut self, version: ProtocolVersion) -> Result<(), StoreError> {
        let [a, b] = version.major.to_be_bytes();
        let [c, d] = version.minor.to_be_bytes();
        let sql = "INSERT INTO meta (key, value) VALUES ('judged_by', ?1)
                   ON CONFLICT (key) DO UPDATE SET value = ?1";
        self.db.execute(sql, [[a, b, c, d]])?;
        Ok(())
    }

    /// Does nothing if the event is already there.
    pub fn insert(&mut self, event: &VerifiedEvent, status: Stored) -> Result<(), StoreError> {
        let content = &event.content;
        let seq = i64::try_from(content.seq).map_err(|_| StoreError::Damaged)?;
        let target = match event.body() {
            Ok(
                Body::MessageEdit { target, .. }
                | Body::MessageDelete { target }
                | Body::ReactionAdd { target, .. }
                | Body::ReactionRemove { target, .. },
            ) => Some(target.0),
            _ => None,
        };
        let sql = "INSERT INTO events
                   (id, author, device, seq, pos, kind, channel, target, status, raw)
                   VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                   ON CONFLICT (id) DO NOTHING";
        let inserted = self.db.prepare_cached(sql)?.execute(params![
            &event.id.0[..],
            &content.author.0[..],
            &content.device.0[..],
            seq,
            pos(&event.order_key()),
            content.kind,
            content.channel.map(|c| c.0.0),
            target,
            status as i64,
            event.raw.to_bytes(),
        ]);
        match inserted {
            Ok(_) => Ok(()),
            Err(rusqlite::Error::SqliteFailure(e, _))
                if e.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                Err(StoreError::NumberTaken)
            }
            Err(e) => Err(e.into()),
        }
    }

    /// Everything `f` writes gets to the disk together or not at all. May be
    /// nested.
    pub fn atomically<T, E: From<StoreError>>(
        &mut self,
        f: impl FnOnce(&mut Store) -> Result<T, E>,
    ) -> Result<T, E> {
        self.batch("SAVEPOINT step")?;
        let result = f(self);
        self.batch(match &result {
            Ok(_) => "RELEASE step",
            Err(_) => "ROLLBACK TO step; RELEASE step",
        })?;
        result
    }

    /// Starts a step that [`commit`](Store::commit) ends. If the step fails,
    /// dropping the store takes everything back.
    pub(crate) fn begin(&mut self) -> Result<(), StoreError> {
        self.batch("SAVEPOINT step")
    }

    pub(crate) fn commit(&mut self) -> Result<(), StoreError> {
        self.batch("RELEASE step")
    }

    fn batch(&self, sql: &str) -> Result<(), StoreError> {
        Ok(self.db.execute_batch(sql)?)
    }

    /// All or none of them.
    pub fn set_statuses(&mut self, changes: &[(EventId, Stored)]) -> Result<(), StoreError> {
        self.atomically(|store| {
            let sql = "UPDATE events SET status = ?2 WHERE id = ?1";
            let mut update = store.db.prepare_cached(sql)?;
            for (id, status) in changes {
                update.execute(params![&id.0[..], *status as i64])?;
            }
            Ok(())
        })
    }

    pub fn status(&self, id: &EventId) -> Result<Option<Stored>, StoreError> {
        let sql = "SELECT status FROM events WHERE id = ?1";
        let mut query = self.db.prepare_cached(sql)?;
        let status = query.query_row([&id.0[..]], |row| row.get(0)).optional()?;
        status.map(stored).transpose()
    }

    pub fn event(&self, id: &EventId) -> Result<Option<(VerifiedEvent, Stored)>, StoreError> {
        let mut found = self.select("WHERE id = ?1", params![&id.0[..]])?;
        Ok(found.pop())
    }

    /// The last event of a device, whoever its owner is.
    pub fn last_own(&self, device: &DeviceId) -> Result<Option<VerifiedEvent>, StoreError> {
        let logs = self.logs()?.into_iter();
        let own = logs.filter(|((_, other), _)| other == device);
        let Some((_, last)) = own.max_by_key(|(_, head)| head.seq) else {
            return Ok(None);
        };
        Ok(self.event(&last.id)?.map(|(event, _)| event))
    }

    /// Ids of the events in the ranges, in the order of the protocol: whoever
    /// receives them in this order knows every author before their events.
    pub fn ids_in(&self, ranges: &[SeqRange]) -> Result<Vec<EventId>, StoreError> {
        let sql = "SELECT pos, id FROM events
                   WHERE author = ?1 AND device = ?2 AND seq BETWEEN ?3 AND ?4";
        let mut query = self.db.prepare_cached(sql)?;
        let mut found: Vec<(Vec<u8>, EventId)> = vec![];
        for range in ranges {
            let rows = query.query_map(
                params![
                    &range.author.0[..],
                    &range.device.0[..],
                    clamp(range.from),
                    clamp(range.to),
                ],
                |row| Ok((row.get(0)?, EventId(row.get(1)?))),
            )?;
            for row in rows {
                found.push(row?);
            }
        }
        found.sort_unstable();
        Ok(found.into_iter().map(|(_, id)| id).collect())
    }

    /// Edits, deletions and reactions that wait for this event.
    pub fn waiting_for(&self, target: &EventId) -> Result<Vec<VerifiedEvent>, StoreError> {
        let rest = "WHERE target = ?1 AND status = ?2";
        let found = self.select(rest, params![&target.0[..], Stored::Waiting as i64])?;
        Ok(found.into_iter().map(|(event, _)| event).collect())
    }

    /// The last event that is not later than this time.
    pub fn latest_until(&self, ms: u64) -> Result<Option<VerifiedEvent>, StoreError> {
        let end = pos(&(Hlc { ms, c: u32::MAX }, EventId([0xFF; 32])));
        let rest = "WHERE pos <= ?1 ORDER BY pos DESC LIMIT 1";
        let mut found = self.select(rest, params![end])?;
        Ok(found.pop().map(|(event, _)| event))
    }

    /// The events that decide who is in the group, in the order of the protocol.
    pub fn control_events(&self) -> Result<Vec<VerifiedEvent>, StoreError> {
        let rest = format!(
            "{RARE} AND (kind GLOB 'group.*' OR kind GLOB 'device.*' OR kind GLOB 'member.*')
             ORDER BY pos"
        );
        let found = self.select(&rest, [])?;
        Ok(found.into_iter().map(|(event, _)| event).collect())
    }

    /// Every event in the order of the protocol, one at a time.
    pub fn for_each(&self, mut f: impl FnMut(VerifiedEvent, Stored)) -> Result<(), StoreError> {
        let mut query = self
            .db
            .prepare_cached("SELECT raw, status FROM events ORDER BY pos")?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let (event, status) = read(row)?;
            f(event, status);
        }
        Ok(())
    }

    /// Every event of one person, one at a time.
    pub fn for_each_of<E: From<StoreError>>(
        &self,
        author: &UserId,
        mut f: impl FnMut(VerifiedEvent, Stored) -> Result<(), E>,
    ) -> Result<(), E> {
        let sql = "SELECT raw, status FROM events WHERE author = ?1";
        let mut query = self.db.prepare_cached(sql).map_err(StoreError::from)?;
        let mut rows = query.query([&author.0[..]]).map_err(StoreError::from)?;
        while let Some(row) = rows.next().map_err(StoreError::from)? {
            let (event, status) = read(row)?;
            f(event, status)?;
        }
        Ok(())
    }

    /// The last event of every device.
    pub fn heads(&self) -> Result<VersionVector, StoreError> {
        Ok(VersionVector::from_heads(self.logs()?))
    }

    /// Goes from the end of one log to the end of the one before it, without
    /// reading what is in them.
    fn logs(&self) -> Result<Vec<Log>, StoreError> {
        // Two queries, because SQLite does not jump over a log if it is asked
        // for `(author, device) < (?1, ?2)`.
        let mut same_author = self.db.prepare_cached(
            "SELECT author, device, seq, id FROM events WHERE author = ?1 AND device < ?2
             ORDER BY device DESC, seq DESC LIMIT 1",
        )?;
        let mut author_before = self.db.prepare_cached(
            "SELECT author, device, seq, id FROM events WHERE author < ?1
             ORDER BY author DESC, device DESC, seq DESC LIMIT 1",
        )?;
        let read = |row: &Row<'_>| {
            let head = Head {
                seq: row.get::<_, i64>(2)?.unsigned_abs(),
                id: EventId(row.get(3)?),
            };
            Ok(((UserId(row.get(0)?), DeviceId(row.get(1)?)), head))
        };
        let mut logs = vec![];
        // Longer than any author, so it comes after all of them.
        let mut next = author_before.query_row([[0xFF; 33]], read).optional()?;
        while let Some(log) = next {
            logs.push(log);
            let (author, device) = (&log.0.0.0[..], &log.0.1.0[..]);
            next = same_author.query_row([author, device], read).optional()?;
            if next.is_none() {
                next = author_before.query_row([author], read).optional()?;
            }
        }
        Ok(logs)
    }

    pub fn picture(&self, hash: &BlobHash) -> Result<Option<Vec<u8>>, StoreError> {
        let sql = "SELECT data FROM pictures WHERE hash = ?1";
        let mut query = self.db.prepare_cached(sql)?;
        Ok(query
            .query_row([&hash.0[..]], |row| row.get(0))
            .optional()?)
    }

    pub fn has_picture(&self, hash: &BlobHash) -> Result<bool, StoreError> {
        let sql = "SELECT EXISTS (SELECT 1 FROM pictures WHERE hash = ?1)";
        let mut query = self.db.prepare_cached(sql)?;
        Ok(query.query_row([&hash.0[..]], |row| row.get(0))?)
    }

    pub fn keep_picture(&self, hash: &BlobHash, data: &[u8]) -> Result<(), StoreError> {
        let sql = "INSERT OR IGNORE INTO pictures (hash, data) VALUES (?1, ?2)";
        self.db.execute(sql, params![&hash.0[..], data])?;
        Ok(())
    }

    /// Deletes all pictures except these.
    pub fn keep_only(&self, needed: &[BlobHash]) -> Result<(), StoreError> {
        let mut query = self.db.prepare("SELECT hash FROM pictures")?;
        let stored = query.query_map([], |row| row.get(0))?;
        for hash in stored.collect::<Result<Vec<[u8; 32]>, _>>()? {
            if !needed.contains(&BlobHash(hash)) {
                let sql = "DELETE FROM pictures WHERE hash = ?1";
                self.db.execute(sql, [&hash[..]])?;
            }
        }
        Ok(())
    }

    /// Messages of others that came to a channel after it was read, or after it
    /// was created if nobody has opened it.
    pub fn unread(&self, channel: &ChannelId, me: &UserId) -> Result<usize, StoreError> {
        let mark = "SELECT COALESCE((SELECT seen FROM reads WHERE channel = ?1),
                                    (SELECT rowid FROM events WHERE id = ?1), 0)";
        let channel = &channel.0.0[..];
        let mut query = self.db.prepare_cached(mark)?;
        let seen: i64 = query.query_row([channel], |row| row.get(0))?;
        let count = "SELECT COUNT(*) FROM events AS message
                     WHERE channel = ?2 AND rowid > ?1 AND kind = 'message.create'
                     AND status = ?3 AND author <> ?4 AND NOT EXISTS (
                         SELECT 1 FROM events AS change WHERE change.target = message.id
                         AND change.kind = 'message.delete' AND change.status = ?3
                     )";
        let accepted = Stored::Accepted as i64;
        let mut query = self.db.prepare_cached(count)?;
        let count: i64 = query.query_row(params![seen, channel, accepted, &me.0[..]], |row| {
            row.get(0)
        })?;
        Ok(usize::try_from(count).unwrap_or(usize::MAX))
    }

    /// Every message that is in the channel now has been seen.
    pub fn mark_read(&self, channel: &ChannelId) -> Result<(), StoreError> {
        let sql = "INSERT INTO reads (channel, seen)
                   SELECT channel, rowid FROM events
                   WHERE channel = ?1 AND kind = 'message.create'
                   ORDER BY rowid DESC LIMIT 1
                   ON CONFLICT (channel) DO UPDATE SET seen = excluded.seen";
        self.db.prepare_cached(sql)?.execute([&channel.0.0[..]])?;
        Ok(())
    }

    pub(crate) fn select(
        &self,
        rest: &str,
        params: impl rusqlite::Params,
    ) -> Result<Vec<(VerifiedEvent, Stored)>, StoreError> {
        let sql = format!("SELECT raw, status FROM events {rest}");
        let mut query = self.db.prepare_cached(&sql)?;
        let mut rows = query.query(params)?;
        let mut found = vec![];
        while let Some(row) = rows.next()? {
            found.push(read(row)?);
        }
        Ok(found)
    }
}

/// Bytes that sort like the order of events: time, counter, id.
pub(crate) fn pos((hlc, id): &OrderKey) -> Vec<u8> {
    [&hlc.ms.to_be_bytes()[..], &hlc.c.to_be_bytes(), &id.0].concat()
}

fn clamp(x: u64) -> i64 {
    i64::try_from(x).unwrap_or(i64::MAX)
}

fn read(row: &Row<'_>) -> Result<(VerifiedEvent, Stored), StoreError> {
    let raw: Vec<u8> = row.get(0)?;
    let event = SignedEvent::from_bytes(&raw).and_then(SignedEvent::trusted);
    Ok((
        event.map_err(|_| StoreError::Damaged)?,
        stored(row.get(1)?)?,
    ))
}

fn stored(status: i64) -> Result<Stored, StoreError> {
    Ok(match status {
        0 => Stored::Accepted,
        1 => Stored::Hidden,
        2 => Stored::Waiting,
        3 => Stored::Rejected,
        _ => return Err(StoreError::Damaged),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use aravan_protocol::testkit::{Actor, two_member_group};
    use aravan_protocol::{Body, ChannelId, EventId, Hlc};

    const CHANNEL: Option<ChannelId> = Some(ChannelId(EventId([7; 32])));

    fn message(text: &str) -> Body {
        Body::MessageCreate {
            text: text.into(),
            reply_to: None,
            mentions: vec![],
            attachments: vec![],
        }
    }

    fn all(store: &Store) -> Vec<(EventId, Stored)> {
        let mut found = vec![];
        store
            .for_each(|event, status| found.push((event.id, status)))
            .unwrap();
        found
    }

    #[test]
    fn events_survive_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.db");
        let (group, _, mut borya, mut events) = two_member_group();
        events.push(borya.emit(group, CHANNEL, message("привет"), 4_000));
        let mut store = Store::open(&path).unwrap();
        assert_eq!(store.group().unwrap(), None);
        store.set_group(group).unwrap();
        for event in &events {
            store.insert(event, Stored::Accepted).unwrap();
        }
        store
            .set_statuses(&[(events[3].id, Stored::Rejected)])
            .unwrap();
        drop(store);

        let store = Store::open(&path).unwrap();
        assert_eq!(store.group().unwrap(), Some(group));
        for event in &events[..3] {
            let found = store.event(&event.id).unwrap();
            assert_eq!(found, Some((event.clone(), Stored::Accepted)));
        }
        let (last, status) = store.event(&events[3].id).unwrap().unwrap();
        assert_eq!((last, status), (events[3].clone(), Stored::Rejected));
        assert_eq!(store.event(&EventId([0; 32])).unwrap(), None);
        assert_eq!(store.control_events().unwrap(), events[..3]);
        let own = store.last_own(&borya.device.id()).unwrap();
        assert_eq!(own, Some(events[3].clone()));
    }

    #[test]
    fn same_event_twice_is_stored_once() {
        let (_, _, _, events) = two_member_group();
        let mut store = Store::open_in_memory().unwrap();
        store.insert(&events[0], Stored::Accepted).unwrap();
        store.insert(&events[0], Stored::Rejected).unwrap();
        assert_eq!(all(&store), [(events[0].id, Stored::Accepted)]);
    }

    #[test]
    fn second_event_with_the_same_number_is_refused() {
        let (group, _, mut borya, _) = two_member_group();
        let saved = borya.head;
        let first = borya.emit(group, CHANNEL, message("раз"), 4_000);
        borya.head = saved;
        let second = borya.emit(group, CHANNEL, message("два"), 5_000);
        let mut store = Store::open_in_memory().unwrap();
        store.insert(&first, Stored::Accepted).unwrap();
        let refused = store.insert(&second, Stored::Accepted);
        assert!(matches!(refused, Err(StoreError::NumberTaken)));
        assert_eq!(all(&store).len(), 1);
    }

    #[test]
    fn ranges_come_in_the_order_of_the_protocol() {
        let (group, mut anya, mut borya, _) = two_member_group();
        let mut store = Store::open_in_memory().unwrap();
        let mut events = vec![];
        for i in 0..3 {
            events.push(anya.emit(group, CHANNEL, message("а"), 4_000 + i * 10));
            events.push(borya.emit(group, CHANNEL, message("б"), 4_005 + i * 10));
        }
        for event in events.iter().rev() {
            store.insert(event, Stored::Accepted).unwrap();
        }
        let range = |actor: &Actor, from, to| aravan_protocol::SeqRange {
            author: actor.user.id(),
            device: actor.device.id(),
            from,
            to,
        };
        let expected: Vec<_> = events.iter().map(|e| e.id).collect();
        let all = [range(&borya, 1, u64::MAX), range(&anya, 1, u64::MAX)];
        assert_eq!(store.ids_in(&all).unwrap(), expected);
        // Borya has written numbers 2, 3 and 4.
        let some = store.ids_in(&[range(&borya, 3, 4)]).unwrap();
        assert_eq!(some, [expected[3], expected[5]]);
        assert!(store.ids_in(&[range(&borya, 5, 9)]).unwrap().is_empty());
    }

    #[test]
    fn failed_step_leaves_nothing() {
        let (_, _, _, events) = two_member_group();
        let mut store = Store::open_in_memory().unwrap();
        let result: Result<(), StoreError> = store.atomically(|store| {
            store.insert(&events[0], Stored::Accepted)?;
            store.set_statuses(&[(events[0].id, Stored::Hidden)])?;
            Err(StoreError::Damaged)
        });
        assert!(result.is_err());
        assert!(all(&store).is_empty());
        store.insert(&events[0], Stored::Accepted).unwrap();
        assert_eq!(all(&store).len(), 1);
    }

    /// The author chooses the time, so the largest one must not break anything.
    #[test]
    fn events_come_in_the_order_of_the_protocol() {
        let (group, _, mut borya, _) = two_member_group();
        let mut store = Store::open_in_memory().unwrap();
        let times = [(u64::MAX, u32::MAX), (0, 0), (5, 1), (5, 0), (1 << 63, 0)];
        let mut events: Vec<_> = times
            .iter()
            .map(|&(ms, c)| borya.emit_at(group, CHANNEL, message("м"), Hlc { ms, c }))
            .collect();
        for event in &events {
            store.insert(event, Stored::Waiting).unwrap();
        }
        events.sort_by_key(|e| e.order_key());
        let expected: Vec<_> = events.iter().map(|e| (e.id, Stored::Waiting)).collect();
        assert_eq!(all(&store), expected);
    }

    #[test]
    fn heads_match_the_last_events() {
        let (_, anya, borya, events) = two_member_group();
        let mut store = Store::open_in_memory().unwrap();
        assert_eq!(store.heads().unwrap(), Default::default());
        for event in &events {
            store.insert(event, Stored::Accepted).unwrap();
        }
        let heads = store.heads().unwrap();
        for actor in [&anya, &borya] {
            let head = heads.head(&actor.user.id(), &actor.device.id());
            assert_eq!(head, actor.head);
        }
    }

    #[test]
    fn old_database_is_upgraded() {
        for version in 1..SCHEMA_VERSION {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("history.db");
            let db = Connection::open(&path).unwrap();
            db.execute_batch(SCHEMA).unwrap();
            if version > 1 {
                db.execute_batch(SCHEMA_2).unwrap();
            }
            db.pragma_update(None, "user_version", version).unwrap();
            let (group, _, _, events) = two_member_group();
            let mut store = Store { db };
            store.set_group(group).unwrap();
            store.insert(&events[0], Stored::Accepted).unwrap();
            drop(store);

            let store = Store::open(&path).unwrap();
            assert_eq!(store.group().unwrap(), Some(group));
            assert_eq!(all(&store), [(events[0].id, Stored::Accepted)]);
            assert_eq!(store.control_events().unwrap(), events[..1]);
            store.batch("SELECT * FROM reads").unwrap();
            drop(store);
            assert!(Store::open(&path).is_ok());
        }
    }

    #[test]
    fn newer_schema_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.db");
        drop(Store::open(&path).unwrap());
        let db = rusqlite::Connection::open(&path).unwrap();
        db.pragma_update(None, "user_version", 99).unwrap();
        drop(db);
        assert!(matches!(Store::open(&path), Err(StoreError::NewerSchema)));
    }

    #[test]
    fn file_that_is_not_a_database_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.db");
        std::fs::write(&path, "not a database, just some text".repeat(100)).unwrap();
        assert!(Store::open(&path).is_err());
    }

    /// An event has to be on the disk itself before anyone sees it.
    #[test]
    fn database_uses_full_sync() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("history.db")).unwrap();
        let pragma = |name: &str| -> String {
            let sql = format!("SELECT CAST({name} AS TEXT) FROM pragma_{name}");
            store.db.query_row(&sql, [], |row| row.get(0)).unwrap()
        };
        assert_eq!(pragma("synchronous"), "2");
        assert_eq!(pragma("journal_mode"), "wal");
        // Without it macOS leaves the data in the cache of the drive.
        assert_eq!(pragma("fullfsync"), "1");
    }
}
