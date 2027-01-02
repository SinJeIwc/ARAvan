//! What the window knows about files: where each of them is, and the pictures.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use aravan_core::files::{Attached, Automatic, Choice, FileState, PICTURES};
use aravan_core::view::Message as Said;
use aravan_core::{Core, CoreError};
use aravan_protocol::{BlobHash, EventId};
use aravan_ui::link::{self, Delivery, File, Shape, Space, Then, Update};
use aravan_ui::words;
use aravan_words::danger;

use super::news::shown;
use super::{Worker, album};

#[derive(Default)]
pub struct Cargo {
    /// The files that the window has heard about.
    known: HashMap<BlobHash, Known>,
    /// Pictures it is waiting for.
    awaited: HashSet<BlobHash>,
}

struct Known {
    messages: Vec<EventId>,
    told: Delivery,
}

/// A voice note, the one kind of file that can be read as well as opened.
/// Everything else with a sound in it is somebody's music.
const NOTE: &str = "audio/ogg";

/// Has to end in the downloads, even if the window is closed meanwhile.
pub struct Taken {
    file: File,
    is_expected: bool,
}

impl Worker {
    /// To be called before the window is told about these messages.
    pub(super) fn tell_files_of(&mut self, core: &Core, messages: &[Said]) {
        let mut news = vec![];
        for message in messages {
            for file in &message.files {
                let told = delivery(core, file.hash);
                let known = self.cargo.known.entry(file.hash).or_insert(Known {
                    messages: vec![],
                    told,
                });
                known.told = told;
                if !known.messages.contains(&message.id) {
                    known.messages.push(message.id);
                }
                if file.mime == NOTE {
                    self.tell_what_was_heard(core, file.hash);
                }
                news.push((file.hash, told));
            }
        }
        if !news.is_empty() {
            self.tell(Update::Files(news));
        }
    }

    /// The same about files that are in no message. Says only what is new.
    pub(super) fn tell_places(&mut self, core: &Core, files: Vec<BlobHash>) {
        let mut news = vec![];
        for file in files {
            let told = delivery(core, file);
            let known = self.cargo.known.entry(file);
            let is_known = matches!(&known, Entry::Occupied(known) if known.get().told == told);
            let known = known.or_insert(Known {
                messages: vec![],
                told,
            });
            known.told = told;
            if !is_known {
                news.push((file, told));
            }
        }
        if !news.is_empty() {
            self.tell(Update::Files(news));
        }
    }

    pub(super) async fn tell_space(&self, core: &Core) -> Result<(), CoreError> {
        let album = album::space(core).await?;
        self.tell(Update::Space(Space {
            taken: core.files_size().saturating_sub(album.taken),
            limit: core.file_limit().await?,
            automatic: match core.automatic().await? {
                Automatic::Nothing => link::Automatic::Nothing,
                Automatic::Pictures => link::Automatic::Pictures,
                Automatic::Small => link::Automatic::Small,
            },
            washes: core.washes().await?,
            album,
        }));
        Ok(())
    }

    pub(super) async fn load_by_itself(
        &self,
        core: &Core,
        what: link::Automatic,
    ) -> Result<(), CoreError> {
        let what = match what {
            link::Automatic::Nothing => Automatic::Nothing,
            link::Automatic::Pictures => Automatic::Pictures,
            link::Automatic::Small => Automatic::Small,
        };
        core.set_automatic(what).await?;
        self.tell_space(core).await
    }

    /// More of these files has come.
    pub(super) async fn files_moved(
        &mut self,
        core: &Core,
        files: HashSet<BlobHash>,
    ) -> Result<(), CoreError> {
        let (mut news, mut in_album) = (vec![], vec![]);
        for hash in files {
            let now = delivery(core, hash);
            if let Some(known) = self.cargo.known.get_mut(&hash) {
                known.told = now;
                news.push((hash, now));
                if matches!(now, Delivery::Here | Delivery::Absent) {
                    // Only now it is known what is inside, and the window has
                    // to hear that before it offers to open the file. Or it is
                    // gone because it was blocked.
                    if known.messages.is_empty() {
                        in_album.push(hash);
                    }
                    for id in known.messages.clone() {
                        self.tell_again(core, id).await?;
                    }
                }
            }
            if now == Delivery::Here && self.cargo.awaited.contains(&hash) {
                self.see(core, hash).await?;
            }
        }
        if !news.is_empty() {
            self.tell(Update::Files(news));
        }
        for hash in in_album {
            // Thousands of them come one by one, and most are what they seem.
            if core.danger_inside(hash).await?.is_some() {
                self.gallery.hear();
            }
        }
        Ok(())
    }

