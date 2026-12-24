//! Everything ARAvan does without a window: keys, history, network.
#![forbid(unsafe_code)]

mod api;
pub mod identity;
pub mod journal;
pub mod local;
pub mod net;
pub mod store;
pub mod view;

use aravan_protocol::{DeviceId, EventId, ProtocolVersion, UserId};

pub use api::{Config, Core, CoreError, Peer};

/// What the interface may want to react to.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum CoreEvent {
    /// This message is new, edited or deleted.
    Message(EventId),
    /// Channels, people or their rights have changed; messages may have
    /// appeared or disappeared with them.
    GroupChanged,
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
