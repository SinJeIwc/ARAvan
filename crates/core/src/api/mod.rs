//! What the window and the terminal use.

mod channels;
mod computers;
mod enter;
mod files;
mod meaning;
mod people;
mod screen;
mod stories;
mod voice;
mod way;

use std::collections::HashMap;
use std::fs::File;
use std::path::PathBuf;
use std::sync::Arc;

use aravan_media::screen::{ScreenError, Screens};
use aravan_media::sound::Sound;
use aravan_protocol::{
    Attachment, BlobHash, Body, ChannelId, DeviceId, EventId, InviteError, Look, MAX_ATTACHMENTS,
    MAX_AVATAR_BYTES, MAX_MENTIONS, OrderKey, UserId, has_phrase,
};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

pub use self::computers::{Computer, Others, system_name};
pub use self::people::Standing;
pub use self::stories::{Shot, Source};
use crate::CoreEvent;
use crate::identity::{Identity, IdentityError, KeyStore, Keys};
use crate::journal::{Journal, JournalError};
use crate::net::{JoinError, NetConfig, Node, NodeError, Stopped, Surroundings};
use crate::search::{Meaning, MeaningError};
use crate::store::StoreError;
use crate::unread::{Unread, mentioned};
use crate::view::{Message, Person, clean_line};

