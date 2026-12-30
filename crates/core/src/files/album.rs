//! Which files of the album to have on this computer. They take no place from
//! those in the chat, and they do not go away because they are old.

use std::collections::HashSet;

use aravan_protocol::BlobHash;
use rusqlite::{OptionalExtension, params};

use super::danger_of_name;
use super::index::{Circumstances, Wanted, choice};
use super::plan::Choice;
use super::preview::MAX_PREVIEW_BYTES;
use crate::journal::{Journal, JournalError};
use crate::store::{StoreError, Stored};

/// A photo is never larger, whatever somebody says. Films wait for the person.
const MAX_PHOTO: u64 = 100 * 1024 * 1024;

/// What this computer keeps of the album.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Keeping {
    /// Everything as it was taken, so that nothing gets lost.
    #[default]
    Originals,
    /// Small copies. The original comes when the person opens a photo, and
    /// goes later if enough friends keep it.
    Small,
}

/// Everything that the album has.
#[derive(Default)]
pub(crate) struct AlbumFiles {
    pub all: HashSet<BlobHash>,
    pub previews: HashSet<BlobHash>,
    /// The person waits for these.
    pub needed: HashSet<BlobHash>,
    /// Originals that come by themselves.
    pub coming: HashSet<BlobHash>,
    /// Originals that are not deleted here while the album has them.
    pub kept: HashSet<BlobHash>,
    /// They are here, and may go as soon as enough friends keep them.
    pub leaving: HashSet<BlobHash>,
}

impl Journal {
    pub fn keeping(&self) -> Result<Keeping, JournalError> {
        let sql = "SELECT value FROM meta WHERE key = 'small_copies'";
        let found = self.store().db.query_row(sql, [], |_| Ok(()));
        let found = found.optional().map_err(StoreError::from)?;
        Ok(found.map_or(Keeping::Originals, |()| Keeping::Small))
    }

    pub fn set_keeping(&self, keeping: Keeping) -> Result<(), JournalError> {
        let sql = match keeping {
            Keeping::Originals => "DELETE FROM meta WHERE key = 'small_copies'",
            Keeping::Small => {
                "INSERT OR REPLACE INTO meta (key, value) VALUES ('small_copies', x'01')"
            }
        };
        self.store().db.execute(sql, []).map_err(StoreError::from)?;
        Ok(())
    }

