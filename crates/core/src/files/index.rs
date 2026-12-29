//! What the history says about files.

use std::collections::{HashMap, HashSet};

use aravan_protocol::{Attachment, BlobHash, Body};
use rusqlite::{OptionalExtension, Row, params};

use super::album::AlbumFiles;
use super::plan::{Candidate, Choice, Need, plan};
use super::preview::MAX_PREVIEW_BYTES;
use super::{Attached, Danger, clean_name, danger_of_name, pretends};
use crate::journal::{Journal, JournalError};
use crate::store::{RARE, Store, StoreError, Stored, clamp};
use crate::view::clean_line;

/// Larger files come only when they are asked for.
pub const MAX_AUTOMATIC: u64 = 25 * 1024 * 1024;

const HOUR_MS: u64 = 60 * 60 * 1000;
const DAY_MS: u64 = 24 * HOUR_MS;

/// Which files come without being asked for.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Automatic {
    #[default]
    Nothing,
    Pictures,
    /// Everything up to [`MAX_AUTOMATIC`].
    Small,
}

/// How much place ARAvan takes until the person decides otherwise.
pub const DEFAULT_LIMIT: u64 = 10 * 1024 * 1024 * 1024;

/// A file that this computer should have.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Wanted {
    pub hash: BlobHash,
    /// For a preview, the most that it may take.
    pub size: u64,
    /// Otherwise old files make room for it when it begins to come.
    pub has_place: bool,
    /// Comes only when it is in nobody's way.
    pub is_slow: bool,
}

/// What lies on this computer, and how large it is.
#[derive(Clone, Default)]
pub(crate) struct Lying {
    pub whole: HashMap<BlobHash, u64>,
    /// As large as they will be, however much of them has come.
    pub begun: HashMap<BlobHash, u64>,
}

impl Lying {
    pub fn size(&self, file: &BlobHash) -> Option<u64> {
        self.whole.get(file).or(self.begun.get(file)).copied()
    }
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
            Choice::Asked => 3,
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
    /// Friends keep the originals that are `released`.
    pub(crate) fn wanted_files(
        &self,
        here: &Lying,
        released: &HashSet<BlobHash>,
        now_ms: u64,
    ) -> Result<(Vec<Wanted>, AlbumFiles), JournalError> {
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
        let now = Circumstances {
            automatic: self.automatic()?,
            here,
            now_ms,
        };
        let mut candidates = vec![];
        let mut previews = HashSet::new();
        let mut asked = HashSet::new();
        while let Some(row) = rows.next().map_err(StoreError::from)? {
            let mentioned = Mentioned::read(row, &now).map_err(StoreError::from)?;
            let Mentioned { file, preview, .. } = mentioned;
            // Without the file its preview is of no use.
            if blocked.contains(&file.hash) {
                continue;
            }
            if mentioned.choice == Choice::Asked {
                asked.insert(file.hash);
            }
            if let Some(preview) = preview.filter(|it| !blocked.contains(&it.hash)) {
                previews.insert(preview.hash);
                candidates.push(preview);
            }
            candidates.push(file);
        }
        let (of_album, album) = self.wanted_of_album(&now, &blocked, released)?;
        let taken: HashSet<_> = of_album.iter().map(|file| file.hash).collect();
        candidates.retain(|file| !taken.contains(&file.hash));
        previews.extend(&album.previews);
        let mut needed = album.needed.clone();
        let planned = plan(candidates, self.file_limit()?).into_iter();
        let planned = planned.map(|file| {
            if file.need == Need::Always {
                needed.insert(file.hash);
            }
            Wanted {
                hash: file.hash,
                size: file.size,
                has_place: file.takes >= file.size,
                is_slow: false,
            }
        });
        let mut wanted: Vec<_> = planned.chain(of_album).collect();
        for file in &wanted {
            asked.remove(&file.hash);
        }
        // These are old and have to go. They must not come back by themselves
        // when there is place again.
        for file in &asked {
            self.forget_that_it_was_asked(file)?;
        }
        wanted.sort_by_key(|file| {
            let is_needed = needed.contains(&file.hash);
            (file.is_slow, !is_needed, !previews.contains(&file.hash))
        });
        Ok((wanted, album))
    }

