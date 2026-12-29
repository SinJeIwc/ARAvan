//! Which files of the album to have on this computer. They take no place from
//! those in the chat, and they do not go away because they are old.

use std::collections::{HashMap, HashSet};

use aravan_protocol::BlobHash;
use rusqlite::params;

use super::index::{Lying, Wanted, choice};
use super::plan::Choice;
use super::preview::MAX_PREVIEW_BYTES;
use crate::journal::{Journal, JournalError};
use crate::store::{StoreError, Stored};

impl Journal {
    pub(super) fn wanted_of_album(
        &self,
        here: &Lying,
        blocked: &HashSet<BlobHash>,
    ) -> Result<HashMap<BlobHash, Wanted>, JournalError> {
        let sql = "SELECT photos.hash, photos.preview, photos.size, ifnull(note.choice, 0)
                   FROM photos JOIN events ON events.rowid = photos.photo
                   LEFT JOIN files AS note ON note.hash = photos.hash
                   WHERE photos.channel = ?1 AND events.status = ?2";
        let store = self.store();
        let mut query = store.db.prepare_cached(sql).map_err(StoreError::from)?;
        let mut wanted = HashMap::new();
        for album in self.albums()? {
            let of_album = params![&album.id.0.0[..], Stored::Accepted as i64];
            let mut rows = query.query(of_album).map_err(StoreError::from)?;
            while let Some(row) = rows.next().map_err(StoreError::from)? {
                let photo = Pictured::read(row).map_err(StoreError::from)?;
                if blocked.contains(&photo.hash) {
                    continue;
                }
                let mut want = |hash: BlobHash, claimed: u64| {
                    let size = here.size(&hash).unwrap_or(claimed);
                    let has_place = true;
                    let file = Wanted {
                        hash,
                        size,
                        has_place,
                    };
                    wanted.insert(hash, file);
                };
                let is_asked = matches!(photo.choice, Choice::Keep | Choice::Asked);
                if is_asked || here.whole.contains_key(&photo.hash) {
                    want(photo.hash, photo.size);
                }
                if let Some(preview) = photo.preview.filter(|it| !blocked.contains(it)) {
                    want(preview, MAX_PREVIEW_BYTES as u64);
                }
            }
        }
        Ok(wanted)
    }
}

struct Pictured {
    hash: BlobHash,
    preview: Option<BlobHash>,
    size: u64,
    choice: Choice,
}

impl Pictured {
    fn read(row: &rusqlite::Row) -> Result<Pictured, rusqlite::Error> {
        Ok(Pictured {
            hash: BlobHash(row.get(0)?),
            preview: row.get::<_, Option<_>>(1)?.map(BlobHash),
            size: u64::try_from(row.get::<_, i64>(2)?).unwrap_or(u64::MAX),
            choice: choice(row.get(3)?),
        })
    }
}