    /// The new ones go first. Friends keep those that are `released`.
    pub(super) fn wanted_of_album(
        &self,
        now: &Circumstances,
        blocked: &HashSet<BlobHash>,
        released: &HashSet<BlobHash>,
    ) -> Result<(Vec<Wanted>, AlbumFiles), JournalError> {
        let sql = "SELECT photos.hash, photos.preview, photos.size, photos.name, photos.mime,
                       photos.seconds, ifnull(note.choice, 0), ifnull(note.used, 0)
                   FROM photos JOIN events ON events.rowid = photos.photo
                   LEFT JOIN files AS note ON note.hash = photos.hash
                   WHERE photos.channel = ?1 AND events.status = ?2
                   ORDER BY photos.photo DESC";
        let keeping = self.keeping()?;
        let db = &self.store().db;
        let mut query = db.prepare_cached(sql).map_err(StoreError::from)?;
        let (mut wanted, mut files) = (vec![], AlbumFiles::default());
        let mut twice = HashSet::new();
        for album in self.albums()? {
            for cover in self.stories(&album.id)?.iter().filter_map(|it| it.cover) {
                let hash = cover.picture;
                files.all.insert(hash);
                files.previews.insert(hash);
                if twice.insert(hash) {
                    let most = MAX_PREVIEW_BYTES as u64;
                    wanted.push(Wanted {
                        hash,
                        size: now.here.size(&hash).unwrap_or(most),
                        has_place: true,
                        is_slow: false,
                    });
                }
            }
            let of_album = params![&album.id.0.0[..], Stored::Accepted as i64];
            let mut rows = query.query(of_album).map_err(StoreError::from)?;
            while let Some(row) = rows.next().map_err(StoreError::from)? {
                let photo = Original::read(row).map_err(StoreError::from)?;
                if blocked.contains(&photo.hash) {
                    continue;
                }
                files.all.insert(photo.hash);
                let mut want = |hash: BlobHash, claimed: u64, is_slow| {
                    let size = now.here.size(&hash).unwrap_or(claimed);
                    if twice.insert(hash) {
                        wanted.push(Wanted {
                            hash,
                            size,
                            has_place: true,
                            is_slow,
                        });
                    }
                };
                if let Some(preview) = photo.preview.filter(|it| !blocked.contains(it)) {
                    files.all.insert(preview);
                    files.previews.insert(preview);
                    want(preview, MAX_PREVIEW_BYTES as u64, false);
                }
                let may_go = match photo.choice {
                    Choice::Keep => false,
                    Choice::Drop => true,
                    Choice::Nothing | Choice::Asked => keeping == Keeping::Small,
                };
                if !may_go {
                    files.kept.insert(photo.hash);
                }
                let is_asked = photo.choice == Choice::Asked;
                if now.here.whole.contains_key(&photo.hash) {
                    if may_go && !(is_asked && now.is_fresh(photo.used_ms)) {
                        files.leaving.insert(photo.hash);
                        if released.contains(&photo.hash) {
                            if is_asked {
                                self.forget_that_it_was_asked(&photo.hash)?;
                            }
                            continue;
                        }
                    }
                    want(photo.hash, photo.size, false);
                } else if is_asked || photo.choice == Choice::Keep {
                    files.needed.insert(photo.hash);
                    want(photo.hash, photo.size, false);
                } else if !may_go && photo.comes_by_itself {
                    files.coming.insert(photo.hash);
                    want(photo.hash, photo.size, true);
                }
            }
        }
        Ok((wanted, files))
    }
}

struct Original {
    hash: BlobHash,
    preview: Option<BlobHash>,
    size: u64,
    /// It is a photo and nothing else, as far as one can know it now.
    comes_by_itself: bool,
    choice: Choice,
    used_ms: u64,
}

impl Original {
    fn read(row: &rusqlite::Row) -> Result<Original, rusqlite::Error> {
        let size = u64::try_from(row.get::<_, i64>(2)?).unwrap_or(u64::MAX);
        let (name, mime): (String, String) = (row.get(3)?, row.get(4)?);
        let is_film = row.get::<_, Option<i64>>(5)?.is_some();
        let is_photo = mime.starts_with("image/") && !is_film;
        Ok(Original {
            hash: BlobHash(row.get(0)?),
            preview: row.get::<_, Option<_>>(1)?.map(BlobHash),
            size,
            comes_by_itself: is_photo && size <= MAX_PHOTO && danger_of_name(&name).is_none(),
            choice: choice(row.get(6)?),
            used_ms: u64::try_from(row.get::<_, i64>(7)?).unwrap_or(0),
        })
    }
}

#[cfg(test)]
mod tests {
    use aravan_protocol::{Attachment, Body, ChannelId, ChannelKind, Cover, StoryCard, Taken};

    use super::super::index::Lying;
    use super::*;
    use crate::testchat::Chat;

    const MIB: u64 = 1024 * 1024;
    const DAY_MS: u64 = 24 * 60 * 60 * 1000;

    fn hash(n: u8) -> BlobHash {
        BlobHash([n; 32])
    }

    fn place(chat: &mut Chat, kind: ChannelKind) -> Option<ChannelId> {
        let name = "Место".into();
        let made = chat.emit(true, None, Body::ChannelCreate { name, kind });
        Some(ChannelId(made))
    }

    fn file(n: u8, name: &str, size: u64) -> Attachment {
        let mime = match name.ends_with("mp4") {
            true => "video/mp4",
            false => "image/jpeg",
        };
        Attachment {
            hash: hash(n),
            size,
            name: name.into(),
            mime: mime.into(),
            preview: Some(hash(n + 100)),
            pixels: None,
        }
    }

