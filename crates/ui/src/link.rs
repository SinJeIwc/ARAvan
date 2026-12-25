//! What the window and the rest of the program tell each other.
//!
//! Nothing here can be printed with `{:?}`: these types carry messages, invites
//! and the recovery phrase, and those must not end up in a log.

use std::collections::HashMap;
use std::sync::Arc;

use aravan_protocol::{BlobHash, ChannelId, EventId, Hlc, OrderKey, UserId};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use crate::look::Taste;

/// The window's end. When the window is gone, the program goes on without it.
pub struct Link {
    pub commands: UnboundedSender<Command>,
    pub updates: UnboundedReceiver<Update>,
}

pub enum Command {
    Create {
        group: String,
        name: String,
    },
    Join {
        link: String,
        name: String,
    },
    Recover {
        phrase: String,
        link: String,
    },
    /// The person sees the end of this channel right now.
    Look(Option<ChannelId>),
    /// The last messages of a channel.
    Load {
        channel: ChannelId,
        count: usize,
    },
    /// The page before this message.
    Older {
        channel: ChannelId,
        before: OrderKey,
    },
    /// `draft` comes back in [`Update::Sent`] or [`Update::Failed`].
    Send {
        draft: u64,
        channel: ChannelId,
        text: String,
        reply_to: Option<EventId>,
    },
    Edit {
        draft: u64,
        id: EventId,
        text: String,
    },
    Delete(EventId),
    AddChannel(String),
    /// A picture made by [`crate::look::face::prepare`], or nothing.
    Avatar(Option<Vec<u8>>),
    /// Answered with [`Update::Secret`].
    Ask(Question),
    /// The person has seen the 24 words. If they are written down, they have to
    /// be erased from this computer.
    WordsSeen {
        written: bool,
    },
    Autostart(bool),
    /// The window wears it already, it only has to be remembered.
    Taste(Taste),
    /// Keep it to be behind the window. Made by
    /// [`crate::scene::Picture::prepare`], and answered with
    /// [`Update::Picture`].
    Picture(Vec<u8>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Question {
    Invite,
    DeviceLink,
}

pub enum Update {
    /// Not in a group yet, perhaps because something went wrong.
    Outside {
        trouble: Option<String>,
    },
    /// Looking for friends to get in.
    Busy,
    /// Nothing works, and this is why.
    Broken(String),
    Group(Group),
    /// By channel. Channels without news are not here.
    Unread(HashMap<ChannelId, usize>),
    /// Messages may have appeared or disappeared, load them again.
    Stale,
    /// Replaces what is known about the channel, or goes before it.
    Page {
        channel: ChannelId,
        messages: Vec<Message>,
        /// There is nothing before these.
        whole: bool,
        older: bool,
    },
    /// New or changed.
    Message {
        channel: ChannelId,
        message: Message,
    },
    Sent {
        draft: u64,
    },
    Failed {
        draft: Option<u64>,
        text: String,
    },
    Secret(Question, String),
    /// The 24 words, which are not written down yet.
    Words(String),
    /// Something a person should know about, but can go on.
    Trouble(String),
    /// Whether the program starts together with the computer.
    Autostart(bool),
    /// Open this channel.
    Show(ChannelId),
    /// The person's own picture to be behind the window.
    Picture(Arc<[u8]>),
}

#[derive(Clone, PartialEq)]
pub struct Group {
    pub name: String,
    pub me: UserId,
    pub channels: Vec<Channel>,
    pub people: Vec<Person>,
}

#[derive(Clone, PartialEq)]
pub struct Channel {
    pub id: ChannelId,
    pub name: String,
}

#[derive(Clone, PartialEq)]
pub struct Person {
    pub id: UserId,
    pub name: String,
    pub admin: bool,
    pub suspended: bool,
    pub online: bool,
    pub avatar: Option<Avatar>,
}

#[derive(Clone, PartialEq)]
pub struct Avatar {
    pub hash: BlobHash,
    /// As a friend has sent it, so it may be anything.
    pub data: Arc<[u8]>,
}

#[derive(Clone, PartialEq)]
pub struct Message {
    pub id: EventId,
    pub author: UserId,
    pub at: Hlc,
    /// `None` if the message was deleted.
    pub text: Option<String>,
    pub edited: bool,
    pub reply: Option<Reply>,
}

#[derive(Clone, PartialEq)]
pub struct Reply {
    pub to: EventId,
    /// `None` if we do not have that message.
    pub author: Option<UserId>,
    pub text: Option<String>,
}

impl Message {
    pub fn order(&self) -> OrderKey {
        (self.at, self.id)
    }
}
