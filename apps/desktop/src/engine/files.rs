//! What the window knows about files: where each of them is, and the pictures.

use std::collections::{HashMap, HashSet};

use aravan_core::files::{Attached, Automatic, Choice, FileState, MAX_AUTOMATIC};
use aravan_core::view::Message as Said;
use aravan_core::{Core, CoreError};
use aravan_protocol::{BlobHash, EventId};
use aravan_ui::link::{self, Delivery, File, Shape, Space, Update};
use aravan_ui::words;
use aravan_words::danger;

use super::{Worker, shown};

const PICTURES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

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
                news.push((file.hash, told));
            }
        }
        if !news.is_empty() {
            self.tell(Update::Files(news));
        }
    }

    pub(super) async fn tell_space(&self, core: &Core) -> Result<(), CoreError> {
        self.tell(Update::Space(Space {
            taken: core.files_size(),
            limit: core.file_limit().await?,
            automatic: match core.automatic().await? {
                Automatic::Nothing => link::Automatic::Nothing,
                Automatic::Pictures => link::Automatic::Pictures,
                Automatic::Small => link::Automatic::Small,
            },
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
        let mut news = vec![];
        for hash in files {
            let now = delivery(core, hash);
            if let Some(known) = self.cargo.known.get_mut(&hash) {
                known.told = now;
                news.push((hash, now));
                if matches!(now, Delivery::Here | Delivery::Absent) {
                    // Only now it is known what is inside, and the window has
                    // to hear that before it offers to open the file. Or it is
                    // gone because it was blocked.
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
        blocked: false,
    }
}

/// What a notice says about a message.
pub(super) fn in_words(message: &Said) -> String {
    let text = message.text.clone().unwrap_or_default();
    match &message.files[..] {
        files if files.is_empty() || !text.trim().is_empty() => text,
        [file] if told(file.clone()).picture.is_some() => words::files::PICTURE.into(),
        [file] => words::files::named(&file.name),
        files => words::files::several(files.len()),
    }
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
    let is_picture = PICTURES.contains(&&*file.mime) && file.danger.is_none() && !file.blocked;
    // What does not come by itself would be an empty frame for ever.
    let comes = file.size <= MAX_AUTOMATIC;
    let preview = file.preview.or(comes.then_some(file.hash));
    File {
        picture: preview
            .zip(file.pixels)
            .filter(|_| is_picture)
            .map(|(preview, pixels)| Shape { preview, pixels }),
        hash: file.hash,
        name: file.name,
        size: file.size,
        danger: file.danger.map(danger),
        blocked: file.blocked,
    }
}
