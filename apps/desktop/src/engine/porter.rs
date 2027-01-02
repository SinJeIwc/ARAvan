//! Carries files into the group and out of it. A film takes a while, so all of
//! this goes on by itself.

use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use aravan_core::files::{Attached, hidden};
use aravan_core::{Core, CoreError};
use aravan_protocol::{BlobHash, ChannelId, EventId};
use aravan_ui::link::{Enclosure, Then, Update};
use aravan_ui::words;
use aravan_words::explain;
use tokio::sync::Mutex;
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::JoinSet;
use tokio::time::timeout;

use super::links;
use crate::diary::{self, Diary};

/// How long the end of the program waits for what is still being carried.
const PATIENCE: Duration = Duration::from_secs(60);

/// What only the main thread can do for the engine.
pub enum Errand {
    /// Where the file is.
    Show(PathBuf),
    Open(PathBuf),
    Browse(String),
    /// Another version of the program lies in this place now.
    Restart(PathBuf),
}

/// A message with files.
pub struct Parcel {
    pub draft: u64,
    pub channel: ChannelId,
    pub text: String,
    pub reply_to: Option<EventId>,
    pub files: Vec<Enclosure>,
}

/// The window that has asked. It may be gone when the work is done.
pub type Asker = Option<UnboundedSender<Update>>;

/// What is in the downloads. The name matters as much as the file: the same
/// bytes are a program in `a.bat` and a text in `a.txt`.
type Copies = HashMap<(BlobHash, String), PathBuf>;

pub struct Porter {
    downloads: PathBuf,
    diary: Diary,
    /// Pictures without a file of their own lie here until they are sent.
    outbox: PathBuf,
    parcels: u64,
    errands: UnboundedSender<Errand>,
    saved: Arc<Mutex<Copies>>,
    works: JoinSet<Option<String>>,
}

impl Porter {
    pub fn new(
        data: &Path,
        downloads: PathBuf,
        diary: Diary,
        errands: UnboundedSender<Errand>,
    ) -> Porter {
        Porter {
            downloads,
            diary,
            outbox: data.join("outbox"),
            parcels: 0,
            errands,
            saved: Arc::default(),
            works: JoinSet::new(),
        }
    }

    /// Without the main thread there is nobody to do it.
    pub fn run(&self, errand: Errand) {
        let _ = self.errands.send(errand);
    }

    /// The program may have been stopped halfway the last time.
    pub fn clean(&self) {
        let _ = std::fs::remove_dir_all(&self.outbox);
    }

    pub fn send(&mut self, core: Arc<Core>, parcel: Parcel, asker: Asker) {
        self.parcels += 1;
        let table = Table(self.outbox.join(self.parcels.to_string()));
        self.works.spawn(async move {
            let draft = parcel.draft;
            let sent = send(&core, table, parcel).await;
            let update = sent.map(|()| Update::Sent { draft });
            report(asker, Some(draft), update)
        });
    }

    pub fn save(
        &mut self,
        core: Arc<Core>,
        file: Attached,
        folder: Option<PathBuf>,
        then: Then,
        asker: Asker,
    ) {
        let (saved, errands) = (self.saved.clone(), self.errands.clone());
        let downloads = self.downloads.clone();
        self.works.spawn(async move {
            let copied = match &folder {
                Some(folder) => core.save_file(&file, folder).await,
                None => copy_once(&core, &saved, &file, &downloads).await,
            };
            let path = match copied {
                Ok(path) => path,
                Err(e) => return report(asker, None, Err(e)),
            };
            let errand = match then {
                Then::Show => Errand::Show(path),
                Then::Open => Errand::Open(path),
                Then::Stay => {
                    let folder = path.parent().and_then(Path::file_name);
                    let folder = folder.unwrap_or_default().to_string_lossy().into_owned();
                    return report(asker, None, Ok(Update::Saved { folder }));
                }
            };
            // Without the main thread there is nobody to show it to.
            let _ = errands.send(errand);
            None
        });
    }

    /// Copies of all these files that are here go into one new folder.
    pub fn save_all(
        &mut self,
        core: Arc<Core>,
        files: Vec<Attached>,
        folder: PathBuf,
        asker: Asker,
    ) {
        self.works.spawn(async move {
            let saved = save_all(&core, files, folder).await;
            report(asker, None, saved)
        });
    }

    pub fn save_diary(&mut self, core: Arc<Core>, data: PathBuf, asker: Asker) {
        let (diary, downloads) = (self.diary.clone(), self.downloads.clone());
        let errands = self.errands.clone();
        self.works.spawn(async move {
            let story = links::story(&core, &diary, &data).await;
            match diary::save(&downloads, &story) {
                Ok(path) => {
                    diary::forget_the_crash(&data);
                    let _ = errands.send(Errand::Show(path));
                    None
                }
                Err(e) => {
                    let text = words::household::cannot_save_log(&e);
                    tell(asker, Update::Failed { draft: None, text })
                }
            }
        });
    }