    pub(super) fn forget_that_it_was_asked(&self, file: &BlobHash) -> Result<(), StoreError> {
        let nothing = Choice::Nothing;
        self.store().change_note(file, |note| note.choice = nothing)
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

    pub fn automatic(&self) -> Result<Automatic, JournalError> {
        let sql = "SELECT value FROM meta WHERE key = 'automatic_files'";
        let found = self.store().db.query_row(sql, [], |row| row.get(0));
        let found: Option<[u8; 1]> = found.optional().map_err(StoreError::from)?;
        Ok(match found {
            Some([1]) => Automatic::Pictures,
            Some([2]) => Automatic::Small,
            _ => Automatic::Nothing,
        })
    }

    pub fn set_automatic(&self, what: Automatic) -> Result<(), JournalError> {
        let sql = "INSERT OR REPLACE INTO meta (key, value) VALUES ('automatic_files', ?1)";
        let number: u8 = match what {
            Automatic::Nothing => 0,
            Automatic::Pictures => 1,
            Automatic::Small => 2,
        };
        let written = self.store().db.execute(sql, [[number]]);
        written.map_err(StoreError::from)?;
        Ok(())
    }

    /// Whether photos lose the place where they were taken before they go to
    /// the friends.
    pub fn washes(&self) -> Result<bool, JournalError> {
        let sql = "SELECT EXISTS (SELECT 1 FROM meta WHERE key = 'keeps_place')";
        let keeps = self.store().db.query_row(sql, [], |row| row.get(0));
        let keeps: bool = keeps.map_err(StoreError::from)?;
        Ok(!keeps)
    }

    pub fn set_washes(&self, washes: bool) -> Result<(), JournalError> {
        let sql = match washes {
            true => "DELETE FROM meta WHERE key = 'keeps_place'",
            false => "INSERT OR REPLACE INTO meta (key, value) VALUES ('keeps_place', x'01')",
        };
        self.store().db.execute(sql, []).map_err(StoreError::from)?;
        Ok(())
    }

    pub(crate) fn choose_file(
        &self,
        hash: &BlobHash,
        choice: Choice,
        now_ms: u64,
    ) -> Result<(), JournalError> {
        Ok(self.store().change_note(hash, |note| match choice {
            Choice::Asked => {
                if note.choice != Choice::Keep {
                    note.choice = Choice::Asked;
                }
                note.used_ms = now_ms;
            }
            _ => note.choice = choice,
        })?)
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

    /// What a file in the chat is called, and its small copy.
    pub(crate) fn sent_file(
        &self,
        hash: &BlobHash,
    ) -> Result<Option<(String, Option<BlobHash>)>, JournalError> {
        let sql = "SELECT name, preview FROM attachments WHERE hash = ?1
                   ORDER BY message, place LIMIT 1";
        let found = self.store().db.query_row(sql, [&hash.0[..]], |row| {
            let preview = row.get::<_, Option<_>>(1)?.map(BlobHash);
            Ok((row.get(0)?, preview))
        });
        Ok(found.optional().map_err(StoreError::from)?)
    }

    /// It is here now, and this was found inside.
    pub(crate) fn file_came(
        &self,
        hash: &BlobHash,
        danger: Option<Danger>,
        now_ms: u64,
    ) -> Result<(), JournalError> {
        Ok(self.store().change_note(hash, |note| {
            note.danger = danger;
            if note.choice == Choice::Asked {
                note.used_ms = now_ms;
            }
        })?)
    }

    pub(crate) fn danger_inside(&self, hash: &BlobHash) -> Result<Option<Danger>, JournalError> {
        Ok(self.store().note(hash)?.danger)
    }

    /// The files of a message the way they are shown.
    pub(crate) fn attached(&self, files: Vec<Attachment>) -> Result<Vec<Attached>, JournalError> {
        if files.is_empty() {
            return Ok(vec![]);
        }
        let blocked = self.blocked_files()?;
        let mut attached = vec![];
        for file in files {
            let inside = self.danger_inside(&file.hash)?;
            let name = clean_name(&file.name);
            attached.push(Attached {
                hash: file.hash,
                danger: danger_of_name(&name).or(inside),
                pretends: pretends(&name, inside),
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

pub(super) fn choice(number: i64) -> Choice {
    match number {
        1 => Choice::Keep,
        2 => Choice::Drop,
        3 => Choice::Asked,
        _ => Choice::Nothing,
    }
}

impl Automatic {
    fn brings(self, name: &str, size: u64) -> bool {
        size <= MAX_AUTOMATIC && self.brings_preview(name)
    }

    /// Of a file with this name. A preview is always small.
    fn brings_preview(self, name: &str) -> bool {
        let is_fine = match self {
            Automatic::Nothing => false,
            Automatic::Pictures => is_picture(name),
            Automatic::Small => true,
        };
        is_fine && danger_of_name(name).is_none()
    }
}

/// One that we can show.
fn is_picture(name: &str) -> bool {
    let ending = name.rsplit_once('.').map(|(_, ending)| ending);
    ending.is_some_and(|ending| {
        let known = ["png", "jpg", "jpeg", "gif", "webp", "heic"];
        known.iter().any(|it| ending.eq_ignore_ascii_case(it))
    })
}

/// What decides about a file besides the history.
pub(super) struct Circumstances<'a> {
    automatic: Automatic,
    pub here: &'a Lying,
    now_ms: u64,
}

impl Circumstances<'_> {
    /// Whether the person has opened it, or asked for it, not long ago.
    pub fn is_fresh(&self, used_ms: u64) -> bool {
        self.now_ms.saturating_sub(used_ms) < DAY_MS
    }
}

/// A row of [`Journal::wanted_files`].
struct Mentioned {
    file: Candidate,
    preview: Option<Candidate>,
    choice: Choice,
}

impl Mentioned {
    fn read(row: &Row, now: &Circumstances) -> Result<Mentioned, rusqlite::Error> {
        let hash = BlobHash(row.get(0)?);
        let preview = row.get::<_, Option<[u8; 32]>>(1)?.map(BlobHash);
        let claimed = u64::try_from(row.get::<_, i64>(2)?).unwrap_or(u64::MAX);
        let name: String = row.get(3)?;
        let pos: Vec<u8> = row.get(4)?;
        let sent_ms = pos.first_chunk().map_or(0, |ms| u64::from_be_bytes(*ms));
        let choice = choice(row.get(5)?);
        let chosen_ms = u64::try_from(row.get::<_, i64>(6)?).unwrap_or(0);

        let is_here = |file: &BlobHash| now.here.whole.contains_key(file);
        let place_if = |is_good| if is_good { Need::Place } else { Need::Unasked };
        let need = match choice {
            Choice::Keep => Need::Always,
            Choice::Drop => Need::Dropped,
            // Friends who have it may be away for days.
            Choice::Asked if now.is_fresh(chosen_ms) || !is_here(&hash) => Need::Always,
            Choice::Asked => Need::Place,
            Choice::Nothing => place_if(is_here(&hash) || now.automatic.brings(&name, claimed)),
        };
        let candidate = |hash: BlobHash, claimed, need| Candidate {
            hash,
            size: now.here.whole.get(&hash).copied().unwrap_or(claimed),
            takes: match (now.here.size(&hash), need) {
                (Some(size), _) => size,
                (None, Need::Always) => 0,
                (None, _) => claimed,
            },
            used_ms: sent_ms.max(chosen_ms),
            need,
        };
        let preview = preview.map(|preview| {
            let need = match choice {
                Choice::Keep | Choice::Asked => need,
                _ => place_if(is_here(&preview) || now.automatic.brings_preview(&name)),
            };
            candidate(preview, MAX_PREVIEW_BYTES as u64, need)
        });
        Ok(Mentioned {
            file: candidate(hash, claimed, need),
            preview,
            choice,
        })
    }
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

    /// With these files on the disk.
    fn wanted_with(chat: &Chat, whole: &[(u8, u64)]) -> Vec<u8> {
        wanted_beside(chat, whole, &[])
    }

    /// Of the last ones only a part has come.
    fn wanted_beside(chat: &Chat, whole: &[(u8, u64)], begun: &[(u8, u64)]) -> Vec<u8> {
        let sizes = |files: &[(u8, u64)]| {
            let files = files.iter().map(|(n, size)| (BlobHash([*n; 32]), *size));
            files.collect()
        };
        let here = Lying {
            whole: sizes(whole),
            begun: sizes(begun),
        };
        let wanted = chat.journal.wanted_files(&here, &HashSet::new(), chat.now);
        let wanted = wanted.unwrap().0.into_iter();
        wanted.map(|file| file.hash.0[0]).collect()
    }

    fn wanted(chat: &Chat) -> Vec<u8> {
        wanted_with(chat, &[])
    }

    fn choose(chat: &Chat, n: u8, choice: Choice) {
        let hash = BlobHash([n; 32]);
        chat.journal.choose_file(&hash, choice, chat.now).unwrap();
    }

    /// A chat where small files come by themselves.
    fn easy_chat() -> Chat {
        let chat = Chat::new();
        chat.journal.set_automatic(Automatic::Small).unwrap();
        chat
    }

    #[test]
    fn nothing_comes_by_itself() {
        let mut chat = Chat::new();
        assert_eq!(chat.journal.automatic().unwrap(), Automatic::Nothing);
        let general = channel(&mut chat);
        let mut cat = file(1, "кот.jpg", 10);
        cat.preview = Some(BlobHash([2; 32]));
        chat.emit(false, Some(general), with(vec![cat, file(3, "б.png", 10)]));
        assert_eq!(wanted(&chat), [0; 0]);
        choose(&chat, 1, Choice::Asked);
        assert_eq!(wanted(&chat), [2, 1], "with its preview");
        // What is here already may stay.
        assert_eq!(wanted_with(&chat, &[(3, 10)]), [2, 1, 3]);
    }

    #[test]
    fn pictures_come_if_told_to() {
        let mut chat = Chat::new();
        let general = channel(&mut chat);
        let mut large = file(5, "дача.PNG", MAX_AUTOMATIC + 1);
        large.preview = Some(BlobHash([6; 32]));
        let mut fake = file(3, "кот.jpg.exe", 10);
        fake.preview = Some(BlobHash([7; 32]));
        let files = vec![
            file(1, "кот.jpg", 10),
            file(2, "смета.pdf", 10),
            fake,
            large,
        ];
        chat.emit(false, Some(general), with(files));
        for (what, come) in [
            (Automatic::Nothing, &[][..]),
            (Automatic::Pictures, &[6, 1]),
            (Automatic::Small, &[6, 1, 2]),
        ] {
            chat.journal.set_automatic(what).unwrap();
            assert_eq!(chat.journal.automatic().unwrap(), what);
            assert_eq!(wanted(&chat), come, "{what:?}");
        }
    }

    #[test]
    fn asked_goes_when_it_is_old() {
        let mut chat = Chat::new();
        let general = channel(&mut chat);
        for n in 1..=4 {
            chat.emit(false, Some(general), with(vec![file(n, "a.png", 40)]));
        }
        chat.journal.set_file_limit(100).unwrap();
        choose(&chat, 1, Choice::Keep);
        choose(&chat, 2, Choice::Asked);
        choose(&chat, 3, Choice::Asked);
        chat.now += DAY_MS;
        choose(&chat, 4, Choice::Asked);
        let here = [(1, 40), (2, 40), (3, 40), (4, 40)];
        assert_eq!(
            wanted_with(&chat, &here),
            [4, 1],
            "one own and one of today"
        );
        // They are not asked for any more, and do not come back by themselves.
        chat.journal.set_file_limit(1000).unwrap();
        assert_eq!(wanted_with(&chat, &here[..1]), [4, 1]);
        chat.now += 1;
        choose(&chat, 3, Choice::Asked);
        assert_eq!(wanted_with(&chat, &here[..1]), [3, 4, 1]);
    }

    /// Nobody who has it was online for days.
    #[test]
    fn asked_waits_as_long_as_it_takes() {
        let mut chat = Chat::new();
        let general = channel(&mut chat);
        chat.emit(false, Some(general), with(vec![file(1, "a.png", 400)]));
        chat.journal.set_file_limit(100).unwrap();
        choose(&chat, 1, Choice::Asked);
        chat.now += 3 * DAY_MS;
        assert_eq!(wanted(&chat), [1], "it may be larger than the place");
        // It has just come, so it is not old.
        let hash = BlobHash([1; 32]);
        chat.journal.file_came(&hash, None, chat.now).unwrap();
        assert_eq!(wanted_with(&chat, &[(1, 400)]), [1]);
        chat.now += DAY_MS;
        assert_eq!(wanted_with(&chat, &[(1, 400)]), [0; 0]);
    }

    /// A friend may write anything about the size of a file that is here.
    #[test]
    fn file_that_is_here_takes_as_much_as_it_takes() {
        let mut chat = Chat::new();
        let general = channel(&mut chat);
        for size in [40, u64::MAX] {
            chat.emit(false, Some(general), with(vec![file(1, "a.png", size)]));
        }
        chat.emit(true, Some(general), with(vec![file(2, "b.png", 40)]));
        chat.journal.set_file_limit(100).unwrap();
        choose(&chat, 1, Choice::Asked);
        assert_eq!(wanted_with(&chat, &[(1, 40), (2, 40)]), [1, 2]);
    }

    /// The film that somebody promises may never come, or be smaller.
    #[test]
    fn asked_takes_place_when_it_begins_to_come() {
        let mut chat = Chat::new();
        let general = channel(&mut chat);
        for (n, size) in [(1, 40), (2, 40), (3, u64::MAX)] {
            chat.emit(false, Some(general), with(vec![file(n, "a.png", size)]));
        }
        chat.journal.set_file_limit(100).unwrap();
        choose(&chat, 3, Choice::Asked);
        let here = [(1, 40), (2, 40)];
        assert_eq!(wanted_with(&chat, &here), [3, 2, 1]);
        assert_eq!(wanted_beside(&chat, &here, &[(3, 50)]), [3, 2]);
        assert_eq!(wanted_beside(&chat, &here, &[(3, 90)]), [3]);
    }

    /// Or it would come, go for lack of place, and come again.
    #[test]
    fn what_comes_by_itself_needs_place_first() {
        let mut chat = easy_chat();
        let general = channel(&mut chat);
        chat.emit(false, Some(general), with(vec![file(1, "a.png", 90)]));
        chat.emit(false, Some(general), with(vec![file(2, "b.png", 40)]));
        chat.journal.set_file_limit(100).unwrap();
        assert_eq!(wanted_with(&chat, &[(2, 40)]), [2]);
        chat.journal
            .file_used(&BlobHash([1; 32]), chat.now + 1)
            .unwrap();
        assert_eq!(wanted_with(&chat, &[(2, 40)]), [1]);
    }

    #[test]
    fn own_file_does_not_become_an_asked_one() {
        let mut chat = Chat::new();
        let general = channel(&mut chat);
        chat.emit(true, Some(general), with(vec![file(1, "a.png", 400)]));
        chat.journal.set_file_limit(100).unwrap();
        choose(&chat, 1, Choice::Keep);
        choose(&chat, 1, Choice::Asked);
        chat.now += 3 * DAY_MS;
        assert_eq!(wanted_with(&chat, &[(1, 400)]), [1]);
    }

    #[test]
    fn files_of_messages_are_wanted_from_new_to_old() {
        let mut chat = easy_chat();
        let general = channel(&mut chat);
        chat.emit(false, Some(general), with(vec![file(1, "a.png", 10)]));
        let mut second = file(2, "b.png", 20);
        second.preview = Some(BlobHash([3; 32]));
        let two = with(vec![second, file(4, "c.png", 30)]);
        let target = chat.emit(true, Some(general), two);
        assert_eq!(wanted(&chat)[..], [3, 2, 4, 1], "previews go first");
        let (here, released) = (Lying::default(), HashSet::new());
        let sizes = chat.journal.wanted_files(&here, &released, chat.now);
        let sizes = sizes.unwrap().0;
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
        let mut chat = easy_chat();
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
        choose(&chat, 3, Choice::Keep);
        assert_eq!(wanted(&chat), [3, 5, 2], "somebody waits for this one");
        choose(&chat, 3, Choice::Drop);
        choose(&chat, 2, Choice::Drop);
        assert_eq!(wanted(&chat), [5]);
    }

    #[test]
    fn limit_leaves_what_was_used_last() {
        let mut chat = easy_chat();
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
        let mut chat = easy_chat();
        let general = channel(&mut chat);
        let mut picture = file(1, "a.png", 10);
        picture.preview = Some(BlobHash([2; 32]));
        let id = chat.emit(
            true,
            Some(general),
            with(vec![picture, file(3, "b.png", 10)]),
        );
        choose(&chat, 1, Choice::Keep);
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
        let inside = Some(Danger::Archive);
        let hash = files[0].hash;
        chat.journal.file_came(&hash, inside, chat.now).unwrap();
        let files = shown(&chat);
        assert_eq!(files[0].danger, Some(Danger::Archive));
        assert!(files[0].pretends && !files[1].pretends);
        chat.emit(false, Some(general), Body::MessageDelete { target });
        assert_eq!(shown(&chat), []);
    }
}
