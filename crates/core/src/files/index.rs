//! What the history says about files.

use std::collections::HashSet;

use aravan_protocol::{Attachment, BlobHash, Body};
use rusqlite::{OptionalExtension, Row, params};

use super::plan::{Candidate, Choice, plan};
use super::preview::MAX_PREVIEW_BYTES;
use super::{Attached, Danger, clean_name, danger_of_name};
use crate::journal::{Journal, JournalError};
use crate::store::{RARE, Store, StoreError, Stored, clamp};
use crate::view::clean_line;

/// Larger files come only when they are asked for.
pub const MAX_AUTOMATIC: u64 = 25 * 1024 * 1024;

const HOUR_MS: u64 = 60 * 60 * 1000;

/// How much place ARAvan takes until the person decides otherwise.
pub const DEFAULT_LIMIT: u64 = 10 * 1024 * 1024 * 1024;

/// A file that this computer should have.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Wanted {
    pub hash: BlobHash,
    /// For a preview, the most that it may take.
    pub size: u64,
}

/// What this computer remembers about a file. The others do not know it.
#[derive(Clone, Copy, Default)]
struct Note {
    choice: Choice,
    used_ms: u64,
    danger: Option<Danger>,
}

impl Store {
    /// Writes down the files of a message, instead of those it had before.
    /// Returns whether it has or had any.
    pub(crate) fn keep_attached(&self, row: i64, files: &[Attached]) -> Result<bool, StoreError> {
        let forget = "DELETE FROM attachments WHERE message = ?1";
        let had = self.db.prepare_cached(forget)?.execute([row])? > 0;
        for (place, file) in (0i64..).zip(files) {
            let keep = "INSERT INTO attachments (message, place, hash, preview, size, name)
                        VALUES (?1, ?2, ?3, ?4, ?5, ?6)";
            self.db.prepare_cached(keep)?.execute(params![
                row,
                place,
                &file.hash.0[..],
                file.preview.map(|hash| hash.0),
                clamp(file.size),
                file.name
            ])?;
        }
        Ok(had || !files.is_empty())
    }

    fn note(&self, hash: &BlobHash) -> Result<Note, StoreError> {
        let sql = "SELECT choice, used, danger FROM files WHERE hash = ?1";
        let mut query = self.db.prepare_cached(sql)?;
        let found = query.query_row([&hash.0[..]], |row| {
            Ok(Note {
                choice: choice(row.get(0)?),
                used_ms: u64::try_from(row.get::<_, i64>(1)?).unwrap_or(0),
                danger: match row.get(2)? {
                    1 => Some(Danger::Program),
                    2 => Some(Danger::Macros),
                    3 => Some(Danger::Disk),
                    4 => Some(Danger::Archive),
                    _ => None,
                },
            })
        });
        Ok(found.optional()?.unwrap_or_default())
    }

    fn change_note(
        &self,
        hash: &BlobHash,
        change: impl FnOnce(&mut Note),
    ) -> Result<(), StoreError> {
        let mut note = self.note(hash)?;
        change(&mut note);
        let sql = "INSERT OR REPLACE INTO files (hash, choice, used, danger)
                   VALUES (?1, ?2, ?3, ?4)";
        let choice = match note.choice {
            Choice::Nothing => 0,
            Choice::Keep => 1,
            Choice::Drop => 2,
        };
        let danger = match note.danger {
            None => 0,
            Some(Danger::Program) => 1,
            Some(Danger::Macros) => 2,
            Some(Danger::Disk) => 3,
            Some(Danger::Archive) => 4,
        };
        self.db.execute(
            sql,
            params![&hash.0[..], choice, clamp(note.used_ms), danger],
        )?;
        Ok(())
    }
}

