//! The album of the group: events and photos.

use std::collections::HashSet;
use std::fs::File;
use std::io::{self, Seek};
use std::path::PathBuf;
use std::sync::Arc;

use aravan_protocol::{
    Attachment, BlobHash, Body, ChannelId, ChannelKind, ChannelLook, Cover, EventId, StoryCard,
    Taken, UserId,
};

use super::files::{put_small_copy, small_copy};
use super::{Core, CoreError, named};
use crate::album::Album;
use crate::files::{
    Facts, Held, Keeping, Shelf, Washed, clean_name, danger_of_name, facts, look, preview,
};
use crate::identity::Identity;
use crate::journal::Journal;
use crate::net::{AlbumSize, blocking};

/// Where a photo is taken from.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Source {
    Disk(PathBuf),
    /// Somebody has sent it to the chat, and it has come.
    Here(BlobHash),
}

/// A photo or a video that may go into the album. Nothing of it is written
/// down yet.
#[derive(Clone, Debug)]
pub struct Shot {
    pub source: Source,
    pub name: String,
    pub mime: String,
    pub facts: Facts,
    pub size: u64,
    /// A small copy, `None` if nobody here knows how to draw it.
    pub preview: Option<Arc<[u8]>>,
    /// Width and height of the big one.
    pub pixels: Option<(u32, u32)>,
}

impl Core {
    /// There can be only one album.
    pub async fn create_stories(&self) -> Result<ChannelId, CoreError> {
        let (kind, look) = (ChannelKind::Stories, ChannelLook::default());
        self.add_channel("Истории", kind, look).await
    }

    /// `None` until somebody creates it.
    pub async fn album(&self) -> Result<Option<Album>, CoreError> {
        let me = self.user();
        self.read(move |journal| journal.album(&me)).await
    }

    pub async fn add_story(&self, card: StoryCard) -> Result<EventId, CoreError> {
        let name = named(&card.name)?;
        self.put(Body::StoryCreate(StoryCard { name, ..card }))
            .await
    }

    /// Writes only what differs.
    pub async fn change_story(&self, story: EventId, card: StoryCard) -> Result<(), CoreError> {
        let name = named(&card.name)?;
        let card = StoryCard { name, ..card };
        let album = self.album().await?.ok_or(CoreError::NoStories)?;
        let known = album.stories.iter().find(|known| known.id == story);
        if known.ok_or(CoreError::Unknown)?.card != card {
            let target = story;
            self.put(Body::StoryEdit { target, card }).await?;
        }
        Ok(())
    }

    /// Its photos stay in the album.
    pub async fn delete_story(&self, story: EventId) -> Result<(), CoreError> {
        self.put(Body::StoryDelete { target: story }).await?;
        Ok(())
    }

    /// What everybody sees on the event from now on. `photo` is the one that the
    /// picture was cut out of: if it is deleted, the cover goes with it.
    pub async fn set_cover(
        &self,
        story: EventId,
        picture: Vec<u8>,
        photo: Option<EventId>,
    ) -> Result<(), CoreError> {
        let shelf = self.node.files().shelf.clone();
        let put = move || {
            let small = preview(&picture).ok_or(CoreError::NotAPicture)?;
            Ok::<_, CoreError>(shelf.add(&mut &small.picture[..])?)
        };
        // Until the event is written, only this says that it is needed.
        let held = blocking(put).await?;
        let cover = Some(Cover {
            picture: held.hash,
            photo,
        });
        let target = story;
        let written = self.put(Body::StoryCover { target, cover }).await;
        drop(held);
        if written.is_err() {
            self.node.files().look_again();
        }
        written.map(drop)
    }

    /// The photos of the event lie on it again.
    pub async fn drop_cover(&self, story: EventId) -> Result<(), CoreError> {
        let (target, cover) = (story, None);
        self.put(Body::StoryCover { target, cover }).await?;
        Ok(())
    }

    /// Looks at a file that a person wants to put into the album.
    pub async fn examine(&self, source: Source) -> Result<Shot, CoreError> {
        let shelf = self.node.files().shelf.clone();
        let Source::Here(hash) = source else {
            return blocking(move || examine(&shelf, source, None)).await;
        };
        let sent = self.read(move |journal| journal.sent_file(&hash)).await?;
        let sent = sent.filter(|_| shelf.size(&hash).is_some());
        let sent = sent.ok_or(CoreError::NoFile)?;
        blocking(move || examine(&shelf, source, Some(sent))).await
    }

