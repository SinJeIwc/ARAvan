//! Files that come with messages and with the album.

mod album;
mod content;
mod cover;
mod heic;
mod index;
mod name;
mod plan;
mod preview;
mod save;
mod shelf;
mod shot;

use aravan_protocol::BlobHash;

pub(crate) use album::AlbumFiles;
pub use album::Keeping;
pub use content::hidden;
pub(crate) use content::look;
pub(crate) use cover::cover;
pub use index::{Automatic, DEFAULT_LIMIT, MAX_AUTOMATIC};
pub(crate) use index::{Lying, Wanted};
pub use name::{clean_name, danger_of_name, pretends};
pub use plan::Choice;
pub(crate) use preview::{MAX_PREVIEW_BYTES, Preview, drawn, preview, shrink};
pub(crate) use save::save;
pub(crate) use shelf::{Held, Part, Shelf};
pub use shot::Facts;
pub(crate) use shot::{Washed, facts};

/// What can be shown, by its first bytes.
pub const PICTURES: [&str; 5] = [
    "image/png",
    "image/jpeg",
    "image/gif",
    "image/webp",
    "image/heic",
];

/// Why a file has to be opened with care.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Danger {
    /// Also scripts and installers.
    Program,
    /// A document that can have a program in it.
    Macros,
    /// Windows forgets that the files inside came from the internet.
    Disk,
    /// Anything may be inside.
    Archive,
}

/// A file in a message.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Attached {
    pub hash: BlobHash,
    /// Safe to save it with.
    pub name: String,
    pub size: u64,
    /// By the word of the sender.
    pub mime: String,
    pub preview: Option<BlobHash>,
    /// Width and height of a picture.
    pub pixels: Option<(u32, u32)>,
    pub danger: Option<Danger>,
    /// Its name hides that. Only known when the file is here.
    pub pretends: bool,
    /// By an admin: nobody keeps it any more.
    pub blocked: bool,
}

/// Where a file is right now.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileState {
    /// Only comes if the person asks for it.
    Absent,
    /// Comes as soon as someone who has it is online.
    Waiting,
    Loading {
        /// How many bytes are here already.
        come: u64,
        size: u64,
    },
    Here,
}