impl Journal {
    /// The files to have on this computer, the first ones are needed first.
    pub(crate) fn wanted_files(&self) -> Result<Vec<Wanted>, JournalError> {
        let sql = "SELECT file.hash, file.preview, file.size, file.name, message.pos,
                       ifnull(note.choice, 0), ifnull(note.used, 0)
                   FROM attachments AS file JOIN events AS message ON message.rowid = file.message
                   LEFT JOIN files AS note ON note.hash = file.hash
                   WHERE message.status = ?1 AND NOT EXISTS (
                       SELECT 1 FROM events AS change INDEXED BY events_rare
                       WHERE change.kind <> 'message.create' AND change.target IS NULL
                       AND change.kind = 'channel.delete' AND change.status = ?1
                       AND change.channel = message.channel
                   )";
        let blocked = self.blocked_files()?;
        let store = self.store();
        let mut query = store.db.prepare_cached(sql).map_err(StoreError::from)?;
        let accepted = Stored::Accepted as i64;
        let mut rows = query.query([accepted]).map_err(StoreError::from)?;
        let mut candidates = vec![];
        let mut previews = HashSet::new();
        while let Some(row) = rows.next().map_err(StoreError::from)? {
            let (mut files, preview) = candidate(row).map_err(StoreError::from)?;
            files.retain(|file| !blocked.contains(&file.hash));
            // Without the file its preview is of no use.
            if files.first().is_none_or(|file| Some(file.hash) == preview) {
                continue;
            }
            previews.extend(preview);
            candidates.append(&mut files);
        }
        let planned = plan(candidates, self.file_limit()?).into_iter();
        let mut wanted: Vec<_> = planned.map(|(hash, size)| Wanted { hash, size }).collect();
        wanted.sort_by_key(|file| !previews.contains(&file.hash));
        Ok(wanted)
    }

    pub(crate) fn is_blocked(&self, file: &BlobHash) -> Result<bool, JournalError> {
        Ok(self.blocked_files()?.contains(file))
    }

    fn blocked_files(&self) -> Result<HashSet<BlobHash>, JournalError> {
        let blocks = format!("{RARE} AND kind = 'file.block' AND status = ?1");
        let mut blocked = HashSet::new();
        for (event, _) in self.store().select(&blocks, [Stored::Accepted as i64])? {
            if let Ok(Body::FileBlock { hash }) = event.body() {
                blocked.insert(hash);
            }
        }
        Ok(blocked)
    }

    /// How many bytes files may take. Those chosen by the person are not
    /// deleted for the sake of it.
    pub fn file_limit(&self) -> Result<u64, JournalError> {
        let sql = "SELECT value FROM meta WHERE key = 'file_limit'";
        let found = self.store().db.query_row(sql, [], |row| row.get(0));
        let limit = found.optional().map_err(StoreError::from)?;
        Ok(limit.map_or(DEFAULT_LIMIT, u64::from_be_bytes))
    }

    pub fn set_file_limit(&self, bytes: u64) -> Result<(), JournalError> {
        let sql = "INSERT OR REPLACE INTO meta (key, value) VALUES ('file_limit', ?1)";
        let written = self.store().db.execute(sql, [bytes.to_be_bytes()]);
        written.map_err(StoreError::from)?;
        Ok(())
    }

    pub(crate) fn choose_file(&self, hash: &BlobHash, choice: Choice) -> Result<(), JournalError> {
        Ok(self
            .store()
            .change_note(hash, |note| note.choice = choice)?)
    }

    /// The person has looked at it, so it is not old any more.
    pub(crate) fn file_used(&self, hash: &BlobHash, now_ms: u64) -> Result<(), JournalError> {
        // Pictures are scrolled past all the time, this is not worth a write.
        let known = self.store().note(hash)?.used_ms;
        if known > 0 && now_ms.saturating_sub(known) < HOUR_MS {
            return Ok(());
        }
        Ok(self
            .store()
            .change_note(hash, |note| note.used_ms = now_ms)?)
    }

    /// What was found inside.
    pub(crate) fn file_is(
        &self,
        hash: &BlobHash,
        danger: Option<Danger>,
    ) -> Result<(), JournalError> {
        Ok(self
            .store()
            .change_note(hash, |note| note.danger = danger)?)
    }