    /// Puts it into the album, into an event or into none. If it is there
    /// already, it stays as it is. To be told afterwards that a friend was
    /// photographed at home is no fun, so `wash` takes the place out.
    pub async fn add_photo(
        &self,
        shot: &Shot,
        story: Option<EventId>,
        taken: Taken,
        wash: bool,
    ) -> Result<EventId, CoreError> {
        let (shelf, shot) = (self.node.files().shelf.clone(), shot.clone());
        let seconds = shot.facts.seconds;
        let added = async {
            // Until the event is written, only this says that they are needed.
            let (file, _held) = blocking(move || copy(&shelf, &shot, wash)).await?;
            self.add_copied(file, story, taken, seconds).await
        };
        let added = added.await;
        if added.is_err() {
            self.node.files().look_again();
        }
        added
    }

    async fn add_copied(
        &self,
        file: Attachment,
        story: Option<EventId>,
        taken: Taken,
        seconds: Option<u32>,
    ) -> Result<EventId, CoreError> {
        let hash = file.hash;
        if self.read(move |journal| journal.is_blocked(&hash)).await? {
            return Err(CoreError::FileBlocked);
        }
        let album = self.album().await?.ok_or(CoreError::NoStories)?;
        let mut photos = album.photos.iter();
        if let Some(same) = photos.find(|it| (it.story, it.file.hash) == (story, hash)) {
            return Ok(same.id);
        }
        let photo = Body::PhotoAdd {
            story,
            file,
            taken,
            seconds,
        };
        self.write(Some(album.channel), photo).await
    }

    /// Where each of them is and when it was taken. Writes only what differs,
    /// all of it or nothing.
    pub async fn change_photos(
        &self,
        photos: Vec<(EventId, Option<EventId>, Taken)>,
    ) -> Result<(), CoreError> {
        let find = move |journal: &mut Journal| {
            let mut changes = vec![];
            for (target, story, taken) in photos {
                let Some((channel, photo)) = journal.photo(&target)? else {
                    return Ok(None);
                };
                if (photo.story, photo.taken) != (story, taken) {
                    let change = Body::PhotoEdit {
                        target,
                        story,
                        taken,
                    };
                    changes.push((channel, change));
                }
            }
            Ok(Some(changes))
        };
        let changes = self.read(find).await?.ok_or(CoreError::Unknown)?;
        let Some((channel, _)) = changes.first() else {
            return Ok(());
        };
        let channel = *channel;
        let changes = changes.into_iter().map(|(_, change)| change).collect();
        let change = move |journal: &mut Journal, identity: &Identity, now_ms| {
            journal.write_all(identity, None, Some(channel), changes, now_ms)
        };
        self.node.write_with(change).await?;
        Ok(())
    }

    /// It disappears at everyone.
    pub async fn delete_photo(&self, photo: EventId) -> Result<(), CoreError> {
        let found = self.read(move |journal| journal.photo(&photo)).await?;
        let (channel, _) = found.ok_or(CoreError::Unknown)?;
        let deleted = Body::PhotoDelete { target: photo };
        self.write(Some(channel), deleted).await?;
        Ok(())
    }

    /// Moves our photos out of an album that nobody sees into the one that
    /// everybody does. Returns how many there were.
    pub async fn gather_strays(&self) -> Result<usize, CoreError> {
        let gather = |journal: &mut Journal, identity: &Identity, now_ms| {
            journal.gather_strays(identity, now_ms)
        };
        let written = self.node.write_with(gather).await?.into_iter();
        let moved = written.filter(|event| event.content.kind == "photo.delete");
        Ok(moved.count())
    }

    /// What this computer keeps of the album. The others do not know it.
    pub async fn keeping(&self) -> Result<Keeping, CoreError> {
        self.read(|journal| journal.keeping()).await
    }

    /// With small copies the originals go as soon as two others keep them.
    pub async fn set_keeping(&self, keeping: Keeping) -> Result<(), CoreError> {
        self.read(move |journal| journal.set_keeping(keeping))
            .await?;
        self.node.files().look_again();
        Ok(())
    }

    /// How much of it is here. It is a part of [`Core::files_size`].
    pub fn album_size(&self) -> AlbumSize {
        let files = self.node.files();
        files.album.size(&files.shelf)
    }

