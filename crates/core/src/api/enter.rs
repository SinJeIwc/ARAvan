//! Getting into a group: opening the one that is here, founding, joining, and
//! coming back with the 24 words.

use std::fs::{File, TryLockError};
use std::path::Path;
use std::sync::Arc;

use aravan_protocol::{Body, BodyError, DeviceLink, MAX_NAME_BYTES, Ticket, UserKey};

use super::computers::{Others, introduce};
use super::meaning::keep_counting;
use super::way::{FILES, HISTORY, Way, group_here, has_history, set_aside, settle};
use super::{Config, Core, CoreError};
use crate::identity::{Founding, Identity, IdentityError, KeyStore, Keys};
use crate::journal::{Journal, JournalError};
use crate::net::{How, Node, NodeError, keep_connected};
use crate::search::Meaning;
use crate::store::Store;

const LOCK: &str = "lock";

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
        settle(&config).await?;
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
        // Before 0.2.0 nobody said it, and a folder may move to another computer.
        introduce(&node, &config.computer).await;
        Ok(Some(Core::run(
            node,
            identity,
            config.keys,
            config.meaning,
            lock,
        )))
    }

    /// Whether [`Core::open`] has something to open.
    pub async fn has_group(config: &Config) -> Result<bool, CoreError> {
        let _lock = lock(&config.data_dir)?;
        settle(config).await?;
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
    /// name. If it does not work, that group is still here.
    pub async fn create_instead(
        config: Config,
        group: &str,
        name: &str,
    ) -> Result<Core, CoreError> {
        Core::found(config, group, name, Here::GivenUp).await
    }

    async fn found(config: Config, group: &str, name: &str, here: Here) -> Result<Core, CoreError> {
        fits(group)?;
        fits(name)?;
        let lock = lock(&config.data_dir)?;
        settle(&config).await?;
        if here == Here::Stays {
            leftover_keys(&config, |_| false)?;
        }
        let folder = &config.data_dir;
        // An old version may still need the keys that are here.
        has_history(folder)?;
        let now_ms = (config.net.now_ms)();
        let founding = Founding::new(now_ms)?;
        let identity = &founding.keys.identity;
        let way = Way::begin(&config, &founding.keys, true)?;
        let begin = async {
            way.clear(folder).await?;
            let store = Store::open(&folder.join(HISTORY))?;
            let mut journal = Journal::create(store, &founding, group)?;
            let name = name.into();
            let profile = Body::ProfileUpdate { name, avatar: None };
            journal.write(identity, None, profile, now_ms)?;
            Ok(start(&config, journal, identity).await?)
        };
        match begin.await {
            Ok(node) => {
                Way::end(&config, &founding.keys);
                introduce(&node, &config.computer).await;
                Ok(Core::run(
                    node,
                    founding.keys.identity,
                    config.keys,
                    config.meaning,
                    lock,
                ))
            }
            Err(e) => {
                // Nobody can find it any more, or it would seem to be there.
                if group_here(folder)? == Some(identity.group()) {
                    set_aside(folder).await?;
                }
                if !way.back(&config).await? {
                    config.keys.delete()?;
                }
                Err(e)
            }
        }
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
        fits(name)?;
        let lock = lock(&config.data_dir)?;
        settle(&config).await?;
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
        let keys = match left.filter(|keys| same_group(&keys.identity)) {
            Some(keys) => keys,
            None => Keys::of_newcomer(link.group)?,
        };
        let way = Way::begin(&config, &keys, here == Here::GivenUp)?;
        let how = How::Invite(ticket);
        match Core::enter(&config, &way, &keys.identity, link, how, Some(name)).await {
            Ok(node) => {
                Way::end(&config, &keys);
                Ok(Core::run(
                    node,
                    keys.identity,
                    config.keys,
                    config.meaning,
                    lock,
                ))
            }
            Err(e) => {
                way.back(&config).await?;
                Err(e)
            }
        }
    }

    /// Brings a member in on one more computer. If the old one was revoked and
    /// is found again, it does not know that, and this brings it back too.
    pub async fn recover(
        config: Config,
        phrase: &str,
        link: &str,
        others: Others,
    ) -> Result<Core, CoreError> {
        let link = DeviceLink::from_link(link)?;
        let lock = lock(&config.data_dir)?;
        settle(&config).await?;
        let user = UserKey::from_phrase(phrase).map_err(|_| IdentityError::BadPhrase)?;
        let same_person =
            |identity: &Identity| (identity.group(), identity.user()) == (link.group, user.id());
        match leftover_keys(&config, same_person) {
            Ok(_) | Err(CoreError::Identity(IdentityError::Damaged)) => {}
            Err(e) => return Err(e),
        }
        let keys = Keys::of_member(&user, link.group)?;
        let way = Way::begin(&config, &keys, true)?;
        let how = match others {
            Others::Gone => How::Recovery(user),
            Others::Kept => How::Another,
        };
        match Core::enter(&config, &way, &keys.identity, link, how, None).await {
            Ok(node) => {
                Way::end(&config, &keys);
                Ok(Core::run(
                    node,
                    keys.identity,
                    config.keys,
                    config.meaning,
                    lock,
                ))
            }
            Err(e) => {
                if !way.back(&config).await? {
                    config.keys.delete()?;
                }
                Err(e)
            }
        }
    }

    async fn enter(
        config: &Config,
        way: &Way,
        identity: &Identity,
        link: DeviceLink,
        how: How,
        name: Option<&str>,
    ) -> Result<Node, CoreError> {
        let folder = &config.data_dir;
        // Someone who comes back to a group goes on with what they have.
        if group_here(folder)? != Some(link.group) {
            way.clear(folder).await?;
        }
        let store = Store::open(&folder.join(HISTORY))?;
        let journal = Journal::empty(store, link.group, identity.device.id())?;
        let node = start(config, journal, identity).await?;
        if let Err(e) = node.join(&link.peers, how, name).await {
            node.stop().await;
            return Err(e.into());
        }
        // We are in, so an error here must not look as if we were not.
        if let Err(e) = node.journal(|journal| journal.begin_from_here()).await? {
            tracing::warn!("cannot mark the old messages: {e}");
        }
        introduce(&node, &config.computer).await;
        Ok(node)
    }

    fn run(
        node: Node,
        identity: Identity,
        keys: Arc<dyn KeyStore>,
        meaning: Option<Arc<dyn Meaning>>,
        lock: File,
    ) -> Core {
        let node = Arc::new(node);
        let dialer = tokio::spawn(keep_connected(node.clone()));
        let counter = meaning
            .clone()
            .map(|meaning| keep_counting(node.clone(), meaning));
        Core {
            node,
            identity,
            keys,
            dialer,
            meaning,
            counter,
            _lock: lock,
        }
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

/// Better now than when the old group is gone.
fn fits(name: &str) -> Result<(), CoreError> {
    match name.len() <= MAX_NAME_BYTES {
        true => Ok(()),
        false => Err(JournalError::from(BodyError::Limit("name")).into()),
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
pub(super) fn joined(config: &Config, identity: &Identity) -> Result<Option<Journal>, CoreError> {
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
