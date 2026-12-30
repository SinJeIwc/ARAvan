//! The album of the group: events and what was photographed there.

use std::collections::HashSet;
use std::collections::hash_map::{Entry, HashMap};

use aravan_protocol::{
    Attachment, BlobHash, Body, ChannelId, ChannelKind, Cover, EventId, Hlc, StoryCard, Taken,
    UserId, VerifiedEvent,
};
use rusqlite::{Row, params};

use crate::files::Attached;
use crate::journal::{Journal, JournalError};
use crate::store::{RARE, Store, StoreError, Stored, clamp, key_of};
use crate::view::{Channel, clean_line};

/// Something that has happened to the friends.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Story {
    pub id: EventId,
    pub author: UserId,
    pub card: StoryCard,
    /// Instead of the usual one.
    pub cover: Option<Cover>,
    pub made_ms: u64,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Photo {
    pub id: EventId,
    pub author: UserId,
    /// When it was put into the album.
    pub at: Hlc,
    /// Only an event that is there.
    pub story: Option<EventId>,
    pub file: Attached,
    pub taken: Taken,
    /// Of a video.
    pub seconds: Option<u32>,
    /// The same file in the same event once more, and who has added it. Nobody
    /// needs to see it twice, but what is done to one is done to all of them.
    pub copies: Vec<(EventId, UserId)>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Album {
    pub channel: ChannelId,
    pub muted: bool,
    pub author: UserId,
    /// In the order they were made.
    pub stories: Vec<Story>,
    /// In the order they were added.
    pub photos: Vec<Photo>,
    /// How many photos of ours are in another album, which was made without a
    /// connection at the same time and is not shown.
    pub strays: usize,
}

/// A photo with all its changes, as it lies in the table `photos`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Kept {
    pub story: Option<EventId>,
    pub file: Attachment,
    pub taken: Taken,
    pub seconds: Option<u32>,
}

/// Where a photo is not needed twice.
fn place_of(photo: &Kept) -> (Option<EventId>, BlobHash) {
    (photo.story, photo.file.hash)
}

const ACCEPTED: i64 = Stored::Accepted as i64;

impl Store {
    /// Writes down what a photo is like now, `None` if there is nothing left of
    /// it. Returns whether other files may be needed.
    fn keep_photo(&self, event: &VerifiedEvent, photo: Option<&Kept>) -> Result<bool, StoreError> {
        let forget = "DELETE FROM photos
                      WHERE photo = (SELECT rowid FROM events WHERE id = ?1)";
        let had = self.db.prepare_cached(forget)?.execute([&event.id.0[..]])?;
        let Some((photo, channel)) = photo.zip(event.content.channel) else {
            return Ok(had > 0);
        };
        let keep = "INSERT INTO photos (photo, channel, story, hash, preview, size, name, mime,
                                        wide, high, day, moment, seconds)
                    SELECT rowid, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13
                    FROM events WHERE id = ?1";
        let (day, moment) = match photo.taken {
            Taken::Unknown => (None, None),
            Taken::Day(day) => (Some(day), None),
            Taken::Moment(second) => (None, Some(second)),
        };
        self.db.prepare_cached(keep)?.execute(params![
            &event.id.0[..],
            &channel.0.0[..],
            photo.story.map(|story| story.0),
            &photo.file.hash.0[..],
            photo.file.preview.map(|hash| hash.0),
            clamp(photo.file.size),
            photo.file.name,
            photo.file.mime,
            photo.file.pixels.map(|(wide, _)| wide),
            photo.file.pixels.map(|(_, high)| high),
            day,
            moment,
            photo.seconds,
        ])?;
        Ok(true)
    }

    fn strays_in(&self, channel: &ChannelId, me: &UserId) -> Result<usize, StoreError> {
        let sql = "SELECT COUNT(*) FROM photos JOIN events ON events.rowid = photos.photo
                   WHERE photos.channel = ?1 AND events.status = ?2 AND events.author = ?3";
        let who = params![&channel.0.0[..], ACCEPTED, &me.0[..]];
        let count: i64 = self.db.query_row(sql, who, |row| row.get(0))?;
        Ok(usize::try_from(count).unwrap_or(0))
    }
}