    fn photo(file: Attachment) -> Body {
        Body::PhotoAdd {
            story: None,
            file,
            taken: Taken::Unknown,
            seconds: None,
        }
    }

    /// Hashes of the files and whether they are slow, with these on the disk.
    fn wanted(chat: &Chat, here: &[u8], released: &[u8]) -> (Vec<(u8, bool)>, AlbumFiles) {
        let here = Lying {
            whole: here.iter().map(|n| (hash(*n), 10)).collect(),
            ..Lying::default()
        };
        let released = released.iter().map(|n| hash(*n)).collect();
        let found = chat.journal.wanted_files(&here, &released, chat.now);
        let (wanted, album) = found.unwrap();
        let wanted = wanted.iter().map(|file| (file.hash.0[0], file.is_slow));
        (wanted.collect(), album)
    }

    fn numbers(files: &HashSet<BlobHash>) -> Vec<u8> {
        let mut numbers: Vec<_> = files.iter().map(|file| file.0[0]).collect();
        numbers.sort_unstable();
        numbers
    }

    #[test]
    fn photos_come_and_the_rest_waits_for_the_person() {
        let mut chat = Chat::new();
        let album = place(&mut chat, ChannelKind::Stories);
        for (n, name, size) in [
            (1, "море.jpg", 100 * MIB),
            (2, "море.jpg", 100 * MIB + 1),
            (3, "костёр.mp4", 10),
            (4, "море.scr", 10),
            (5, "горы.jpg", 10),
        ] {
            chat.emit(false, album, photo(file(n, name, size)));
        }
        chat.emit(true, None, Body::FileBlock { hash: hash(5) });
        let small = [104, 103, 102, 101].map(|n| (n, false));
        let (come, album) = wanted(&chat, &[], &[]);
        assert_eq!(come, [&small[..], &[(1, true)]].concat());
        assert_eq!(numbers(&album.coming), [1]);
        assert_eq!(numbers(&album.all), [1, 2, 3, 4, 101, 102, 103, 104]);

        chat.journal
            .choose_file(&hash(3), Choice::Asked, chat.now)
            .unwrap();
        let (come, _) = wanted(&chat, &[], &[]);
        assert_eq!(come[0], (3, false), "somebody waits for it");
        // And then it stays, however old it gets.
        chat.now += 9 * DAY_MS;
        let (come, album) = wanted(&chat, &[2, 3], &[2, 3]);
        assert!(come.contains(&(2, false)) && come.contains(&(3, false)));
        assert_eq!(numbers(&album.leaving), [0; 0]);
        assert_eq!(numbers(&album.kept), [1, 2, 3, 4]);
    }

    /// Like small copies they come to everybody.
    #[test]
    fn chosen_cover_comes_until_there_is_another() {
        let mut chat = Chat::new();
        let album = place(&mut chat, ChannelKind::Stories);
        let made =
            |chat: &mut Chat| chat.emit(true, album, Body::StoryCreate(StoryCard::default()));
        let (sea, hills) = (made(&mut chat), made(&mut chat));
        let choose = |chat: &mut Chat, target, n| {
            let cover = Some(Cover {
                picture: hash(n),
                photo: None,
            });
            chat.emit(true, album, Body::StoryCover { target, cover });
            let (come, files) = wanted(chat, &[], &[]);
            assert!(come.iter().all(|(_, is_slow)| !is_slow));
            assert_eq!(numbers(&files.all), numbers(&files.previews));
            numbers(&files.all)
        };
        assert_eq!(choose(&mut chat, sea, 50), [50]);
        assert_eq!(choose(&mut chat, hills, 51), [50, 51]);
        assert_eq!(choose(&mut chat, sea, 52), [51, 52]);
        chat.emit(true, album, Body::StoryDelete { target: hills });
        chat.emit(true, None, Body::FileBlock { hash: hash(52) });
        assert_eq!(wanted(&chat, &[], &[]).0, []);
    }

