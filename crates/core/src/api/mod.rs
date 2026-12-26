//! What the window and the terminal use.

mod files;
mod screen;
mod voice;

use std::collections::HashMap;
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aravan_media::screen::{ScreenError, Screens};
use aravan_media::sound::Sound;
use aravan_protocol::{
    Attachment, BlobHash, Body, ChannelId, ChannelKind, DeviceId, DeviceLink, EventId,
    INVITE_TTL_MS, InviteError, Look, MAX_ATTACHMENTS, MAX_AVATAR_BYTES, MAX_INVITE_PEERS,
    MAX_MENTIONS, OrderKey, Role, Seen, Ticket, UserId, UserKey, has_phrase, invite_key,
};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

use crate::CoreEvent;
use crate::identity::{Founding, Identity, IdentityError, KeyStore, Keys, random};
use crate::journal::{Journal, JournalError};
use crate::net::{
    How, JoinError, NetConfig, Node, NodeError, Stopped, Surroundings, keep_connected,
};
use crate::store::{Store, StoreError};
use crate::unread::{Unread, mentioned};
use crate::view::{Channel, Decision, Message, OpenInvite, Person, clean_line};

const HISTORY: &str = "history.db";
const FILES: &str = "files";
const LOCK: &str = "lock";

pub struct Config {
    /// One folder is one person in one group.
    pub data_dir: PathBuf,
    pub keys: Arc<dyn KeyStore>,
    /// Microphone and speakers for voice rooms.
    pub sound: Arc<dyn Sound>,
    /// What can be shown to friends, and the codecs for it.
    pub screens: Screens,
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
    #[error("this works only in a voice room")]
    NotInRoom,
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

/// What we are in the group, as far as this computer knows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Standing {
    Member,
    /// Nobody listens to us until an admin takes it back.
    Suspended,
    /// This computer is, not the person: they can come back with their words.
    CutOff,
    Out,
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
    /// Released when the core is gone, also if the program crashes.
    _lock: File,
}

/// What happens to a group in which the person still seems to be.
#[derive(Clone, Copy, PartialEq)]
enum Here {
    Stays,
    GivenUp,
}

impl Core {
    /// Continues where the last run has stopped. `None` if this profile is not
    /// in a group yet.
    pub async fn open(config: Config) -> Result<Option<Core>, CoreError> {
        let lock = lock(&config.data_dir)?;
        let Some(Keys { identity, .. }) = Keys::load(&*config.keys)? else {
            return match has_history(&config.data_dir)? {
                true => Err(CoreError::KeysLost),
                false => Ok(None),
            };
        };
        let Some(journal) = joined(&config, &identity)? else {
            return Ok(None);
        };
        journal.forget_old_pictures()?;
        let node = start(&config, journal, &identity).await?;
        Ok(Some(Core::run(node, identity, config.keys, lock)))
    }

    /// Whether [`Core::open`] has something to open.
    pub fn has_group(config: &Config) -> Result<bool, CoreError> {
        Ok(match Keys::load(&*config.keys)? {
            Some(keys) => joined(config, &keys.identity)?.is_some(),
            None => false,
        })
    }

    /// Founds a group.
    pub async fn create(config: Config, group: &str, name: &str) -> Result<Core, CoreError> {
        Core::found(config, group, name, Here::Stays).await
    }

    /// The same, although there is a group here in which the person still seems
    /// to be: whoever was removed does not hear of it. Its history gets another
    /// name.
    pub async fn create_instead(
        config: Config,
        group: &str,
        name: &str,
    ) -> Result<Core, CoreError> {
        Core::found(config, group, name, Here::GivenUp).await
    }

    async fn found(config: Config, group: &str, name: &str, here: Here) -> Result<Core, CoreError> {
        let lock = lock(&config.data_dir)?;
        if here == Here::Stays {
            leftover_keys(&config, |_| false)?;
        }
        set_aside(&config.data_dir).await?;
        let store = Store::open(&config.data_dir.join(HISTORY))?;
        let now_ms = (config.net.now_ms)();
        let founding = Founding::new(now_ms)?;
        founding.keys.save(&*config.keys)?;
        let mut journal = Journal::create(store, &founding, group)?;
        let identity = founding.keys.identity;
        let name = name.into();
        let profile = Body::ProfileUpdate { name, avatar: None };
        journal.write(&identity, None, profile, now_ms)?;
        let node = start(&config, journal, &identity).await?;
        Ok(Core::run(node, identity, config.keys, lock))
    }