impl Journal {
    /// The album that everybody sees: the one that was made first. There may be
    /// more of them if two friends did not see each other.
    pub fn stories_channel(&self) -> Result<Option<Channel>, JournalError> {
        Ok(self.albums()?.into_iter().next())
    }

    /// All of them, also those that are not shown.
    pub(crate) fn albums(&self) -> Result<Vec<Channel>, JournalError> {
        self.places(|kind| kind == ChannelKind::Stories)
    }

    pub fn album(&self, me: &UserId) -> Result<Option<Album>, JournalError> {
        let mut albums = self.albums()?.into_iter();
        let Some(Channel {
            id: channel, muted, ..
        }) = albums.next()
        else {
            return Ok(None);
        };
        let mut strays = 0;
        for other in albums {
            strays += self.store().strays_in(&other.id, me)?;
        }
        let made = self.store().event(&channel.0)?;
        let author = made.ok_or(StoreError::Damaged)?.0.content.author;
        let stories = self.stories(&channel)?;
        Ok(Some(Album {
            channel,
            muted,
            author,
            photos: self.photos(&channel, &stories)?,
            stories,
            strays,
        }))
    }

    pub(crate) fn stories(&self, channel: &ChannelId) -> Result<Vec<Story>, JournalError> {
        let made = format!(
            "{RARE} AND kind = 'story.create' AND channel = ?1 AND status = ?2 ORDER BY pos"
        );
        let mut stories = vec![];
        for (event, _) in self
            .store()
            .select(&made, params![&channel.0.0[..], ACCEPTED])?
        {
            let Ok(Body::StoryCreate(mut card)) = event.body() else {
                continue;
            };
            let changes = self.changes_of(&event.id)?;
            if changes
                .iter()
                .any(|body| matches!(body, Body::StoryDelete { .. }))
            {
                continue;
            }
            let mut cover = None;
            for change in changes {
                match change {
                    Body::StoryEdit { card: newer, .. } => card = newer,
                    Body::StoryCover { cover: newer, .. } => cover = newer,
                    _ => {}
                }
            }
            card.name = clean_line(&card.name);
            if let Some(chosen) = cover
                && !self.may_be_shown(&chosen)?
            {
                cover = None;
            }
            stories.push(Story {
                id: event.id,
                author: event.content.author,
                card,
                cover,
                made_ms: event.content.hlc.ms,
            });
        }
        Ok(stories)
    }

    /// A photo that is deleted or blocked must not stay on the cover.
    fn may_be_shown(&self, cover: &Cover) -> Result<bool, JournalError> {
        if self.is_blocked(&cover.picture)? {
            return Ok(false);
        }
        let Some(photo) = &cover.photo else {
            return Ok(true);
        };
        match self.photo(photo)? {
            Some((_, photo)) => Ok(!self.is_blocked(&photo.file.hash)?),
            None => Ok(false),
        }
    }

    fn photos(&self, channel: &ChannelId, stories: &[Story]) -> Result<Vec<Photo>, JournalError> {
        let mut copies: HashMap<_, Vec<_>> = HashMap::new();
        let mut photos = self.kept_photos(channel, stories)?;
        photos.retain(|(sign, photo)| match copies.entry(place_of(photo)) {
            Entry::Vacant(entry) => {
                entry.insert(vec![]);
                true
            }
            Entry::Occupied(mut entry) => {
                entry.get_mut().push((sign.id, sign.author));
                false
            }
        });
        let files = photos.iter().map(|(_, photo)| photo.file.clone());
        let files = self.attached(files.collect())?;
        let photos = photos.into_iter().zip(files);
        let photos = photos.map(|((sign, photo), file)| Photo {
            copies: copies.remove(&place_of(&photo)).unwrap_or_default(),
            id: sign.id,
            author: sign.author,
            at: sign.at,
            story: photo.story,
            file,
            taken: photo.taken,
            seconds: photo.seconds,
        });
        Ok(photos.collect())
    }