    /// The files of a message the way they are shown.
    pub(crate) fn attached(&self, files: Vec<Attachment>) -> Result<Vec<Attached>, JournalError> {
        if files.is_empty() {
            return Ok(vec![]);
        }
        let blocked = self.blocked_files()?;
        let mut attached = vec![];
        for file in files {
            let inside = self.store().note(&file.hash)?.danger;
            let name = clean_name(&file.name);
            attached.push(Attached {
                hash: file.hash,
                danger: danger_of_name(&name).or(inside),
                name,
                size: file.size,
                mime: clean_line(&file.mime),
                preview: file.preview,
                pixels: file.pixels,
                blocked: blocked.contains(&file.hash),
            });
        }
        Ok(attached)
    }
}

fn choice(number: i64) -> Choice {
    match number {
        1 => Choice::Keep,
        2 => Choice::Drop,
        _ => Choice::Nothing,
    }
}

/// A file from a row of [`Journal::wanted_files`] and its preview.
fn candidate(row: &Row) -> Result<(Vec<Candidate>, Option<BlobHash>), rusqlite::Error> {
    let size = u64::try_from(row.get::<_, i64>(2)?).unwrap_or(u64::MAX);
    let name: String = row.get(3)?;
    let pos: Vec<u8> = row.get(4)?;
    let sent_ms = pos.first_chunk().map_or(0, |ms| u64::from_be_bytes(*ms));
    let used_ms = u64::try_from(row.get::<_, i64>(6)?).unwrap_or(0);
    let file = Candidate {
        hash: BlobHash(row.get(0)?),
        size,
        used_ms: sent_ms.max(used_ms),
        choice: choice(row.get(5)?),
        automatic: size <= MAX_AUTOMATIC && danger_of_name(&name).is_none(),
    };
    let preview = row.get::<_, Option<[u8; 32]>>(1)?.map(BlobHash);
    let small = preview.map(|hash| Candidate {
        hash,
        size: MAX_PREVIEW_BYTES as u64,
        used_ms: file.used_ms,
        choice: Choice::Nothing,
        automatic: true,
    });
    Ok(([file].into_iter().chain(small).collect(), preview))
}

#[cfg(test)]
mod tests {
    use aravan_protocol::{ChannelId, ChannelKind};

    use super::*;
    use crate::testchat::Chat;

    fn file(n: u8, name: &str, size: u64) -> Attachment {
        Attachment {
            hash: BlobHash([n; 32]),
            name: name.into(),
            size,
            mime: "image/png".into(),
            preview: None,
            pixels: None,
        }
    }

    fn with(files: Vec<Attachment>) -> Body {
        Body::MessageCreate {
            text: "смотри".into(),
            reply_to: None,
            mentions: vec![],
            attachments: files,
        }
    }

    fn channel(chat: &mut Chat) -> ChannelId {
        let (name, kind) = ("общий".into(), ChannelKind::Text);
        ChannelId(chat.emit(true, None, Body::ChannelCreate { name, kind }))
    }

    fn wanted(chat: &Chat) -> Vec<u8> {
        let wanted = chat.journal.wanted_files().unwrap().into_iter();
        wanted.map(|file| file.hash.0[0]).collect()
    }

    #[test]
    fn files_of_messages_are_wanted_from_new_to_old() {
        let mut chat = Chat::new();
        let general = channel(&mut chat);
        chat.emit(false, Some(general), with(vec![file(1, "a.png", 10)]));
        let mut second = file(2, "b.png", 20);
        second.preview = Some(BlobHash([3; 32]));
        let two = with(vec![second, file(4, "c.png", 30)]);
        let target = chat.emit(true, Some(general), two);
        assert_eq!(wanted(&chat)[..], [3, 2, 4, 1], "previews go first");
        let sizes = chat.journal.wanted_files().unwrap();
        assert_eq!((sizes[0].size, sizes[1].size), (100 * 1024, 20));

        // The same file stays while another message has it.
        chat.emit(false, Some(general), with(vec![file(4, "ещё раз.png", 30)]));
        chat.emit(true, Some(general), Body::MessageDelete { target });
        assert_eq!(wanted(&chat), [4, 1]);
        chat.emit(true, Some(general), Body::ChannelDelete);
        assert_eq!(wanted(&chat), [0; 0]);
    }

