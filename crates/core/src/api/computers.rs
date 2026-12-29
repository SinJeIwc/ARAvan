//! The computers of one person.

use aravan_protocol::DeviceId;

use super::{Core, CoreError};
use crate::identity::Identity;
use crate::journal::Journal;
use crate::net::Node;

/// What has become of the other computers of someone who comes in with their
/// 24 words.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Others {
    /// The person goes on using them.
    Kept,
    /// Lost or stolen. Nobody listens to them any more.
    Gone,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Computer {
    pub device: DeviceId,
    /// `None` until the computer has said it.
    pub name: Option<String>,
    pub added_ms: u64,
    pub is_this: bool,
    pub is_online: bool,
}

/// What this computer is called unless somebody has a better name for it.
pub fn system_name() -> &'static str {
    match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "Mac",
        "linux" => "Linux",
        other => other,
    }
}

impl Core {
    /// Whether the person is sitting at this computer right now. Only their
    /// other computers get to know it.
    pub fn set_used(&self, is_used: bool) {
        self.node.hub().set_used(is_used);
    }

    /// As far as we are connected with the other ones.
    pub fn is_used_elsewhere(&self) -> bool {
        self.node.hub().is_used_elsewhere()
    }

    /// Our own computers without those that were cut off: this one, then the
    /// others from the oldest.
    pub async fn computers(&self) -> Result<Vec<Computer>, CoreError> {
        let (me, this) = (self.user(), self.node.device());
        let computers = self.read(move |journal| journal.computers(&me)).await?;
        let online = self.node.connected();
        let computers = computers.into_iter().map(|known| Computer {
            device: known.device,
            name: known.name,
            added_ms: known.added_ms,
            is_this: known.device == this,
            is_online: known.device == this || online.contains(&known.device),
        });
        let mut computers: Vec<_> = computers.collect();
        computers.sort_by_key(|computer| (!computer.is_this, computer.added_ms, computer.device));
        Ok(computers)
    }
}

/// Tells the other computers of the person what this one is called, unless they
/// know. Everything works without it.
pub(super) async fn introduce(node: &Node, name: &str) {
    let name = name.to_string();
    let write = move |journal: &mut Journal, identity: &Identity, now_ms| {
        journal.name_computer(identity, &name, now_ms)
    };
    if let Err(e) = node.write_with(write).await {
        tracing::warn!("cannot say what this computer is called: {e}");
    }
}