    /// Every photo that was not deleted, also one that is there twice.
    pub(crate) fn kept_photos(
        &self,
        channel: &ChannelId,
        stories: &[Story],
    ) -> Result<Vec<(Sign, Kept)>, JournalError> {
        let sql = "SELECT events.id, events.author, events.pos, photos.story, photos.hash,
                       photos.preview, photos.size, photos.name, photos.mime, photos.wide,
                       photos.high, photos.day, photos.moment, photos.seconds
                   FROM photos JOIN events ON events.rowid = photos.photo
                   WHERE photos.channel = ?1 AND events.status = ?2 ORDER BY events.pos";
        let there: HashSet<_> = stories.iter().map(|story| story.id).collect();
        let store = self.store();
        let mut query = store.db.prepare_cached(sql).map_err(StoreError::from)?;
        let rows = query.query_map(params![&channel.0.0[..], ACCEPTED], read);
        let mut photos = vec![];
        for row in rows.map_err(StoreError::from)? {
            let (sign, mut photo) = row.map_err(StoreError::from)?;
            photo.story = photo.story.filter(|story| there.contains(story));
            photos.push((sign, photo));
        }
        Ok(photos)
    }

    /// One photo with all its changes and the album it is in.
    pub(crate) fn photo(&self, id: &EventId) -> Result<Option<(ChannelId, Kept)>, JournalError> {
        let Some((event, Stored::Accepted)) = self.store().event(id)? else {
            return Ok(None);
        };
        Ok(event.content.channel.zip(self.kept_photo(&event)?))
    }

    /// To be called when something was said about this photo.
    pub(crate) fn describe_photo(&self, event: &VerifiedEvent) -> Result<bool, JournalError> {
        let photo = self.kept_photo(event)?;
        Ok(self.store().keep_photo(event, photo.as_ref())?)
    }

    fn kept_photo(&self, event: &VerifiedEvent) -> Result<Option<Kept>, JournalError> {
        let Ok(Body::PhotoAdd {
            story,
            file,
            taken,
            seconds,
        }) = event.body()
        else {
            return Ok(None);
        };
        let mut photo = Kept {
            story,
            file,
            taken,
            seconds,
        };
        for change in self.changes_of(&event.id)? {
            match change {
                Body::PhotoDelete { .. } => return Ok(None),
                Body::PhotoEdit { story, taken, .. } => {
                    (photo.story, photo.taken) = (story, taken);
                }
                _ => {}
            }
        }
        Ok(Some(photo))
    }

    fn changes_of(&self, target: &EventId) -> Result<Vec<Body>, JournalError> {
        let rest = "WHERE target = ?1 AND status = ?2 ORDER BY pos";
        let changes = self
            .store()
            .select(rest, params![&target.0[..], ACCEPTED])?;
        let changes = changes.into_iter();
        Ok(changes.filter_map(|(event, _)| event.body().ok()).collect())
    }

    /// Whether it is one of the albums, shown or not.
    pub(crate) fn is_album(&self, channel: &ChannelId) -> Result<bool, JournalError> {
        Ok(self.albums()?.iter().any(|album| album.id == *channel))
    }
}

/// Who has added a photo, and when.
pub(crate) struct Sign {
    pub id: EventId,
    pub author: UserId,
    pub at: Hlc,
}

fn read(row: &Row) -> Result<(Sign, Kept), rusqlite::Error> {
    let (at, id) = key_of(&row.get(2)?);
    let day = row.get::<_, Option<i32>>(11)?.map(Taken::Day);
    let moment = row.get::<_, Option<i64>>(12)?.map(Taken::Moment);
    let sign = Sign {
        id,
        author: UserId(row.get(1)?),
        at,
    };
    let kept = Kept {
        story: row.get::<_, Option<_>>(3)?.map(EventId),
        file: Attachment {
            hash: BlobHash(row.get(4)?),
            preview: row.get::<_, Option<_>>(5)?.map(BlobHash),
            size: u64::try_from(row.get::<_, i64>(6)?).unwrap_or(u64::MAX),
            name: row.get(7)?,
            mime: row.get(8)?,
            pixels: row.get::<_, Option<_>>(9)?.zip(row.get(10)?),
        },
        taken: day.or(moment).unwrap_or(Taken::Unknown),
        seconds: row.get(13)?,
    };
    Ok((sign, kept))
}

#[cfg(test)]
mod tests {
    use aravan_protocol::testkit::two_member_group;
    use aravan_protocol::{DeviceId, Role};
    use proptest::prelude::*;

    use super::*;
    use crate::testchat::{Chat, NOW, message};

