//! Screens in a voice room, as the person sees them.

pub use aravan_media::screen::{
    Codec, Look, Painted, Picture, Plan, Rate, ScreenError, Screens, Source,
};
use aravan_protocol::{DeviceId, UserId};

pub use crate::net::Watching;

/// Someone who watches our screen.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Viewer {
    pub user: UserId,
    pub device: DeviceId,
    /// `None` until the first picture is on its way.
    pub picture: Option<Painted>,
}