    #[test]
    fn small_disk_lets_go_what_friends_keep() {
        let mut chat = Chat::new();
        let album = place(&mut chat, ChannelKind::Stories);
        for n in 1..=4 {
            chat.emit(false, album, photo(file(n, "море.jpg", 10)));
        }
        chat.journal.set_keeping(Keeping::Small).unwrap();
        let choose = |n, choice| {
            let chosen = chat.journal.choose_file(&hash(n), choice, chat.now);
            chosen.unwrap();
        };
        choose(1, Choice::Keep);
        choose(2, Choice::Asked);
        let small = [104, 103, 102, 101];
        let with = |more: &[u8]| -> HashSet<_> {
            let all = more.iter().chain(&small);
            all.map(|n| (*n, false)).collect()
        };
        let is = |chat: &Chat, here: &[u8], released: &[u8], more: &[u8]| {
            let (come, album) = wanted(chat, here, released);
            assert_eq!(HashSet::from_iter(come), with(more));
            assert_eq!(numbers(&album.kept), [1]);
            numbers(&album.leaving)
        };
        // Only what was asked for comes.
        assert_eq!(is(&chat, &[], &[], &[1, 2]), [0; 0]);
        let here = [1, 2, 3, 4];
        assert_eq!(is(&chat, &here, &[], &here), [3, 4]);
        assert_eq!(is(&chat, &here, &[1, 2, 3], &[1, 2, 4]), [3, 4]);
        // It was opened long ago, and must not come back by itself.
        chat.now += DAY_MS;
        assert_eq!(is(&chat, &here, &[], &here), [2, 3, 4]);
        assert_eq!(is(&chat, &here, &[2], &[1, 3, 4]), [2, 3, 4]);
        assert_eq!(is(&chat, &[1], &[], &[1]), [0; 0]);
        chat.journal.set_keeping(Keeping::Originals).unwrap();
        assert!(wanted(&chat, &[1], &[]).0.contains(&(2, true)));
    }

    /// Whoever does not want one of them says so in the chat or in the album.
    #[test]
    fn unwanted_original_goes_when_friends_keep_it() {
        let mut chat = Chat::new();
        let album = place(&mut chat, ChannelKind::Stories);
        chat.emit(true, album, photo(file(1, "море.jpg", 10)));
        let dropped = chat.journal.choose_file(&hash(1), Choice::Drop, chat.now);
        dropped.unwrap();
        let (come, album) = wanted(&chat, &[1], &[]);
        assert!(come.contains(&(1, false)));
        assert_eq!(numbers(&album.leaving), [1]);
        assert_eq!(numbers(&album.kept), [0; 0], "nobody may rely on us");
        assert_eq!(wanted(&chat, &[1], &[1]).0, [(101, false)]);
        assert_eq!(wanted(&chat, &[], &[]).0, [(101, false)]);
    }

    #[test]
    fn photo_from_the_chat_takes_no_place_in_it() {
        let mut chat = Chat::new();
        let general = place(&mut chat, ChannelKind::Text);
        let sent = |n| Body::MessageCreate {
            text: String::new(),
            reply_to: None,
            mentions: vec![],
            attachments: vec![Attachment {
                preview: None,
                ..file(n, "море.jpg", 10)
            }],
        };
        for n in 1..=3 {
            chat.emit(false, general, sent(n));
        }
        chat.journal.set_file_limit(20).unwrap();
        let here = |chat: &Chat| {
            let (come, _) = wanted(chat, &[1, 2, 3], &[]);
            let come = come.into_iter().map(|(n, _)| n);
            come.filter(|n| *n < 100).collect::<HashSet<_>>()
        };
        assert_eq!(here(&chat), HashSet::from([2, 3]));
        let album = place(&mut chat, ChannelKind::Stories);
        chat.emit(false, album, photo(file(3, "море.jpg", 10)));
        assert_eq!(here(&chat), HashSet::from([1, 2, 3]));
        chat.emit(true, album, Body::ChannelDelete);
        assert_eq!(here(&chat), HashSet::from([2, 3]));
    }
}
