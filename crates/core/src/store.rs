//! The history on disk.

use std::path::Path;

use aravan_protocol::{
    BlobHash, ChannelId, DeviceId, EventId, GroupId, Head, Hlc, KINDS, OrderKey, ProtocolVersion,
    SeqRange, SignedEvent, UserId, VerifiedEvent, VersionVector, is_control_kind,
};
use rusqlite::{Connection, OptionalExtension, Row, params};

const SCHEMA_VERSION: i64 = 7;
/// The first one of protocol 3. In the older ones the decisions about people
/// lack something that is signed, so there is no way to turn them into new ones.
const OLDEST_VERSION: i64 = 5;
/// It has no place for photos, and the rest is the same.
const BEFORE_PHOTOS: i64 = 5;
/// It has no place for what the messages are about.
const BEFORE_MEANINGS: i64 = 6;

/// What a model on this computer said each message is about, for the search by
/// meaning. `message` is the rowid of the event, as in `words`. `to_measure` is
/// the queue: whoever is in it has no numbers yet, or the ones it had are about
/// a text that has been edited since.
///
/// These are numbers made out of the text, so they go the way the text goes:
/// out of a deleted message, out of a deleted channel. The name of the model is
/// in `meta`, and when it changes, all of this is counted again.
const MEANINGS: &str = "
    CREATE TABLE meanings (
        message INTEGER PRIMARY KEY,
        vector  BLOB NOT NULL
    ) STRICT;
    CREATE TABLE to_measure (message INTEGER PRIMARY KEY) STRICT;
    INSERT INTO to_measure (message) SELECT rowid FROM words;
";

/// The photos of the album with everything that was changed in them later.
/// `photo` is the rowid of the event. There is a row for each photo that was
/// not deleted, whatever its event is worth.
const PHOTOS: &str = "
    CREATE TABLE photos (
        photo   INTEGER PRIMARY KEY,
        channel BLOB NOT NULL,
        story   BLOB,
        hash    BLOB NOT NULL,
        preview BLOB,
        size    INTEGER NOT NULL,
        name    TEXT NOT NULL,
        mime    TEXT NOT NULL,
        wide    INTEGER,
        high    INTEGER,
        day     INTEGER,
        moment  INTEGER,
        seconds INTEGER
    ) STRICT;
    CREATE INDEX photos_channel ON photos (channel);
";

