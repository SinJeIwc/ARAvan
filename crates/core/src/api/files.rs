//! Files, the way the interface sees them.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aravan_protocol::{Attachment, BlobHash, Body, ChannelId, EventId, MAX_ATTACHMENTS};

use image::DynamicImage;
use sha2::{Digest, Sha256};

use super::{Core, CoreError};
use crate::files::{
    Attached, Automatic, Choice, Danger, Facts, FileState, Held, MAX_PREVIEW_BYTES, PICTURES,
    Preview, Shelf, Washed, clean_name, cover, drawn, facts, look, preview, save, shrink,
};
use crate::journal::Journal;
use crate::net::blocking;

/// Larger pictures are only offered as files.
const MAX_PICTURE_BYTES: u64 = 50 * 1024 * 1024;

impl Core {
    /// Like [`Core::send`], with files. Copies of them stay here, so that
    /// friends can get them later.
    pub async fn send_files(
        &self,
        channel: ChannelId,
        text: &str,
        reply_to: Option<EventId>,
        files: Vec<PathBuf>,
    ) -> Result<EventId, CoreError> {
        if files.len() > MAX_ATTACHMENTS {
            return Err(CoreError::TooManyFiles);
        }
        // Without this the copies would be deleted before the message is
        // written.
        let mut held = vec![];
        let sent = async {
            let mut attachments = vec![];
            for path in files {
                attachments.push(self.attach(path, &mut held).await?);
            }
            self.send_with(channel, text, reply_to, attachments).await
        };
        let sent = sent.await;
        drop(held);
        if sent.is_err() {
            self.node.files().look_again();
        }
        sent
    }

    async fn attach(&self, path: PathBuf, held: &mut Vec<Held>) -> Result<Attachment, CoreError> {
        let shelf = self.node.files().shelf.clone();
        let washes = self.washes().await?;
        let Prepared {
            attachment,
            danger,
            holds,
        } = blocking(move || prepare(&shelf, &path, washes)).await?;
        held.extend(holds);
        let (hash, now_ms) = (attachment.hash, self.node.now_ms());
        let keep = move |journal: &mut Journal| {
            if journal.is_blocked(&hash)? {
                return Ok(false);
            }
            journal.choose_file(&hash, Choice::Keep, now_ms)?;
            journal.file_came(&hash, danger, now_ms)?;
            Ok(true)
        };
        match self.read(keep).await? {
            true => Ok(attachment),
            false => Err(CoreError::FileBlocked),
        }
    }

    /// [`CoreEvent::File`](crate::CoreEvent::File) and
    /// [`CoreEvent::Files`](crate::CoreEvent::Files) tell when to ask again.
    pub fn file(&self, file: BlobHash) -> FileState {
        self.node.files().state(&file)
    }

    /// Asks for a file, or lets it be deleted here.
    pub async fn choose_file(&self, file: BlobHash, choice: Choice) -> Result<(), CoreError> {
        let now_ms = self.node.now_ms();
        let choose = move |journal: &mut Journal| {
            let is_asked = matches!(choice, Choice::Keep | Choice::Asked);
            if is_asked && journal.is_blocked(&file)? {
                return Ok(false);
            }
            journal.choose_file(&file, choice, now_ms)?;
            Ok(true)
        };
        if !self.read(choose).await? {
            return Err(CoreError::FileBlocked);
        }
        self.node.files().look_again();
        Ok(())
    }

    /// What was found in a file when it came, whatever its name says.
    pub async fn danger_inside(&self, file: BlobHash) -> Result<Option<Danger>, CoreError> {
        self.read(move |journal| journal.danger_inside(&file)).await
    }

    /// Where to see what antiviruses think of this file. The link has only its
    /// hash, the file itself goes nowhere.
    pub async fn virustotal_link(&self, file: BlobHash) -> Result<String, CoreError> {
        let shelf = self.node.files().shelf.clone();
        if shelf.size(&file).is_none() {
            return Err(CoreError::NoFile);
        }
        let sum = blocking(move || {
            let mut hasher = Sha256::new();
            io::copy(&mut shelf.read(&file)?, &mut HashWriter(&mut hasher))?;
            Ok::<_, io::Error>(hasher.finalize())
        });
        let sum: String = sum.await?.iter().map(|b| format!("{b:02x}")).collect();
        Ok(format!("https://www.virustotal.com/gui/file/{sum}"))
    }

    /// The bytes of a picture, `None` if it is not here or not a picture.
    pub async fn show_file(&self, file: BlobHash) -> Result<Option<Vec<u8>>, CoreError> {
        let shelf = self.node.files().shelf.clone();
        if shelf.size(&file).is_none() {
            return Ok(None);
        }
        let picture = move || {
            let picture = picture(&mut shelf.read(&file)?)?;
            Ok::<_, io::Error>(picture.and_then(drawn))
        };
        let Some(picture) = blocking(picture).await? else {
            return Ok(None);
        };
        let now_ms = self.node.now_ms();
        self.read(move |journal| journal.file_used(&file, now_ms))
            .await?;
        Ok(Some(picture))
    }