    fn album_made(chat: &mut Chat, by_anya: bool) -> ChannelId {
        let made = Body::ChannelCreate {
            name: "Истории".into(),
            kind: ChannelKind::Stories,
        };
        ChannelId(chat.emit(by_anya, None, made))
    }

    fn card(name: &str) -> StoryCard {
        StoryCard {
            name: name.into(),
            ..StoryCard::default()
        }
    }

    fn photo(story: Option<EventId>, n: u8) -> Body {
        Body::PhotoAdd {
            story,
            file: Attachment {
                hash: BlobHash([n; 32]),
                name: format!("море {n}.jpg"),
                size: 1_000,
                mime: "image/jpeg".into(),
                preview: Some(BlobHash([n + 100; 32])),
                pixels: Some((4032, 3024)),
            },
            taken: Taken::Moment(i64::from(n) * 1_000),
            seconds: None,
        }
    }

    fn album(chat: &Chat) -> Album {
        chat.journal.album(&chat.anya.user.id()).unwrap().unwrap()
    }

    /// Of which event each photo is, by its first byte.
    fn places(album: &Album) -> Vec<(u8, Option<EventId>)> {
        let photos = album.photos.iter();
        photos.map(|it| (it.file.hash.0[0], it.story)).collect()
    }

    #[test]
    fn album_has_events_and_photos() {
        let mut chat = Chat::new();
        assert_eq!(chat.journal.album(&chat.anya.user.id()).unwrap(), None);
        let channel = album_made(&mut chat, true);
        let sea = chat.emit(false, Some(channel), Body::StoryCreate(card("Море")));
        let in_the_sea = chat.emit(true, Some(channel), photo(Some(sea), 1));
        let film = Body::PhotoAdd {
            story: None,
            file: Attachment {
                hash: BlobHash([2; 32]),
                name: "../костёр\n.mp4".into(),
                size: u64::MAX,
                mime: "video/mp4".into(),
                preview: None,
                pixels: None,
            },
            taken: Taken::Day(-5),
            seconds: Some(34),
        };
        chat.emit(false, Some(channel), film);

        let seen = album(&chat);
        assert_eq!((seen.channel, seen.author), (channel, chat.anya.user.id()));
        assert_eq!((seen.stories.len(), seen.strays), (1, 0));
        assert_eq!(
            (seen.stories[0].id, &seen.stories[0].card),
            (sea, &card("Море"))
        );
        assert_eq!(seen.stories[0].author, chat.borya.user.id());
        assert_eq!(places(&seen), [(1, Some(sea)), (2, None)]);
        let [photo, film] = &seen.photos[..] else {
            panic!("{seen:?}")
        };
        assert_eq!((photo.id, photo.author), (in_the_sea, chat.anya.user.id()));
        assert_eq!(photo.taken, Taken::Moment(1_000));
        assert_eq!(photo.file.preview, Some(BlobHash([101; 32])));
        assert_eq!(photo.file.pixels, Some((4032, 3024)));
        assert_eq!((film.taken, film.seconds), (Taken::Day(-5), Some(34)));
        assert!(!film.file.name.contains(['/', '\n']), "{}", film.file.name);
        assert!(photo.at < film.at);
        // It is not one of the channels where people talk.
        assert!(chat.journal.channels().unwrap().is_empty());
        let place = chat.journal.stories_channel().unwrap().unwrap();
        assert_eq!((place.id, &place.name[..]), (channel, "Истории"));
    }

    #[test]
    fn last_change_counts() {
        let mut chat = Chat::new();
        let channel = album_made(&mut chat, true);
        let sea = chat.emit(true, Some(channel), Body::StoryCreate(card("Море")));
        let hills = chat.emit(true, Some(channel), Body::StoryCreate(card("Горы")));
        let first = chat.emit(false, Some(channel), photo(Some(sea), 1));
        for (story, day) in [(None, 7), (Some(hills), 9)] {
            let moved = Body::PhotoEdit {
                target: first,
                story,
                taken: Taken::Day(day),
            };
            chat.emit(false, Some(channel), moved);
        }
        let newer = Body::StoryEdit {
            target: hills,
            card: StoryCard {
                day: Some(3),
                ..card("Алтай")
            },
        };
        chat.emit(true, Some(channel), newer);
        let seen = album(&chat);
        assert_eq!(places(&seen), [(1, Some(hills))]);
        assert_eq!(seen.photos[0].taken, Taken::Day(9));
        let names = seen.stories.iter().map(|s| (&s.card.name[..], s.card.day));
        let names: Vec<_> = names.collect();
        assert_eq!(names, [("Море", None), ("Алтай", Some(3))]);
    }