    /// Some have been deleted here, or others are expected.
    pub(super) async fn look_at_files(&mut self, core: &Core) -> Result<(), CoreError> {
        let known = self.cargo.known.iter();
        let moved = known.filter(|(hash, known)| delivery(core, **hash) != known.told);
        let moved = moved.map(|(hash, _)| *hash);
        let files = moved.chain(self.cargo.awaited.iter().copied()).collect();
        self.files_moved(core, files).await
    }

    async fn tell_again(&self, core: &Core, id: EventId) -> Result<(), CoreError> {
        if let Some((channel, message)) = core.message(id).await? {
            self.tell(Update::Message {
                channel,
                message: shown(core, &self.people, message).await?,
                new: false,
            });
        }
        Ok(())
    }

    pub(super) async fn see(&mut self, core: &Core, picture: BlobHash) -> Result<(), CoreError> {
        if core.file(picture) != FileState::Here {
            self.cargo.awaited.insert(picture);
            return Ok(());
        }
        self.cargo.awaited.remove(&picture);
        let bytes = core.show_file(picture).await?.map(Into::into);
        self.tell(Update::Seen { picture, bytes });
        Ok(())
    }

    pub(super) async fn fetch(&mut self, core: &Core, file: BlobHash) -> Result<(), CoreError> {
        core.choose_file(file, Choice::Asked).await
    }

    pub(super) async fn take(&mut self, core: &Arc<Core>, file: File) -> Result<(), CoreError> {
        core.choose_file(file.hash, Choice::Asked).await?;
        let is_known =
            |taken: &Taken| (taken.file.hash, &taken.file.name) == (file.hash, &file.name);
        if !self.taken.iter().any(is_known) {
            self.taken.push(Taken {
                file,
                is_expected: false,
            });
        }
        self.put_away(core).await
    }

    pub(super) async fn stop_file(&mut self, core: &Core, file: BlobHash) -> Result<(), CoreError> {
        // It may have come while the person was pressing.
        if core.file(file) == FileState::Here {
            return Ok(());
        }
        self.taken.retain(|taken| taken.file.hash != file);
        core.choose_file(file, Choice::Drop).await
    }

    /// Whatever has come of the taken files goes into the downloads.
    pub(super) async fn put_away(&mut self, core: &Arc<Core>) -> Result<(), CoreError> {
        for mut taken in std::mem::take(&mut self.taken) {
            let hash = taken.file.hash;
            match core.file(hash) {
                FileState::Here => {
                    let is_as_told =
                        taken.file.danger.is_some() || core.danger_inside(hash).await?.is_none();
                    if is_as_told {
                        let file = named(hash, taken.file.name);
                        let asker = self.asker();
                        self.porter
                            .save(core.clone(), file, None, Then::Stay, asker);
                    }
                }
                // It was blocked, or its message is gone.
                FileState::Absent if taken.is_expected => {}
                state => {
                    taken.is_expected |= state != FileState::Absent;
                    self.taken.push(taken);
                }
            }
        }
        Ok(())
    }
}

/// Enough to save it.
pub(super) fn named(hash: BlobHash, name: String) -> Attached {
    Attached {
        hash,
        name,
        size: 0,
        mime: String::new(),
        preview: None,
        pixels: None,
        danger: None,
        pretends: false,
        blocked: false,
    }
}

/// What a notice says about a message.
pub(super) fn in_words(message: &Said) -> String {
    let text = message.text.clone().unwrap_or_default();
    if message.files.is_empty() || !text.trim().is_empty() {
        return text;
    }
    let files: Vec<_> = message.files.iter().cloned().map(told).collect();
    words::files::gist(&files)
}

fn delivery(core: &Core, file: BlobHash) -> Delivery {
    match core.file(file) {
        FileState::Absent => Delivery::Absent,
        FileState::Waiting => Delivery::Waiting,
        FileState::Loading { come, .. } => Delivery::Coming(come),
        FileState::Here => Delivery::Here,
    }
}

pub(super) fn told(file: Attached) -> File {
    let plays = file.mime.starts_with("video/");
    // Not everything that a phone writes can be opened. Whoever has sent it has
    // tried already, and if it did not work, it is a file like any other.
    let is_strange = file.mime == "image/heic" && file.pixels.is_none();
    let is_seen = plays || (PICTURES.contains(&&*file.mime) && !is_strange);
    let is_fit = is_seen && file.danger.is_none() && !file.blocked;
    let voice = file.mime == NOTE && file.danger.is_none() && !file.blocked;
    File {
        voice,
        picture: is_fit.then_some(Shape {
            preview: file.preview,
            pixels: file.pixels,
            plays,
        }),
        hash: file.hash,
        name: file.name,
        size: file.size,
        danger: file.danger.map(danger),
        pretends: file.pretends,
        blocked: file.blocked,
    }
}