    /// Puts a copy into a folder and returns where it is. Nothing ever opens
    /// it but the person.
    pub async fn save_file(&self, file: &Attached, folder: &Path) -> Result<PathBuf, CoreError> {
        let shelf = self.node.files().shelf.clone();
        if shelf.size(&file.hash).is_none() {
            return Err(CoreError::NoFile);
        }
        let (hash, name, folder) = (file.hash, file.name.clone(), folder.to_path_buf());
        let saved = blocking(move || save(&mut shelf.read(&hash)?, &folder, &name)).await?;
        let now_ms = self.node.now_ms();
        self.read(move |journal| journal.file_used(&hash, now_ms))
            .await?;
        Ok(saved)
    }

    /// Everyone deletes this file and does not pass it on any more, even if it
    /// is sent again. Only for admins.
    pub async fn block_file(&self, hash: BlobHash) -> Result<(), CoreError> {
        self.write(None, Body::FileBlock { hash }).await?;
        Ok(())
    }

    /// How many bytes files take here now. What has come only in part is not
    /// counted.
    pub fn files_size(&self) -> u64 {
        self.node.files().shelf.all()
    }

    /// How many bytes files may take here.
    pub async fn file_limit(&self) -> Result<u64, CoreError> {
        self.read(|journal| journal.file_limit()).await
    }

    pub async fn set_file_limit(&self, bytes: u64) -> Result<(), CoreError> {
        self.read(move |journal| journal.set_file_limit(bytes))
            .await?;
        self.node.files().look_again();
        Ok(())
    }

    /// Which files come here without being asked for. Those that are here stay.
    pub async fn automatic(&self) -> Result<Automatic, CoreError> {
        self.read(|journal| journal.automatic()).await
    }

    pub async fn set_automatic(&self, what: Automatic) -> Result<(), CoreError> {
        self.read(move |journal| journal.set_automatic(what))
            .await?;
        self.node.files().look_again();
        Ok(())
    }

    /// Whether a photo or a video forgets where it was taken when it is sent.
    /// What is on the disk of the person stays as it is.
    pub async fn washes(&self) -> Result<bool, CoreError> {
        self.read(|journal| journal.washes()).await
    }

    pub async fn set_washes(&self, washes: bool) -> Result<(), CoreError> {
        self.read(move |journal| journal.set_washes(washes)).await
    }
}

struct HashWriter<'a>(&'a mut Sha256);

impl io::Write for HashWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct Prepared {
    attachment: Attachment,
    danger: Option<Danger>,
    holds: Vec<Held>,
}

fn prepare(shelf: &Arc<Shelf>, path: &Path, washes: bool) -> Result<Prepared, CoreError> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let name = clean_name(&name);
    let copied = copy(shelf, path, name.clone(), washes);
    copied.map_err(|e| CoreError::BadFile(name, e))
}

fn copy(shelf: &Arc<Shelf>, path: &Path, name: String, washes: bool) -> io::Result<Prepared> {
    if !std::fs::metadata(path)?.is_file() {
        return Err(io::ErrorKind::IsADirectory.into());
    }
    let mut file = File::open(path)?;
    let mut facts = facts(&mut file, &name)?;
    if !washes {
        facts.place.clear();
    }
    file.rewind()?;
    let held = shelf.add(&mut Washed::new(file, facts.place.clone()))?;
    let look = look(&mut shelf.read(&held.hash)?)?;
    let mut attachment = Attachment {
        hash: held.hash,
        name,
        size: held.size,
        mime: look.mime.into(),
        preview: None,
        pixels: None,
    };
    let mut holds = vec![held];
    let mut file = shelf.read(&attachment.hash)?;
    if let Some(small) = small_copy(&mut file, Some(path), &facts)? {
        let small = put_small_copy(shelf, &mut attachment, &small.picture, small.pixels)?;
        holds.extend(small);
    }
    Ok(Prepared {
        attachment,
        danger: look.danger,
        holds,
    })
}

/// What friends see of a picture or a film before it has come. A film needs to
/// be somewhere under its own name, because the system looks at that too.
pub(super) fn small_copy(
    file: &mut File,
    path: Option<&Path>,
    facts: &Facts,
) -> io::Result<Option<Preview>> {
    if !facts.has_film {
        return Ok(picture(file)?.and_then(|picture| preview(&picture)));
    }
    let cover = path.and_then(cover).map(DynamicImage::into_rgb8);
    Ok(cover.and_then(|cover| {
        let pixels = cover.dimensions();
        shrink(&cover.into(), pixels)
    }))
}

/// Puts a small copy next to its picture, unless the picture is small itself.
pub(super) fn put_small_copy(
    shelf: &Arc<Shelf>,
    of: &mut Attachment,
    picture: &[u8],
    pixels: (u32, u32),
) -> io::Result<Option<Held>> {
    of.pixels = Some(pixels);
    // A window cannot draw this one as it is.
    let is_drawn = PICTURES.contains(&&of.mime[..]) && of.mime != "image/heic";
    if is_drawn && of.size <= MAX_PREVIEW_BYTES as u64 {
        return Ok(None);
    }
    let held = shelf.add(&mut &picture[..])?;
    of.preview = Some(held.hash);
    Ok(Some(held))
}

fn picture(file: &mut File) -> io::Result<Option<Vec<u8>>> {
    if file.seek(SeekFrom::End(0))? > MAX_PICTURE_BYTES {
        return Ok(None);
    }
    file.rewind()?;
    if !PICTURES.contains(&look(file)?.mime) {
        return Ok(None);
    }
    file.rewind()?;
    let mut bytes = vec![];
    file.read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}