    #[test]
    fn last_cover_counts_while_its_photo_is_there() {
        let mut chat = Chat::new();
        let channel = album_made(&mut chat, true);
        let sea = chat.emit(false, Some(channel), Body::StoryCreate(card("Море")));
        let first = chat.emit(true, Some(channel), photo(Some(sea), 1));
        let of = |n: u8, photo| Cover {
            picture: BlobHash([n; 32]),
            photo,
        };
        let choose = |chat: &mut Chat, by_anya, cover| {
            let body = Body::StoryCover { target: sea, cover };
            chat.emit(by_anya, Some(channel), body);
            assert!(chat.journal.files_changed());
            album(chat).stories[0].cover
        };
        let (own, cut) = (Some(of(50, None)), Some(of(51, Some(first))));
        assert_eq!(album(&chat).stories[0].cover, None);
        assert_eq!(choose(&mut chat, false, own), own);
        // Anya is an admin.
        assert_eq!(choose(&mut chat, true, cut), cut);
        chat.emit(true, Some(channel), Body::PhotoDelete { target: first });
        assert_eq!(album(&chat).stories[0].cover, None, "nobody wants it seen");
        assert_eq!(choose(&mut chat, false, own), own);
        assert_eq!(choose(&mut chat, false, None), None);

        let other = chat.emit(false, Some(channel), photo(Some(sea), 2));
        let cut = Some(of(52, Some(other)));
        assert_eq!(choose(&mut chat, false, cut), cut);
        let hash = BlobHash([2; 32]);
        chat.emit(true, None, Body::FileBlock { hash });
        assert_eq!(album(&chat).stories[0].cover, None);
    }

    #[test]
    fn photos_of_a_deleted_story_stay() {
        let mut chat = Chat::new();
        let channel = album_made(&mut chat, true);
        let sea = chat.emit(true, Some(channel), Body::StoryCreate(card("Море")));
        chat.emit(false, Some(channel), photo(Some(sea), 1));
        chat.emit(true, Some(channel), Body::StoryDelete { target: sea });
        // Whoever has added it did not know.
        chat.emit(false, Some(channel), photo(Some(sea), 2));
        let seen = album(&chat);
        assert_eq!(seen.stories, []);
        assert_eq!(places(&seen), [(1, None), (2, None)]);
    }

    #[test]
    fn second_stories_wait_to_be_moved() {
        let mut chat = Chat::new();
        let first = album_made(&mut chat, true);
        let second = album_made(&mut chat, false);
        chat.emit(false, Some(second), photo(None, 1));
        chat.emit(false, Some(second), photo(None, 2));
        chat.emit(true, Some(first), photo(None, 3));
        let seen = album(&chat);
        assert_eq!((seen.channel, seen.strays), (first, 0));
        assert_eq!(places(&seen), [(3, None)]);
        let borya = chat.borya.user.id();
        assert_eq!(chat.journal.album(&borya).unwrap().unwrap().strays, 2);
        // Without the first one the second is the one that counts.
        chat.emit(true, Some(first), Body::ChannelDelete);
        let seen = album(&chat);
        assert_eq!(
            (seen.channel, places(&seen)),
            (second, vec![(1, None), (2, None)])
        );
    }

    #[test]
    fn same_photo_is_shown_once() {
        let mut chat = Chat::new();
        let channel = album_made(&mut chat, true);
        let sea = chat.emit(true, Some(channel), Body::StoryCreate(card("Море")));
        let first = chat.emit(false, Some(channel), photo(Some(sea), 1));
        let second = chat.emit(true, Some(channel), photo(Some(sea), 1));
        // Somebody else may want it in another place.
        chat.emit(true, Some(channel), photo(None, 1));
        let seen = album(&chat);
        assert_eq!(places(&seen), [(1, Some(sea)), (1, None)]);
        assert_eq!(seen.photos[0].id, first);
        // Whoever deletes it has to know about both.
        assert_eq!(seen.photos[0].copies, [(second, chat.anya.user.id())]);
        assert_eq!(seen.photos[1].copies, []);
        // When the first one goes, the second is still there.
        chat.emit(false, Some(channel), Body::PhotoDelete { target: first });
        let seen = album(&chat);
        assert_eq!(places(&seen), [(1, Some(sea)), (1, None)]);
        assert_eq!(
            (seen.photos[0].id, seen.photos[0].copies.len()),
            (second, 0)
        );
    }