    /// Who of those that are online has this file and is not going to delete
    /// it. Another computer of the person counts too.
    pub async fn keepers(&self, file: BlobHash) -> HashSet<UserId> {
        self.node.keepers(file).await
    }

    /// Writes something about the album as a whole.
    async fn put(&self, body: Body) -> Result<EventId, CoreError> {
        let album = self.read(|journal| journal.stories_channel()).await?;
        let album = album.ok_or(CoreError::NoStories)?;
        self.write(Some(album.id), body).await
    }
}

/// `sent` is what is known about a file from the chat.
fn examine(
    shelf: &Shelf,
    source: Source,
    sent: Option<(String, Option<BlobHash>)>,
) -> Result<Shot, CoreError> {
    let (name, sent_preview) = sent.unwrap_or_else(|| (name_of(&source), None));
    let name = clean_name(&name);
    let bad = |e| CoreError::BadFile(name.clone(), e);
    let mut file = open(shelf, &source).map_err(bad)?;
    let mime = look(&mut file).map_err(bad)?.mime;
    let facts = facts(&mut file, &name).map_err(bad)?;
    if !is_shot(&name, mime, &facts) {
        return Err(CoreError::NotAPhoto(name));
    }
    let small = match (&source, sent_preview) {
        (Source::Here(_), Some(small)) if facts.has_film => {
            shelf.read(&small).ok().and_then(|mut small| {
                let mut bytes = vec![];
                io::Read::read_to_end(&mut small, &mut bytes).ok()?;
                preview(&bytes)
            })
        }
        (Source::Disk(path), _) => small_copy(&mut file, Some(path), &facts).map_err(bad)?,
        (Source::Here(_), _) => small_copy(&mut file, None, &facts).map_err(bad)?,
    };
    let size = file.metadata().map_err(bad)?.len();
    let small = small.map(|small| (small.picture.into(), small.pixels));
    let (preview, pixels) = small.unzip();
    Ok(Shot {
        source,
        name,
        mime: mime.into(),
        facts,
        size,
        preview,
        pixels,
    })
}

/// Puts a photo on the shelf together with its small copy.
fn copy(shelf: &Arc<Shelf>, shot: &Shot, wash: bool) -> Result<(Attachment, Vec<Held>), CoreError> {
    let bad = |e| CoreError::BadFile(shot.name.clone(), e);
    let mut file = open(shelf, &shot.source).map_err(bad)?;
    // The person may have changed it while looking at the others.
    let mut now = facts(&mut file, &shot.name).map_err(bad)?;
    if !wash {
        now.place.clear();
    }
    file.rewind().map_err(bad)?;
    let held = shelf.add(&mut Washed::new(file, now.place.clone()));
    let held = held.map_err(bad)?;
    let mime = shelf.read(&held.hash).and_then(|mut file| look(&mut file));
    let mime = mime.map_err(bad)?.mime;
    if !is_shot(&shot.name, mime, &now) {
        return Err(CoreError::NotAPhoto(shot.name.clone()));
    }
    let mut attachment = Attachment {
        hash: held.hash,
        name: shot.name.clone(),
        size: held.size,
        mime: mime.into(),
        preview: None,
        pixels: None,
    };
    let mut held = vec![held];
    if let Some((picture, pixels)) = shot.preview.as_deref().zip(shot.pixels) {
        let small = put_small_copy(shelf, &mut attachment, picture, pixels);
        held.extend(small.map_err(bad)?);
    }
    Ok((attachment, held))
}

fn name_of(source: &Source) -> String {
    match source {
        Source::Disk(path) => path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into(),
        Source::Here(_) => String::new(),
    }
}

fn open(shelf: &Shelf, source: &Source) -> io::Result<File> {
    match source {
        Source::Disk(path) if !std::fs::metadata(path)?.is_file() => {
            Err(io::ErrorKind::IsADirectory.into())
        }
        Source::Disk(path) => File::open(path),
        Source::Here(hash) => shelf.read(hash),
    }
}

/// Whether there is something to see, and nothing that would be opened as a
/// program.
fn is_shot(name: &str, mime: &str, facts: &Facts) -> bool {
    let is_seen = facts.has_film || mime.starts_with("image/");
    is_seen && danger_of_name(name).is_none()
}
