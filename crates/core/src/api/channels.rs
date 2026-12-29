//! Channels and voice rooms: making them, changing them and taking them away.

use aravan_protocol::{Body, ChannelId, ChannelKind, ChannelLook};

use super::{Core, CoreError, named};
use crate::identity::Identity;
use crate::journal::Journal;
use crate::view::Channel;

impl Core {
    pub async fn channels(&self) -> Result<Vec<Channel>, CoreError> {
        self.read(|journal| journal.channels()).await
    }

    pub async fn add_channel(
        &self,
        name: &str,
        kind: ChannelKind,
        look: ChannelLook,
    ) -> Result<ChannelId, CoreError> {
        let name = named(name)?;
        let add = move |journal: &mut Journal, identity: &Identity, now_ms| {
            let is_second = kind == ChannelKind::Stories && journal.stories_channel()?.is_some();
            match is_second {
                true => Ok(vec![]),
                false => journal.add_channel(identity, name, kind, look, now_ms),
            }
        };
        let written = self.node.write_with(add).await?;
        let created = written.first().ok_or(CoreError::StoriesExist)?;
        Ok(ChannelId(created.id))
    }

    /// Writes only what differs.
    pub async fn change_channel(
        &self,
        channel: ChannelId,
        name: &str,
        look: ChannelLook,
    ) -> Result<(), CoreError> {
        let name = named(name)?;
        let mut known = self.channels().await?.into_iter();
        let known = known.find(|known| known.id == channel);
        let known = known.ok_or(CoreError::Unknown)?;
        let mut changes = vec![];
        if known.name != name {
            changes.push(Body::ChannelRename { name });
        }
        if known.look != look {
            changes.push(Body::ChannelLook(look));
        }
        let change = move |journal: &mut Journal, identity: &Identity, now_ms| {
            journal.write_all(identity, None, Some(channel), changes, now_ms)
        };
        self.node.write_with(change).await?;
        Ok(())
    }

    /// With everything that was said there.
    pub async fn delete_channel(&self, channel: ChannelId) -> Result<(), CoreError> {
        self.write(Some(channel), Body::ChannelDelete).await?;
        Ok(())
    }
}