    #[test]
    fn large_and_dangerous_files_wait_for_the_person() {
        let mut chat = Chat::new();
        let general = channel(&mut chat);
        let mut large = file(1, "кино.mp4", MAX_AUTOMATIC + 1);
        large.preview = Some(BlobHash([5; 32]));
        let files = vec![
            large,
            file(2, "кино.mp4", MAX_AUTOMATIC),
            file(3, "игра.exe", 10),
            file(4, "моды.zip", 10),
        ];
        chat.emit(false, Some(general), with(files));
        assert_eq!(wanted(&chat), [5, 2], "a preview is always small");
        let hash = BlobHash([3; 32]);
        chat.journal.choose_file(&hash, Choice::Keep).unwrap();
        assert_eq!(wanted(&chat), [5, 3, 2]);
        chat.journal.choose_file(&hash, Choice::Drop).unwrap();
        chat.journal
            .choose_file(&BlobHash([2; 32]), Choice::Drop)
            .unwrap();
        assert_eq!(wanted(&chat), [5]);
    }

    #[test]
    fn limit_leaves_what_was_used_last() {
        let mut chat = Chat::new();
        let general = channel(&mut chat);
        for n in 1..=3 {
            chat.emit(false, Some(general), with(vec![file(n, "a.png", 40)]));
        }
        assert_eq!(chat.journal.file_limit().unwrap(), DEFAULT_LIMIT);
        chat.journal.set_file_limit(100).unwrap();
        assert_eq!(chat.journal.file_limit().unwrap(), 100);
        assert_eq!(wanted(&chat), [3, 2]);
        chat.journal
            .file_used(&BlobHash([1; 32]), chat.now + 1)
            .unwrap();
        assert_eq!(wanted(&chat), [1, 3]);
    }

    #[test]
    fn blocked_file_is_not_kept() {
        let mut chat = Chat::new();
        let general = channel(&mut chat);
        let mut picture = file(1, "a.png", 10);
        picture.preview = Some(BlobHash([2; 32]));
        let id = chat.emit(
            true,
            Some(general),
            with(vec![picture, file(3, "b.png", 10)]),
        );
        chat.journal
            .choose_file(&BlobHash([1; 32]), Choice::Keep)
            .unwrap();
        let hash = BlobHash([1; 32]);
        chat.emit(false, None, Body::FileBlock { hash });
        assert_eq!(wanted(&chat).len(), 3, "Borya is not an admin");
        chat.emit(true, None, Body::FileBlock { hash });
        assert_eq!(wanted(&chat), [3], "its preview goes too");
        let (_, message) = chat.journal.message(&id).unwrap().unwrap();
        let blocked: Vec<_> = message.files.iter().map(|file| file.blocked).collect();
        assert_eq!(blocked, [true, false]);
    }

    #[test]
    fn message_shows_its_files() {
        let mut chat = Chat::new();
        let general = channel(&mut chat);
        let mut picture = file(1, "../фото.png", 10);
        picture.pixels = Some((640, 480));
        let files = vec![picture, file(2, "фото.png.exe", 20)];
        let target = chat.emit(false, Some(general), with(files));
        let shown = |chat: &Chat| chat.journal.message(&target).unwrap().unwrap().1.files;
        let files = shown(&chat);
        assert_eq!(files[0].name, "фото.png");
        assert_eq!((files[0].size, files[0].pixels), (10, Some((640, 480))));
        assert_eq!(
            (files[0].danger, files[1].danger),
            (None, Some(Danger::Program))
        );
        // It has come, and is not what it seemed.
        chat.journal
            .file_is(&files[0].hash, Some(Danger::Archive))
            .unwrap();
        assert_eq!(shown(&chat)[0].danger, Some(Danger::Archive));
        chat.emit(false, Some(general), Body::MessageDelete { target });
        assert_eq!(shown(&chat), []);
    }
}