pub struct Config {
    /// One folder is one person in one group.
    pub data_dir: PathBuf,
    pub keys: Arc<dyn KeyStore>,
    /// Microphone and speakers for voice rooms.
    pub sound: Arc<dyn Sound>,
    /// What can be shown to friends, and the codecs for it.
    pub screens: Screens,
    /// What counts the meaning of a message for the search, if this computer
    /// has anything that can. Without it the search works by words alone.
    pub meaning: Option<Arc<dyn Meaning>>,
    /// What the person sees in the list of their computers. See [`system_name`].
    pub computer: String,
    pub net: NetConfig,
}

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("ARAvan is already running")]
    AlreadyRunning,
    #[error("this profile is already in a group")]
    AlreadyInGroup,
    #[error("there is a history, but its keys are gone from the key store")]
    KeysLost,
    #[error("this needs the 24 words of the person")]
    PhraseNeeded,
    /// The computer is cut off all the same.
    #[error("only a more senior admin can undo this decision")]
    StillStands,
    #[error("the text has the 24 words in it")]
    PhraseInText,
    #[error("the message or the person is not known")]
    Unknown,
    #[error("the picture is over the size limit")]
    PictureTooLarge,
    #[error("it is not a picture")]
    NotAPicture,
    #[error("there is nothing in the name")]
    NoName,
    #[error("a message can have at most {MAX_ATTACHMENTS} files")]
    TooManyFiles,
    #[error("`{0}` cannot be sent: {1}")]
    BadFile(String, std::io::Error),
    #[error("an admin has blocked this file")]
    FileBlocked,
    #[error("the file is not on this computer")]
    NoFile,
    #[error("`{0}` is not a photo and not a video")]
    NotAPhoto(String),
    #[error("the group has Stories already")]
    StoriesExist,
    #[error("the group has no Stories")]
    NoStories,
    #[error("this works only in a voice room")]
    NotInRoom,
    #[error("this computer has nothing that counts the meaning of a message")]
    NoMeaning,
    #[error("the meaning of a message: {0}")]
    Meaning(#[from] MeaningError),
    #[error("the screen: {0}")]
    Screen(#[from] ScreenError),
    #[error("the link is not valid: {0}")]
    Link(#[from] InviteError),
    #[error("cannot use the data folder: {0}")]
    Folder(#[from] std::io::Error),
    #[error(transparent)]
    Identity(#[from] IdentityError),
    #[error(transparent)]
    Join(#[from] JoinError),
    #[error(transparent)]
    Node(#[from] NodeError),
}

impl From<JournalError> for CoreError {
    fn from(error: JournalError) -> CoreError {
        CoreError::Node(error.into())
    }
}

impl From<StoreError> for CoreError {
    fn from(error: StoreError) -> CoreError {
        JournalError::from(error).into()
    }
}

impl From<Stopped> for CoreError {
    fn from(stopped: Stopped) -> CoreError {
        CoreError::Node(stopped.into())
    }
}

/// Another device we are talking to.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Peer {
    pub user: UserId,
    pub device: DeviceId,
    /// Without a relay in between.
    pub direct: bool,
    pub rtt_ms: Option<u32>,
}

/// A running member of a group.
pub struct Core {
    node: Arc<Node>,
    identity: Identity,
    keys: Arc<dyn KeyStore>,
    dialer: JoinHandle<()>,
    /// What the search by meaning asks, and the counting that fills it in.
    meaning: Option<Arc<dyn Meaning>>,
    counter: Option<JoinHandle<()>>,
    /// Released when the core is gone, also if the program crashes.
    _lock: File,
}

impl Core {
    /// Closes the connections and the history.
    pub async fn stop(self) {
        self.dialer.abort();
        if let Some(counter) = &self.counter {
            counter.abort();
        }
        self.node.stop().await;
    }

    pub fn node(&self) -> &Node {
        &self.node
    }

    pub fn user(&self) -> UserId {
        self.identity.user()
    }

    pub fn subscribe(&self) -> broadcast::Receiver<CoreEvent> {
        self.node.events()
    }

    /// 24 words that bring this person back on another computer. `None` if they
    /// are written down already: then they are not on this computer any more.
    pub fn phrase(&self) -> Result<Option<String>, CoreError> {
        let user = Keys::load(&*self.keys)?.and_then(|keys| keys.user);
        Ok(user.map(|user| user.to_phrase()))
    }

    /// The person has written the 24 words down. There is no way to see them
    /// again, neither for the person nor for a thief.
    pub fn forget_phrase(&self) -> Result<(), CoreError> {
        let identity = self.identity.clone();
        let user = None;
        Ok(Keys { identity, user }.save(&*self.keys)?)
    }

    // ---------- reading ----------

    async fn read<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Journal) -> Result<T, JournalError> + Send + 'static,
    ) -> Result<T, CoreError> {
        Ok(self.node.journal(f).await??)
    }

    pub async fn group_name(&self) -> Result<String, CoreError> {
        self.read(|journal| journal.group_name()).await
    }

    /// Nothing is written if it is called so already.
    pub async fn rename_group(&self, name: &str) -> Result<(), CoreError> {
        let name = named(name)?;
        if self.group_name().await? != name {
            self.write(None, Body::GroupRename { name }).await?;
        }
        Ok(())
    }

    pub async fn people(&self) -> Result<Vec<Person>, CoreError> {
        self.read(|journal| journal.people()).await
    }

    /// See [`Journal::everyone`].
    pub async fn everyone(&self) -> Result<Vec<(UserId, String)>, CoreError> {
        self.read(|journal| journal.everyone()).await
    }

    /// `None` until a friend has sent it.
    pub async fn picture(&self, hash: BlobHash) -> Result<Option<Vec<u8>>, CoreError> {
        self.read(move |journal| journal.picture(&hash)).await
    }

    /// See [`Journal::messages`].
    pub async fn messages(
        &self,
        channel: ChannelId,
        before: Option<OrderKey>,
        limit: usize,
    ) -> Result<Vec<Message>, CoreError> {
        self.read(move |journal| journal.messages(&channel, before, limit))
            .await
    }

    /// The messages after this one, from old to new.
    pub async fn messages_after(
        &self,
        channel: ChannelId,
        after: OrderKey,
        limit: usize,
    ) -> Result<Vec<Message>, CoreError> {
        self.read(move |journal| journal.messages_after(&channel, after, limit))
            .await
    }

    /// `None` if there is no such message or it is not accepted.
    pub async fn message(&self, id: EventId) -> Result<Option<(ChannelId, Message)>, CoreError> {
        self.read(move |journal| journal.message(&id)).await
    }

    /// See [`Journal::search`].
    pub async fn search(
        &self,
        words: &str,
        channel: Option<ChannelId>,
        before: Option<OrderKey>,
        limit: usize,
    ) -> Result<Vec<(ChannelId, Message)>, CoreError> {
        let words = words.to_string();
        self.read(move |journal| journal.search(&words, channel.as_ref(), before, limit))
            .await
    }

    /// How many messages of others the person has not seen, by channel.
    pub async fn unread(&self) -> Result<HashMap<ChannelId, Unread>, CoreError> {
        let me = self.user();
        self.read(move |journal| journal.unread(&me)).await
    }

    /// The person is looking at the last message of this channel.
    pub async fn mark_read(&self, channel: ChannelId) -> Result<(), CoreError> {
        self.read(move |journal| journal.mark_read(&channel))
            .await?;
        self.node.hub().tell_own();
        Ok(())
    }

    /// The person has seen this message, but perhaps not those that came after
    /// it.
    pub async fn mark_read_up_to(&self, message: EventId) -> Result<(), CoreError> {
        self.read(move |journal| journal.mark_read_up_to(&message))
            .await?;
        self.node.hub().tell_own();
        Ok(())
    }

    /// See [`Journal::mute`].
    pub async fn mute(&self, channel: ChannelId, muted: bool) -> Result<(), CoreError> {
        self.read(move |journal| journal.mute(&channel, muted))
            .await
    }

    pub async fn peers(&self) -> Result<Vec<Peer>, CoreError> {
        let mut peers = vec![];
        for (device, path) in self.node.paths() {
            let Some(user) = self.node.owner(device).await? else {
                continue;
            };
            peers.push(Peer {
                user,
                device,
                direct: path.direct,
                rtt_ms: path.rtt_ms,
            });
        }
        Ok(peers)
    }

    /// Whether friends can reach this computer. Asks the relays, so it takes a
    /// few seconds.
    pub async fn surroundings(&self) -> Surroundings {
        self.node.surroundings().await
    }

    // ---------- writing ----------

    async fn write(&self, channel: Option<ChannelId>, body: Body) -> Result<EventId, CoreError> {
        Ok(self.node.write(channel, body).await?.id)
    }

    /// Calls those whose names are in the text after an `@`, and the author of
    /// the message that it answers.
    pub async fn send(
        &self,
        channel: ChannelId,
        text: &str,
        reply_to: Option<EventId>,
    ) -> Result<EventId, CoreError> {
        self.send_with(channel, text, reply_to, vec![]).await
    }

    async fn send_with(
        &self,
        channel: ChannelId,
        text: &str,
        reply_to: Option<EventId>,
        attachments: Vec<Attachment>,
    ) -> Result<EventId, CoreError> {
        let text = harmless(text)?;
        let (names, me) = (text.clone(), self.user());
        let find = move |journal: &mut Journal| {
            let mut called = mentioned(&names, &journal.people()?);
            let answered = reply_to.map(|id| journal.message(&id)).transpose()?;
            if let Some((_, answered)) = answered.flatten() {
                called.retain(|user| *user != answered.author);
                called.insert(0, answered.author);
            }
            called.retain(|user| *user != me);
            called.truncate(MAX_MENTIONS);
            Ok(called)
        };
        let mentions = self.read(find).await?;
        let body = Body::MessageCreate {
            text,
            reply_to,
            mentions,
            attachments,
        };
        let written = self.write(Some(channel), body).await;
        self.node.hub().stop_typing();
        written
    }

    pub async fn edit(&self, target: EventId, text: &str) -> Result<(), CoreError> {
        let text = harmless(text)?;
        self.change(target, Body::MessageEdit { target, text })
            .await
    }

    /// Puts a reaction on a message or takes ours back.
    pub async fn react(&self, target: EventId, emoji: &str, put: bool) -> Result<(), CoreError> {
        let emoji = emoji.into();
        let body = match put {
            true => Body::ReactionAdd { target, emoji },
            false => Body::ReactionRemove { target, emoji },
        };
        self.change(target, body).await
    }

    /// Our own message, or any if we may clean up after the others.
    pub async fn delete(&self, target: EventId) -> Result<(), CoreError> {
        self.change(target, Body::MessageDelete { target }).await
    }

    async fn change(&self, target: EventId, body: Body) -> Result<(), CoreError> {
        let find = move |journal: &mut Journal| {
            let found = journal.store().event(&target)?;
            Ok(found.and_then(|(message, _)| message.content.channel))
        };
        let channel = self.read(find).await?.ok_or(CoreError::Unknown)?;
        self.write(Some(channel), body).await?;
        Ok(())
    }

    /// A small picture next to our name. `None` takes it back.
    pub async fn set_avatar(&self, picture: Option<Vec<u8>>) -> Result<(), CoreError> {
        if picture.as_ref().is_some_and(|p| p.len() > MAX_AVATAR_BYTES) {
            return Err(CoreError::PictureTooLarge);
        }
        let me = self.user();
        let prepare = move |journal: &mut Journal| {
            let avatar = picture.map(|p| journal.keep_picture(&p)).transpose()?;
            let mut people = journal.people()?.into_iter();
            let me = people.find(|person| person.user == me);
            let name = me.map(|me| me.name).unwrap_or_default();
            Ok(Body::ProfileUpdate { name, avatar })
        };
        let profile = self.read(prepare).await?;
        self.write(None, profile).await?;
        Ok(())
    }

    /// What friends call us from now on. The picture stays.
    pub async fn set_name(&self, name: &str) -> Result<(), CoreError> {
        let (name, me) = (named(name)?, self.user());
        let known = self.people().await?.into_iter();
        let mut known = known.filter(|person| person.user == me);
        let Some(me) = known.find(|me| me.name != name) else {
            return Ok(());
        };
        let avatar = me.avatar;
        self.write(None, Body::ProfileUpdate { name, avatar })
            .await?;
        Ok(())
    }

    /// How friends see us. It stays in the history for ever, so nothing is
    /// written if it is the same already.
    pub async fn set_look(&self, look: Look) -> Result<(), CoreError> {
        let me = self.user();
        let worn = self.people().await?.into_iter();
        let worn = worn.filter(|person| person.user == me);
        if !worn.filter_map(|me| me.look).any(|worn| worn == look) {
            self.write(None, Body::ProfileLook(look)).await?;
        }
        Ok(())
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        self.dialer.abort();
    }
}

/// What is sent stays with everyone, so the 24 words must not get into a chat.
fn harmless(text: &str) -> Result<String, CoreError> {
    match has_phrase(text) {
        true => Err(CoreError::PhraseInText),
        false => Ok(text.into()),
    }
}

fn named(name: &str) -> Result<String, CoreError> {
    let name = clean_line(name);
    match name.is_empty() {
        true => Err(CoreError::NoName),
        false => Ok(name),
    }
}