/// `raw` is the event without its body, which can be erased. `pos` sorts like
/// `(hlc, id)`, see [`pos`].
///
/// `reads` is how far the person has read a channel, on this computer only. `seen` is the
/// rowid of an event: rowids grow in the order of arrival, so a message that
/// was written long ago but came just now is still new. (`VACUUM` would
/// renumber them, do not run it.) `pictures` are avatars.
///
/// `voice` holds the settings of calls, and `volumes` how loud the person wants
/// to hear their friends.
///
/// `words` is the index for search. `mentions` says who is mentioned in which
/// message, `message` being its rowid. `attachments` are the files of messages,
/// and `files` is what this computer has to remember about them.
///
/// `events_arrived` ends with the rowid, like every index, and so has the
/// messages of a channel in the order of arrival.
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
        body    BLOB,
        UNIQUE (author, device, seq)
    ) STRICT;
    CREATE INDEX events_pos ON events (pos);
    CREATE INDEX events_messages ON events (channel, pos) WHERE kind = 'message.create';
    CREATE INDEX events_arrived ON events (channel) WHERE kind = 'message.create';
    CREATE INDEX events_rare ON events (kind, pos)
        WHERE kind <> 'message.create' AND target IS NULL;
    CREATE INDEX events_target ON events (target) WHERE target IS NOT NULL;
    CREATE TABLE meta (key TEXT PRIMARY KEY, value BLOB NOT NULL) STRICT;
    CREATE TABLE reads (channel BLOB PRIMARY KEY, seen INTEGER NOT NULL) STRICT;
    CREATE TABLE pictures (hash BLOB PRIMARY KEY, data BLOB NOT NULL) STRICT;
    CREATE TABLE voice (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
    CREATE TABLE volumes (user BLOB PRIMARY KEY, volume REAL NOT NULL) STRICT;
    CREATE TABLE muted (channel BLOB PRIMARY KEY) STRICT;
    CREATE TABLE mentions (
        user    BLOB NOT NULL,
        message INTEGER NOT NULL,
        PRIMARY KEY (user, message)
    ) STRICT, WITHOUT ROWID;
    CREATE INDEX mentions_message ON mentions (message);
    CREATE TABLE attachments (
        message INTEGER NOT NULL,
        place   INTEGER NOT NULL,
        hash    BLOB NOT NULL,
        preview BLOB,
        size    INTEGER NOT NULL,
        name    TEXT NOT NULL,
        PRIMARY KEY (message, place)
    ) STRICT, WITHOUT ROWID;
    CREATE TABLE files (
        hash   BLOB PRIMARY KEY,
        choice INTEGER NOT NULL,
        used   INTEGER NOT NULL,
        danger INTEGER NOT NULL
    ) STRICT;
    CREATE VIRTUAL TABLE words USING fts5 (
        text, columnsize = 0, tokenize = 'unicode61 remove_diacritics 0'
    );
    INSERT INTO words (words, rank) VALUES ('secure-delete', 1);
";

/// The beginning of a query for anything but messages and what is said about
/// them. It has an index of its own, which begins with the kind: of everything
/// but photos there is not much in the longest history.
pub(crate) const RARE: &str =
    "INDEXED BY events_rare WHERE kind <> 'message.create' AND target IS NULL";

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("the history was written by a newer version of ARAvan")]
    NewerSchema,
    #[error("the history was written by a version of ARAvan before protocol 3")]
    OlderFormat,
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
        // Zeros instead of a deleted text, or it would stay in the file.
        db.pragma_update(None, "secure_delete", "ON")?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        match version {
            0 => {
                let tx = db.transaction()?;
                tx.execute_batch(SCHEMA)?;
                tx.execute_batch(PHOTOS)?;
                tx.execute_batch(MEANINGS)?;
                tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
                tx.commit()?;
            }
            BEFORE_PHOTOS => {
                let tx = db.transaction()?;
                tx.execute_batch(PHOTOS)?;
                tx.execute_batch(MEANINGS)?;
                // There may be photos already that the old program did not
                // understand, so everything has to be looked at again.
                tx.execute("DELETE FROM meta WHERE key = 'judged_by'", [])?;
                tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
                tx.commit()?;
            }
            BEFORE_MEANINGS => {
                let tx = db.transaction()?;
                tx.execute_batch(MEANINGS)?;
                tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
                tx.commit()?;
            }
            1..OLDEST_VERSION => return Err(StoreError::OlderFormat),
            SCHEMA_VERSION => {}
            _ => return Err(StoreError::NewerSchema),
        }
        let store = Store { db };
        // The last run may have been cut short before it did this.
        store.forget()?;
        Ok(store)
    }

    /// Takes the text away from a message and its edits, or everything that was
    /// said about a photo, if it is deleted or its channel is. Returns the
    /// events that had it.
    pub fn erase_deleted(&mut self, message: &EventId) -> Result<Vec<EventId>, StoreError> {
        let is_deleted = "SELECT EXISTS (
                              SELECT 1 FROM events AS message
                              WHERE id = ?1 AND kind IN ('message.create', 'photo.add')
                              AND (EXISTS (
                                  SELECT 1 FROM events AS change
                                  WHERE change.target = ?1 AND change.status = ?2
                                  AND change.kind = CASE message.kind
                                      WHEN 'photo.add' THEN 'photo.delete'
                                      ELSE 'message.delete' END
                              ) OR EXISTS (
                                  SELECT 1 FROM events AS change INDEXED BY events_rare
                                  WHERE change.kind <> 'message.create' AND change.target IS NULL
                                  AND change.kind = 'channel.delete' AND change.status = ?2
                                  AND change.channel = message.channel
                              ))
                          )";
        let mut query = self.db.prepare_cached(is_deleted)?;
        let accepted = Stored::Accepted as i64;
        if !query.query_row(params![&message.0[..], accepted], |row| row.get(0))? {
            return Ok(vec![]);
        }
        let erase = "UPDATE events SET body = NULL WHERE body IS NOT NULL
                     AND (id = ?1 OR target = ?1 AND kind = 'message.edit') RETURNING id";
        let mut query = self.db.prepare_cached(erase)?;
        let erased = query.query_map([&message.0[..]], |row| row.get(0).map(EventId))?;
        Ok(erased.collect::<Result<_, _>>()?)
    }

    /// Takes away everything that was written in this channel. Returns the
    /// events that had something.
    pub fn erase_channel(&mut self, channel: &ChannelId) -> Result<Vec<EventId>, StoreError> {
        let messages = "channel = ?1 AND kind = 'message.create'";
        // Taking so many words out of the search one by one is slow, and writing
        // the rest of it anew gets rid of them as well.
        self.batch("INSERT INTO words (words, rank) VALUES ('secure-delete', 0)")?;
        for notes in [
            "words WHERE rowid",
            "mentions WHERE message",
            "attachments WHERE message",
            "meanings WHERE message",
            "to_measure WHERE message",
        ] {
            let forget =
                format!("DELETE FROM {notes} IN (SELECT rowid FROM events WHERE {messages})");
            self.db.execute(&forget, [&channel.0.0[..]])?;
        }
        let photos = "DELETE FROM photos WHERE channel = ?1";
        self.db.execute(photos, [&channel.0.0[..]])?;
        self.batch(
            "INSERT INTO words (words) VALUES ('optimize');
             INSERT INTO words (words, rank) VALUES ('secure-delete', 1)",
        )?;
        let mut erased = vec![];
        for texts in [
            format!("events SET body = NULL WHERE {messages}"),
            "events INDEXED BY events_target SET body = NULL
             WHERE target IS NOT NULL AND channel = ?1 AND kind = 'message.edit'"
                .into(),
            "events INDEXED BY events_rare SET body = NULL
             WHERE kind <> 'message.create' AND target IS NULL AND kind = 'photo.add'
             AND channel = ?1"
                .into(),
        ] {
            let erase = format!("UPDATE {texts} AND body IS NOT NULL RETURNING id");
            let mut query = self.db.prepare(&erase)?;
            let found = query.query_map([&channel.0.0[..]], |row| row.get(0).map(EventId))?;
            for id in found {
                erased.push(id?);
            }
        }
        Ok(erased)
    }

    /// Channels with a deletion that counts.
    pub fn deleted_channels(&self) -> Result<Vec<ChannelId>, StoreError> {
        let rest = format!("{RARE} AND kind = 'channel.delete' AND status = ?1");
        let deletions = self.select(&rest, [Stored::Accepted as i64])?.into_iter();
        Ok(deletions
            .filter_map(|(event, _)| event.content.channel)
            .collect())
    }

    /// What was erased is still in the journal of SQLite. This empties it.
    pub fn forget(&self) -> Result<(), StoreError> {
        let sql = "PRAGMA wal_checkpoint(TRUNCATE)";
        Ok(self.db.query_row(sql, [], |_| Ok(()))?)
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
        let SignedEvent {
            device,
            sig,
            content: signed,
            body,
        } = &event.raw;
        let raw = SignedEvent {
            device: *device,
            sig: *sig,
            content: signed.clone(),
            body: None,
        };
        let sql = "INSERT INTO events
                   (id, author, device, seq, pos, kind, channel, target, status, raw, body)
                   VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                   ON CONFLICT (id) DO NOTHING";
        let inserted = self.db.prepare_cached(sql)?.execute(params![
            &event.id.0[..],
            &content.author.0[..],
            &content.device.0[..],
            seq,
            pos(&event.order_key()),
            content.kind,
            content.channel.map(|c| c.0.0),
            content.target.map(|id| id.0),
            status as i64,
            raw.to_bytes(),
            body,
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
        let kinds = KINDS.iter().filter(|kind| is_control_kind(kind));
        let kinds: Vec<_> = kinds.map(|kind| format!("'{kind}'")).collect();
        let kinds = kinds.join(", ");
        let rest = format!("{RARE} AND kind IN ({kinds}) ORDER BY pos");
        let found = self.select(&rest, [])?;
        Ok(found.into_iter().map(|(event, _)| event).collect())
    }

    /// Every event in the order of the protocol, one at a time.
    pub fn for_each(&self, mut f: impl FnMut(VerifiedEvent, Stored)) -> Result<(), StoreError> {
        let mut query = self
            .db
            .prepare_cached("SELECT raw, body, status FROM events ORDER BY pos")?;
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
        let sql = "SELECT raw, body, status FROM events WHERE author = ?1";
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
            "SELECT author, device, seq, id, pos FROM events WHERE author = ?1 AND device < ?2
             ORDER BY device DESC, seq DESC LIMIT 1",
        )?;
        let mut author_before = self.db.prepare_cached(
            "SELECT author, device, seq, id, pos FROM events WHERE author < ?1
             ORDER BY author DESC, device DESC, seq DESC LIMIT 1",
        )?;
        let read = |row: &Row<'_>| {
            let head = Head {
                seq: row.get::<_, i64>(2)?.unsigned_abs(),
                id: EventId(row.get(3)?),
                hlc: time_of(&row.get::<_, [u8; 44]>(4)?),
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

    pub(crate) fn select(
        &self,
        rest: &str,
        params: impl rusqlite::Params,
    ) -> Result<Vec<(VerifiedEvent, Stored)>, StoreError> {
        let sql = format!("SELECT raw, body, status FROM events {rest}");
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

/// The other way round from [`pos`].
pub(crate) fn key_of(pos: &[u8; 44]) -> OrderKey {
    let id = pos.last_chunk().expect("32 bytes");
    (time_of(pos), EventId(*id))
}

fn time_of(pos: &[u8; 44]) -> Hlc {
    let (ms, rest) = pos.split_first_chunk().expect("44 bytes");
    let (c, _) = rest.split_first_chunk().expect("36 bytes");
    Hlc {
        ms: u64::from_be_bytes(*ms),
        c: u32::from_be_bytes(*c),
    }
}

pub(crate) fn clamp(x: u64) -> i64 {
    i64::try_from(x).unwrap_or(i64::MAX)
}

fn read(row: &Row<'_>) -> Result<(VerifiedEvent, Stored), StoreError> {
    let raw = row.get_ref(0)?.as_blob().map_err(|_| StoreError::Damaged)?;
    let mut event = SignedEvent::from_bytes(raw).map_err(|_| StoreError::Damaged)?;
    event.body = row.get(1)?;
    let event = event.trusted().map_err(|_| StoreError::Damaged)?;
    Ok((event, stored(row.get(2)?)?))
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

    /// The program may be closed between the two steps of forgetting.
    #[test]
    fn erased_text_leaves_the_journal_at_the_next_start() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.db");
        let (group, _, mut borya, _) = two_member_group();
        let said = borya.emit(group, CHANNEL, message("пароль"), 4_000);
        let body = Body::MessageDelete { target: said.id };
        let deleted = borya.emit(group, CHANNEL, body, 5_000);
        let mut store = Store::open(&path).unwrap();
        store.insert(&said, Stored::Accepted).unwrap();
        assert_eq!(store.erase_deleted(&said.id).unwrap(), []);
        store.insert(&deleted, Stored::Accepted).unwrap();
        assert_eq!(store.erase_deleted(&said.id).unwrap(), [said.id]);
        let journal = || std::fs::read(dir.path().join("history.db-wal")).unwrap();
        assert!(!journal().is_empty());
        let _next = Store::open(&path).unwrap();
        assert!(journal().is_empty());
    }

    #[test]
    fn database_of_another_version_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.db");
        drop(Store::open(&path).unwrap());
        let refusal = |version: i64| {
            let db = Connection::open(&path).unwrap();
            db.pragma_update(None, "user_version", version).unwrap();
            drop(db);
            Store::open(&path).err()
        };
        assert!(refusal(SCHEMA_VERSION).is_none());
        assert!(matches!(refusal(99), Some(StoreError::NewerSchema)));
        assert!(matches!(refusal(-1), Some(StoreError::NewerSchema)));
        for old in 1..OLDEST_VERSION {
            assert!(matches!(refusal(old), Some(StoreError::OlderFormat)));
        }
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