    /// The computers of two friends speak at their own pace.
    #[test]
    fn files_of_a_photo_that_came_before_the_album_are_needed() {
        let mut chat = Chat::new();
        let channel = album_made(&mut chat, true);
        chat.emit(false, Some(channel), photo(None, 1));
        let group = chat.journal.group();
        let store = Store::open_in_memory().unwrap();
        let mut friend = Journal::empty(store, group, DeviceId([0xEE; 32])).unwrap();
        let missing = friend.have().missing_from(chat.journal.have());
        let events = chat.journal.outgoing(&missing).unwrap();
        let (last, first): (Vec<_>, Vec<_>) = events.into_iter().partition(|id| *id == channel.0);
        let mut give = |ids: &[EventId]| {
            let events = chat.journal.load(ids).unwrap();
            assert!(!friend.receive(events, NOW).unwrap().incomplete);
            let album = friend.album(&chat.anya.user.id()).unwrap();
            (
                friend.files_changed(),
                album.map(|album| album.photos.len()),
            )
        };
        assert_eq!(give(&first), (true, None));
        assert_eq!(give(&last), (true, Some(1)));
    }

    #[test]
    fn photo_in_a_chat_channel_is_nothing() {
        let mut chat = Chat::new();
        let channel = album_made(&mut chat, true);
        let talk = Body::ChannelCreate {
            name: "общий".into(),
            kind: ChannelKind::Text,
        };
        let talk = ChannelId(chat.emit(true, None, talk));
        chat.emit(false, Some(talk), photo(None, 1));
        chat.emit(false, Some(channel), message("а тут не поговоришь"));
        assert_eq!(album(&chat).photos, []);
        assert_eq!(chat.journal.messages(&talk, None, 9).unwrap(), []);
        assert!(
            chat.journal
                .unread(&chat.anya.user.id())
                .unwrap()
                .is_empty()
        );
    }

    /// Only a photo is deleted like a photo, and only an event like an event.
    #[test]
    fn deletion_of_another_kind_changes_nothing() {
        let mut chat = Chat::new();
        let channel = album_made(&mut chat, true);
        let sea = chat.emit(true, Some(channel), Body::StoryCreate(card("Море")));
        let first = chat.emit(true, Some(channel), photo(Some(sea), 1));
        for wrong in [
            Body::MessageDelete { target: first },
            Body::StoryDelete { target: first },
            Body::PhotoDelete { target: sea },
            Body::MessageDelete { target: sea },
        ] {
            chat.emit(true, Some(channel), wrong);
        }
        let seen = album(&chat);
        assert_eq!(
            (places(&seen), seen.stories.len()),
            (vec![(1, Some(sea))], 1)
        );
    }

    #[test]
    fn photos_are_counted_as_new() {
        let mut chat = Chat::new();
        let channel = album_made(&mut chat, true);
        let new = |chat: &Chat| {
            let unread = chat.journal.unread(&chat.anya.user.id()).unwrap();
            unread.get(&channel).map_or(0, |unread| unread.messages)
        };
        chat.emit(true, Some(channel), photo(None, 1));
        assert_eq!(new(&chat), 0, "her own");
        chat.emit(false, Some(channel), photo(None, 2));
        let gone = chat.emit(false, Some(channel), photo(None, 3));
        let seen = chat.emit(false, Some(channel), photo(None, 4));
        assert_eq!(new(&chat), 3);
        chat.emit(false, Some(channel), Body::PhotoDelete { target: gone });
        assert_eq!(new(&chat), 2);
        chat.emit(false, Some(channel), photo(None, 5));
        chat.journal.mark_read_up_to(&seen).unwrap();
        assert_eq!(new(&chat), 1);

        // What another computer of the person would hear and do.
        let me = chat.anya.user.id();
        let marks = chat.journal.read_marks(&me).unwrap();
        let [(mark, _)] = &marks[..] else {
            panic!("{marks:?}")
        };
        assert_eq!((mark.channel, mark.until.1), (channel, seen));
        chat.journal.mark_read(&channel).unwrap();
        assert_eq!(new(&chat), 0);
        let mut other = Chat::new();
        other.give(&chat.all());
        assert_eq!(new(&other), 4 - 1);
        assert!(
            other
                .journal
                .read_elsewhere(&me, std::slice::from_ref(mark))
                .unwrap()
        );
        assert_eq!(new(&other), 1);
    }