    /// Joins a group with an invite link. When it returns, the history is here.
    pub async fn join(config: Config, link: &str, name: &str) -> Result<Core, CoreError> {
        Core::come_in(config, link, name, Here::Stays).await
    }

    /// The same, although there is a group here in which the person still seems
    /// to be. If it does not work, that group is still here.
    pub async fn join_instead(config: Config, link: &str, name: &str) -> Result<Core, CoreError> {
        Core::come_in(config, link, name, Here::GivenUp).await
    }

    async fn come_in(
        config: Config,
        link: &str,
        name: &str,
        here: Here,
    ) -> Result<Core, CoreError> {
        let ticket = Ticket::from_link(link)?;
        let lock = lock(&config.data_dir)?;
        let link = DeviceLink {
            group: ticket.group,
            peers: ticket.peers.clone(),
        };
        // Someone who was removed does not hear of it, so they may still seem to
        // be in the group. If they really are, the link stays good for somebody
        // else.
        let same_group = |identity: &Identity| identity.group() == link.group;
        // An old version may still need the keys that are here.
        has_history(&config.data_dir)?;
        // If the last attempt has failed, the invite may be used already, and
        // only the same person can come in with it again.
        let left = leftover_keys(&config, |keys| here == Here::GivenUp || same_group(keys))?;
        let old = match here {
            Here::Stays => None,
            Here::GivenUp => config.keys.load()?,
        };
        let identity = match left.filter(|keys| same_group(&keys.identity)) {
            Some(keys) => keys.identity,
            None => {
                let keys = Keys::of_newcomer(link.group)?;
                keys.save(&*config.keys)?;
                keys.identity
            }
        };
        let how = How::Invite(ticket);
        match Core::enter(&config, &identity, link, how, Some(name)).await {
            Ok(node) => Ok(Core::run(node, identity, config.keys, lock)),
            Err(e) => {
                if let Some(old) = old {
                    config.keys.save(&old)?;
                }
                Err(e)
            }
        }
    }

    /// Restores a member on a new computer. The old one is revoked. If it was
    /// found again, it does not know that, and this brings it back too.
    pub async fn recover(config: Config, phrase: &str, link: &str) -> Result<Core, CoreError> {
        let link = DeviceLink::from_link(link)?;
        let lock = lock(&config.data_dir)?;
        let user = UserKey::from_phrase(phrase).map_err(|_| IdentityError::BadPhrase)?;
        let old = config.keys.load()?;
        let same_person =
            |identity: &Identity| (identity.group(), identity.user()) == (link.group, user.id());
        match leftover_keys(&config, same_person) {
            Ok(_) | Err(CoreError::Identity(IdentityError::Damaged)) => {}
            Err(e) => return Err(e),
        }
        let keys = Keys::of_member(&user, link.group)?;
        keys.save(&*config.keys)?;
        let (identity, how) = (keys.identity, How::Recovery(user));
        match Core::enter(&config, &identity, link, how, None).await {
            Ok(node) => Ok(Core::run(node, identity, config.keys, lock)),
            Err(e) => {
                match old {
                    Some(old) => config.keys.save(&old)?,
                    None => config.keys.delete()?,
                }
                Err(e)
            }
        }
    }

    async fn enter(
        config: &Config,
        identity: &Identity,
        link: DeviceLink,
        how: How,
        name: Option<&str>,
    ) -> Result<Node, CoreError> {
        let folder = &config.data_dir;
        let path = folder.join(HISTORY);
        // Someone who comes back to a group goes on with what they have.
        let same_group = path.exists() && Store::open(&path)?.group()? == Some(link.group);
        let old = match same_group {
            true => None,
            false => set_aside(folder).await?,
        };
        let device = identity.device.id();
        let journal = Journal::empty(Store::open(&path)?, link.group, device)?;
        let node = start(config, journal, identity).await?;
        if let Err(e) = node.join(&link.peers, how, name).await {
            node.stop().await;
            if let Some(old) = old {
                set_aside(folder).await?;
                rename(&old.history, &path)?;
                move_folder(&old.files, &folder.join(FILES)).await?;
            }
            return Err(e.into());
        }
        // We are in, so an error here must not look as if we were not.
        if let Err(e) = node.journal(|journal| journal.mark_all_read()).await? {
            tracing::warn!("cannot mark the messages as read: {e}");
        }
        Ok(node)
    }