    /// Says nothing if the file is what it is called. If it cannot be read,
    /// the person hears about it when they send it.
    pub fn look_inside(&mut self, path: PathBuf, asker: Asker) {
        self.works.spawn_blocking(move || {
            let danger = aravan_words::danger(hidden(&path).ok()??);
            tell(asker, Update::Disguised { path, danger })
        });
    }

    pub fn check(&mut self, core: Arc<Core>, file: BlobHash, asker: Asker) {
        let errands = self.errands.clone();
        self.works.spawn(async move {
            match core.virustotal_link(file).await {
                Ok(page) => {
                    let _ = errands.send(Errand::Browse(page));
                    None
                }
                Err(e) => report(asker, None, Err(e)),
            }
        });
    }

    /// The next work that is done, and what went wrong if there was no window
    /// to tell it to. `None` if there is nothing to do.
    pub async fn done(&mut self) -> Option<Option<String>> {
        let done = self.works.join_next().await?;
        Some(done.unwrap_or_default())
    }

    pub async fn finish(&mut self) {
        let all = async { while self.done().await.is_some() {} };
        if timeout(PATIENCE, all).await.is_err() {
            self.works.shutdown().await;
        }
    }
}

fn report(asker: Asker, draft: Option<u64>, done: Result<Update, CoreError>) -> Option<String> {
    let update = done.unwrap_or_else(|e| {
        let text = explain(&e);
        Update::Failed { draft, text }
    });
    tell(asker, update)
}

/// Returns the trouble if there is nobody to tell it to.
fn tell(asker: Asker, update: Update) -> Option<String> {
    let trouble = match &update {
        Update::Failed { text, .. } => Some(text.clone()),
        _ => None,
    };
    let is_told = asker.is_some_and(|asker| asker.send(update).is_ok());
    trouble.filter(|_| !is_told)
}

async fn send(core: &Core, table: Table, parcel: Parcel) -> Result<(), CoreError> {
    let (channel, reply_to) = (parcel.channel, parcel.reply_to);
    let files = parcel.files;
    let laid = tokio::task::spawn_blocking(move || {
        let files = table.lay_out(files)?;
        Ok((table, files))
    });
    // It only ends early when the program does.
    let laid = laid.await.unwrap_or_else(|e| Err(std::io::Error::other(e)));
    let (table, files) = laid.map_err(CoreError::Folder)?;
    let sent = core.send_files(channel, &parcel.text, reply_to, files);
    let sent = sent.await;
    drop(table);
    sent.map(|_| ())
}

/// A folder for one parcel that takes itself away.
struct Table(PathBuf);

impl Table {
    fn lay_out(&self, files: Vec<Enclosure>) -> std::io::Result<Vec<PathBuf>> {
        let mut paths = vec![];
        for (n, file) in files.into_iter().enumerate() {
            paths.push(match file {
                Enclosure::File(path) => path,
                // Two of them may have one name, so each gets its own folder.
                Enclosure::Snapshot { name, png } => self.write(n, &name, &png)?,
                Enclosure::Sound { name, ogg } => self.write(n, &name, &ogg)?,
            });
        }
        Ok(paths)
    }

    /// Lays out something that was made in the program and never was a file.
    fn write(&self, n: usize, name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
        let folder = self.0.join(n.to_string());
        std::fs::create_dir_all(&folder)?;
        let path = folder.join(name);
        std::fs::write(&path, bytes)?;
        Ok(path)
    }
}

impl Drop for Table {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn save_all(core: &Core, files: Vec<Attached>, folder: PathBuf) -> Result<Update, CoreError> {
    let folder = new_folder(&folder).map_err(CoreError::Folder)?;
    let (mut saved, mut absent) = (0, 0);
    for file in files.iter().filter(|file| file.danger.is_none()) {
        match core.save_file(file, &folder).await {
            Ok(_) => saved += 1,
            Err(CoreError::NoFile) => absent += 1,
            Err(e) => return Err(e),
        }
    }
    let folder = folder.file_name().unwrap_or_default();
    Ok(Update::StorySaved {
        folder: folder.to_string_lossy().into_owned(),
        saved,
        absent,
    })
}

/// Whatever was saved there before stays apart.
fn new_folder(folder: &Path) -> std::io::Result<PathBuf> {
    let mut path = folder.to_path_buf();
    for n in 2.. {
        match std::fs::create_dir(&path) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                let mut name = folder.as_os_str().to_owned();
                name.push(format!(" ({n})"));
                path = name.into();
            }
            made => return made.map(|()| path),
        }
    }
    unreachable!("numbers do not end")
}

async fn copy_once(
    core: &Core,
    saved: &Mutex<Copies>,
    file: &Attached,
    downloads: &Path,
) -> Result<PathBuf, CoreError> {
    // Held to the end, or a double click would make two copies.
    let mut saved = saved.lock().await;
    let copy = (file.hash, file.name.clone());
    if let Some(path) = saved.get(&copy).filter(|path| path.is_file()) {
        return Ok(path.clone());
    }
    let path = core.save_file(file, downloads).await?;
    saved.insert(copy, path.clone());
    Ok(path)
}