    /// The photos of Borya in the table, and his right to add them, come and go
    /// together.
    #[test]
    fn photos_go_with_the_right_to_add_them() {
        let mut chat = Chat::new();
        let channel = album_made(&mut chat, true);
        chat.emit(false, Some(channel), photo(None, 1));
        assert_eq!(album(&chat).photos.len(), 1);
        let early = chat.borya.user.id();
        let role = Body::MemberSuspend {
            user: early,
            suspended: true,
            seen: chat.journal.seen(&early),
        };
        chat.emit(true, None, role);
        chat.emit(false, Some(channel), photo(None, 2));
        assert_eq!(places(&album(&chat)), [(1, None)]);
        assert_eq!(chat.journal.timeline().members()[&early].role, Role::Member);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(24))]
        #[test]
        fn album_is_the_same_in_any_order(steps in proptest::collection::vec((any::<bool>(), 0u8..8, any::<prop::sample::Index>()), 1..40),
                                          keys in proptest::collection::vec(any::<u32>(), 60)) {
            let mut chat = Chat::new();
            let mut events = two_member_group().3;
            let mut channels = vec![album_made(&mut chat, true)];
            let (mut stories, mut photos) = (vec![], vec![]);
            for (n, (by_anya, what, index)) in (0u8..).zip(&steps) {
                let some = |ids: &[EventId]| (!ids.is_empty()).then(|| *index.get(ids));
                let channel = channels[index.index(channels.len())];
                let body = match what {
                    0 => Body::StoryCreate(card(&format!("событие {n}"))),
                    1 if some(&stories).is_some() => Body::StoryDelete { target: some(&stories).unwrap() },
                    2 if some(&stories).is_some() => Body::StoryEdit { target: some(&stories).unwrap(), card: card("новое") },
                    3 if some(&photos).is_some() => Body::PhotoDelete { target: some(&photos).unwrap() },
                    4 if some(&photos).is_some() => Body::PhotoEdit { target: some(&photos).unwrap(), story: some(&stories), taken: Taken::Day(n.into()) },
                    5 if channels.len() < 3 => {
                        channels.push(album_made(&mut chat, *by_anya));
                        continue;
                    }
                    6 if some(&stories).is_some() => Body::StoryCover {
                        target: some(&stories).unwrap(),
                        cover: Some(Cover { picture: BlobHash([n; 32]), photo: some(&photos) }),
                    },
                    _ => photo(some(&stories), n % 5),
                };
                let is_photo = matches!(body, Body::PhotoAdd { .. });
                let is_story = matches!(body, Body::StoryCreate(_));
                let id = chat.emit(*by_anya, Some(channel), body);
                if is_photo { photos.push(id); }
                if is_story { stories.push(id); }
            }
            events.extend(chat.all().into_iter().skip(events.len()));
            let expected = album(&chat);

            let mut order: Vec<_> = (0..events.len()).collect();
            order.sort_by_key(|n| (keys[n % keys.len()], *n));
            let store = Store::open_in_memory().unwrap();
            let mut other = Journal::empty(store, chat.group, DeviceId([0xEE; 32])).unwrap();
            // Whatever comes after a gap is asked for again.
            for _ in 0..events.len() {
                for n in &order {
                    other.receive(vec![events[*n].raw.clone()], NOW).unwrap();
                }
                if other.have() == chat.journal.have() {
                    break;
                }
            }
            prop_assert_eq!(other.album(&chat.anya.user.id()).unwrap().unwrap(), expected);
        }
    }
}