    fn run(node: Node, identity: Identity, keys: Arc<dyn KeyStore>, lock: File) -> Core {
        let node = Arc::new(node);
        let dialer = tokio::spawn(keep_connected(node.clone()));
        Core {
            node,
            identity,
            keys,
            dialer,
            _lock: lock,
        }
    }

    /// Closes the connections and the history.
    pub async fn stop(self) {
        self.dialer.abort();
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

    pub async fn channels(&self) -> Result<Vec<Channel>, CoreError> {
        self.read(|journal| journal.channels()).await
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
        self.read(move |journal| journal.mark_read(&channel)).await
    }

    /// The person has seen this message, but perhaps not those that came after
    /// it.
    pub async fn mark_read_up_to(&self, message: EventId) -> Result<(), CoreError> {
        self.read(move |journal| journal.mark_read_up_to(&message))
            .await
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

    // ---------- links ----------

    /// A link for one new person. Whoever has it can come in, so it should be
    /// sent in private. It works through any friend who has heard of it.
    pub async fn invite(&self) -> Result<String, CoreError> {
        let secret = random()?;
        let key = invite_key(&secret);
        let expires_ms = self.node.now_ms() + INVITE_TTL_MS;
        let invite = self
            .write(None, Body::InviteCreate { key, expires_ms })
            .await?;
        let DeviceLink { group, peers } = self.whereabouts().await?;
        Ok(Ticket::new(group, invite, secret, peers)?.to_link())
    }

    /// Invites of all admins that nobody has used yet.
    pub async fn invites(&self) -> Result<Vec<OpenInvite>, CoreError> {
        let now_ms = self.node.now_ms();
        self.read(move |journal| Ok(journal.open_invites(now_ms)))
            .await
    }

    /// Nobody can come in with this link any more. Any admin may do it, also
    /// with an invite of another one.
    pub async fn cancel_invite(&self, invite: EventId) -> Result<(), CoreError> {
        let invites = vec![(invite, None)];
        self.write(None, Body::InviteClose { invites }).await?;
        Ok(())
    }

    /// A link that tells a restored member where the group is.
    pub async fn device_link(&self) -> Result<String, CoreError> {
        Ok(self.whereabouts().await?.to_link())
    }

    /// Devices to ask: we ourselves, then whoever is online, then the others.
    async fn whereabouts(&self) -> Result<DeviceLink, CoreError> {
        let (own, mut online) = (self.node.device(), self.node.connected());
        let choose = move |journal: &mut Journal| {
            let mut peers = vec![own];
            online.retain(|device| journal.is_welcome(device));
            peers.append(&mut online);
            for device in journal.active_devices() {
                if !peers.contains(&device) {
                    peers.push(device);
                }
            }
            peers.truncate(MAX_INVITE_PEERS);
            DeviceLink {
                group: journal.group(),
                peers,
            }
        };
        Ok(self.node.journal(choose).await?)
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

    /// Our own message, or any if we are an admin.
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

    pub async fn add_channel(&self, name: &str, kind: ChannelKind) -> Result<ChannelId, CoreError> {
        let name = name.into();
        let created = self.write(None, Body::ChannelCreate { name, kind }).await?;
        Ok(ChannelId(created))
    }

    pub async fn rename_channel(&self, channel: ChannelId, name: &str) -> Result<(), CoreError> {
        let name = named(name)?;
        self.write(Some(channel), Body::ChannelRename { name })
            .await?;
        Ok(())
    }

    /// With everything that was said there.
    pub async fn delete_channel(&self, channel: ChannelId) -> Result<(), CoreError> {
        self.write(Some(channel), Body::ChannelDelete).await?;
        Ok(())
    }

    /// Writes down how much of this person we have seen. What comes to light
    /// later counts as said after the decision, whatever its date is. A decision
    /// about ourselves takes our phrase: a thief who has a computer of ours could
    /// make it otherwise.
    async fn decide(
        &self,
        user: UserId,
        phrase: Option<&str>,
        decision: impl FnOnce(Seen) -> Body + Send + 'static,
    ) -> Result<(), CoreError> {
        let owner = (user == self.user()).then(|| self.owner(phrase));
        let decide = move |journal: &mut Journal| vec![decision(journal.seen(&user))];
        Ok(self.node.decide(owner.transpose()?, decide).await?)
    }

    fn owner(&self, phrase: Option<&str>) -> Result<UserKey, CoreError> {
        let owner = UserKey::from_phrase(phrase.ok_or(CoreError::PhraseNeeded)?);
        let owner = owner.map_err(|_| IdentityError::BadPhrase)?;
        match owner.id() == self.user() {
            true => Ok(owner),
            false => Err(CoreError::PhraseNeeded),
        }
    }

    pub async fn standing(&self) -> Result<Standing, CoreError> {
        let (me, device) = (self.user(), self.node.device());
        let find = move |journal: &mut Journal| {
            let timeline = journal.timeline();
            Ok(match timeline.members().get(&me) {
                None => Standing::Out,
                Some(_) if timeline.last_valid_seq(&me, &device).is_some() => Standing::CutOff,
                Some(member) if member.suspended => Standing::Suspended,
                Some(_) => Standing::Member,
            })
        };
        self.read(find).await
    }

    /// The members about whom we may decide.
    pub async fn juniors(&self) -> Result<Vec<UserId>, CoreError> {
        let me = self.user();
        let find = move |journal: &mut Journal| {
            let timeline = journal.timeline();
            let everyone = timeline.members().keys().copied();
            let juniors = everyone.filter(|user| timeline.may_decide_about(&me, user));
            Ok(juniors.collect())
        };
        self.read(find).await
    }

    /// An admin decides about those who became admins later, and about everyone
    /// who is not one.
    pub async fn set_role(&self, user: UserId, role: Role) -> Result<(), CoreError> {
        self.change_role(user, role, None).await
    }

    /// Stops being an admin.
    pub async fn step_down(&self, phrase: &str) -> Result<(), CoreError> {
        self.change_role(self.user(), Role::Member, Some(phrase))
            .await
    }

    async fn change_role(
        &self,
        user: UserId,
        role: Role,
        phrase: Option<&str>,
    ) -> Result<(), CoreError> {
        let decision = move |seen| Body::MemberRole {
            user,
            role,
            seen,
            owner_sig: None,
        };
        self.decide(user, phrase, decision).await
    }

    /// Removes a person. Those who have left can be removed too: that puts an end
    /// to what may still come from them.
    pub async fn remove(&self, user: UserId) -> Result<(), CoreError> {
        self.take_out(user, None).await
    }

    /// Leaves the group.
    pub async fn leave(&self, phrase: &str) -> Result<(), CoreError> {
        self.take_out(self.user(), Some(phrase)).await
    }

    async fn take_out(&self, user: UserId, phrase: Option<&str>) -> Result<(), CoreError> {
        let decision = move |seen| Body::MemberRemove {
            user,
            seen,
            owner_sig: None,
        };
        self.decide(user, phrase, decision).await
    }

    /// Until this is taken back, nobody accepts anything from the person, and
    /// voice rooms are closed to them. An admin stops being one.
    pub async fn suspend(&self, user: UserId, suspended: bool) -> Result<(), CoreError> {
        let decision = move |journal: &mut Journal| {
            let seen = journal.seen(&user);
            vec![Body::MemberSuspend {
                user,
                suspended,
                seen,
            }]
        };
        Ok(self.node.decide(None, decision).await?)
    }

    /// What this person has decided about the group and what still holds, from the
    /// oldest to the newest. Of our own decisions, only those from our other
    /// computers.
    pub async fn decisions_of(&self, user: UserId) -> Result<Vec<Decision>, CoreError> {
        self.read(move |journal| journal.decisions_of(&user)).await
    }

    /// It was not the person who decided this, but the thief of that computer. So
    /// neither this nor anything that was written there later counts. If we are
    /// that person, this takes our phrase, otherwise it takes an admin.
    pub async fn disown(&self, decision: &Decision, phrase: Option<&str>) -> Result<(), CoreError> {
        let (id, last_valid_seq) = (decision.id, decision.seq.saturating_sub(1));
        self.cut_off(
            decision.author,
            decision.device,
            Some(last_valid_seq),
            phrase,
        )
        .await?;
        let stands =
            move |journal: &mut Journal| journal.timeline().control_verdict(&id) == Some(Ok(()));
        match self.node.journal(stands).await? {
            true => Err(CoreError::StillStands),
            false => Ok(()),
        }
    }

    /// Cuts off a device after the last event that we have from it. If it is
    /// ours, this takes our phrase.
    pub async fn revoke(&self, device: DeviceId, phrase: Option<&str>) -> Result<(), CoreError> {
        let me = self.user();
        let find = move |journal: &mut Journal| {
            let owners: Vec<_> = journal.timeline().owners(&device).collect();
            let ours = owners.iter().find(|owner| **owner == me);
            ours.or(owners.first()).copied()
        };
        let user = self.node.journal(find).await?.ok_or(CoreError::Unknown)?;
        self.cut_off(user, device, None, phrase).await
    }

    async fn cut_off(
        &self,
        user: UserId,
        device: DeviceId,
        last_valid_seq: Option<u64>,
        phrase: Option<&str>,
    ) -> Result<(), CoreError> {
        let is_ours = user == self.user();
        let owner = is_ours.then(|| self.owner(phrase)).transpose()?;
        let revoke = move |journal: &mut Journal| {
            let last_seq = || journal.last_seq(&user, &device);
            vec![Body::DeviceRevoke {
                user,
                device,
                last_valid_seq: last_valid_seq.unwrap_or_else(last_seq),
                owner_sig: None,
            }]
        };
        Ok(self.node.decide(owner, revoke).await?)
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        self.dialer.abort();
    }
}

async fn start(config: &Config, journal: Journal, identity: &Identity) -> Result<Node, NodeError> {
    let files = config.data_dir.join(FILES);
    let (sound, screens, net) = (&config.sound, &config.screens, &config.net);
    Node::start(
        journal,
        identity.clone(),
        files,
        sound.clone(),
        screens.clone(),
        net.clone(),
    )
    .await
}

fn lock(folder: &Path) -> Result<File, CoreError> {
    std::fs::create_dir_all(folder)?;
    let file = File::create(folder.join(LOCK))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(CoreError::AlreadyRunning),
        Err(TryLockError::Error(e)) => Err(e.into()),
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

/// The keys of a group that we have left or did not get into. If we are in it,
/// that is an error, unless these keys may be replaced.
fn leftover_keys(
    config: &Config,
    may_replace: impl Fn(&Identity) -> bool,
) -> Result<Option<Keys>, CoreError> {
    let keys = Keys::load(&*config.keys)?;
    if let Some(keys) = &keys
        && !may_replace(&keys.identity)
        && joined(config, &keys.identity)?.is_some()
    {
        return Err(CoreError::AlreadyInGroup);
    }
    Ok(keys)
}

/// The history of a group that we are in. After an attempt to join that was
/// cut short we may be a member already, but nobody knows this device.
fn joined(config: &Config, identity: &Identity) -> Result<Option<Journal>, CoreError> {
    let path = config.data_dir.join(HISTORY);
    if !path.exists() {
        return Ok(None);
    }
    let now_ms = (config.net.now_ms)();
    let journal = Journal::open(Store::open(&path)?, identity.device.id(), now_ms)?;
    let (user, device) = (identity.user(), identity.device.id());
    Ok(journal.filter(|journal| {
        let timeline = journal.timeline();
        timeline.members().contains_key(&user) && timeline.has_device(&user, &device)
    }))
}

fn has_history(folder: &Path) -> Result<bool, CoreError> {
    let path = folder.join(HISTORY);
    Ok(path.exists() && !Store::open(&path)?.is_empty()?)
}

/// Makes room for another history. The old one is never deleted, it gets
/// another name: it may be the only copy. Its files go with it. Returns where
/// it is now, or `None` if there was nothing in it.
async fn set_aside(folder: &Path) -> Result<Option<Old>, CoreError> {
    let path = folder.join(HISTORY);
    if !path.exists() {
        return Ok(None);
    }
    if !has_history(folder)? {
        for suffix in SIDE_FILES {
            match std::fs::remove_file(with_suffix(&path, suffix)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        return Ok(None);
    }
    let free = (1..).map(|n| Old {
        history: folder.join(format!("history-old-{n}.db")),
        files: folder.join(format!("files-old-{n}")),
    });
    let mut free = free.filter(|old| !old.history.exists() && !old.files.exists());
    let old = free.next().expect("numbers do not end");
    // If this fails, everything is still in its place.
    move_folder(&folder.join(FILES), &old.files).await?;
    rename(&path, &old.history)?;
    Ok(Some(old))
}

/// Where an old history is.
struct Old {
    history: PathBuf,
    files: PathBuf,
}

/// Windows does not move a folder while someone is reading a file in it, an
/// antivirus for example.
async fn move_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut tries = 0;
    loop {
        match std::fs::rename(from, to) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) if tries < 20 => tries += 1,
            moved => return moved,
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

/// SQLite keeps the newest changes in files next to the database.
const SIDE_FILES: [&str; 3] = ["", "-wal", "-shm"];

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn rename(from: &Path, to: &Path) -> Result<(), CoreError> {
    for suffix in SIDE_FILES {
        match std::fs::rename(with_suffix(from, suffix), with_suffix(to, suffix)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    Ok(())
}
