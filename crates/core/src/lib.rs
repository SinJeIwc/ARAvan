//! Everything ARAvan does without a window: keys, history, network.
#![forbid(unsafe_code)]

pub mod album;
mod api;
pub mod files;
pub mod identity;
pub mod journal;
pub mod local;
pub mod net;
pub mod room;
pub mod screen;
pub mod search;
pub mod store;
#[cfg(test)]
mod testchat;
pub mod unread;
pub mod view;

use aravan_protocol::{BlobHash, DeviceId, EventId, ProtocolVersion, UserId};

pub use api::{
    Computer, Config, Core, CoreError, Others, Peer, Shot, Source, Standing, system_name,
};
/// Devices, and how a voice from them sounds.
pub mod sound {
    pub use aravan_media::sound::*;
    pub use aravan_media::trial::Stage;
    pub use aravan_media::voice::strength;
}
/// Turning a voice note into text, which every computer does for itself.
pub mod speech {
    pub use aravan_media::speech::*;
}
pub use files::Keeping;
pub use net::AlbumSize;

/// What the interface may want to react to.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum CoreEvent {
    /// This message is new.
    Message(EventId),
    /// This message was edited or deleted, or someone has reacted to it.
    MessageChanged(EventId),
    /// Worth telling the person about, even if they are doing something else.
    Notice(Box<unread::Notice>),
    /// More of this file has come: see [`Core::file`].
    File(BlobHash),
    /// Files have been deleted here, or others are expected now.
    Files,
    /// There is something new in the album: events, photos or changes in them.
    Album,
    /// Files cannot be written. Perhaps the disk is full.
    FilesFailed(String),
    /// Channels, people or their rights have changed; messages may have
    /// appeared or disappeared with them.
    GroupChanged,
    /// The person has read something at another computer.
    Read,
    /// Someone has entered or left a voice room, or begun to write.
    Presence,
    /// The person has entered a room at another computer, so we have left ours.
    RoomTakenOver,
    /// We are in a room, but something is wrong with a device. The other one
    /// works.
    SoundTrouble(sound::Trouble),
    /// Someone has begun or stopped to watch our screen.
    Viewers,
    /// Our screen is not shown any more: the window has been closed.
    ScreenEnded,
    PeerConnected(DeviceId),
    PeerDisconnected(DeviceId),
    /// This device does not count us as a member. Perhaps we were removed.
    NotWelcome(DeviceId),
    /// Someone has to update.
    Incompatible {
        user: UserId,
        version: ProtocolVersion,
        app: String,
    },
    /// The clock of this person is ahead of ours, or behind if negative.
    WrongClock {
        user: UserId,
        ahead_ms: i64,
    },
    /// This device used a number twice, so friends may see different histories.
    LogForked {
        user: UserId,
        device: DeviceId,
    },
    /// The history cannot be written any more. The core has stopped.
    Failed(String),
}
