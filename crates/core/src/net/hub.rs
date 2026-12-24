//! What all sessions of this device share.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use aravan_protocol::{
    Body, ChannelId, DeviceId, EventId, SignedEvent, UserId, VerifiedEvent, VersionVector,
};
use iroh::endpoint::Connection;
use tokio::sync::{Semaphore, broadcast, watch};

use super::desk::Desk;
use super::{NetConfig, NodeError, PathInfo, SessionEnd};
use crate::CoreEvent;
use crate::identity::Identity;
use crate::journal::{Journal, JournalError, Received};
use crate::store::Stored;

pub(crate) struct Hub {
    pub desk: Desk,
    pub identity: Identity,
    pub config: NetConfig,
    pub events: broadcast::Sender<CoreEvent>,
    /// Changes when there is something new to send.
    pub news: watch::Sender<u64>,
    /// Old events are asked from one peer at a time, or everyone would send
    /// the same history to someone who comes back after a month.
    pub catch_up: Arc<Semaphore>,
    /// Changes when a peer has nothing more for us.
    pub caught_up: watch::Sender<u64>,
    /// Devices that are being let in, with their owners if we know them. They
    /// are not in the group yet, but we already talk.
    guests: Mutex<HashMap<DeviceId, Option<UserId>>>,
    sessions: Mutex<HashMap<DeviceId, Live>>,
    next_session: AtomicU64,
}

struct Live {
    session: u64,
    dialer: DeviceId,
    connection: Connection,
}

/// Keeps the session in the list while it runs.
pub(crate) struct Registered {
    hub: Arc<Hub>,
    device: DeviceId,
    session: u64,
}

impl Hub {
    pub fn new(journal: Journal, identity: Identity, config: NetConfig) -> Hub {
        Hub {
            desk: Desk::new(journal),
            identity,
            config,
            events: broadcast::channel(1024).0,
            news: watch::channel(0).0,
            catch_up: Arc::new(Semaphore::new(1)),
            caught_up: watch::channel(0).0,
            guests: Mutex::default(),
            sessions: Mutex::default(),
            next_session: AtomicU64::new(0),
        }
    }

    pub fn emit(&self, event: CoreEvent) {
        // Nobody listens while the window is closed.
        let _ = self.events.send(event);
    }

    pub fn now_ms(&self) -> u64 {
        (self.config.now_ms)()
    }

    pub async fn have(&self) -> Result<VersionVector, SessionEnd> {
        Ok(self.desk.run(|journal| journal.have().clone()).await?)
    }

    pub async fn offer(&self) -> Result<VersionVector, SessionEnd> {
        Ok(self.desk.run(|journal| journal.offer()).await?)
    }

    pub async fn is_welcome(&self, device: DeviceId) -> Result<bool, SessionEnd> {
        let check = move |journal: &mut Journal| journal.is_welcome(&device);
        Ok(self.desk.run(check).await?)
    }

    /// Whose device this is.
    pub async fn owner(&self, device: DeviceId) -> Result<Option<UserId>, SessionEnd> {
        let find = move |journal: &mut Journal| {
            let mut members = journal.timeline().members().iter();
            let owner = members.find(|(_, member)| member.devices.contains_key(&device));
            owner.map(|(user, _)| *user)
        };
        Ok(self.desk.run(find).await?)
    }

    /// Runs `f` on the journal. If the history cannot be written, stops
    /// everything: going on would send events that are not on the disk.
    pub async fn try_journal<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Journal) -> Result<T, JournalError> + Send + 'static,
    ) -> Result<T, NodeError> {
        let result = self.desk.run(f).await?;
        if let Err(e @ JournalError::Store(_)) = &result {
            tracing::error!("the history cannot be written: {e}");
            self.desk.close();
            self.emit(CoreEvent::Failed(e.to_string()));
            self.close_all();
        }
        Ok(result?)
    }

    pub async fn write(
        &self,
        channel: Option<ChannelId>,
        body: Body,
    ) -> Result<VerifiedEvent, NodeError> {
        let (identity, now_ms) = (self.identity.clone(), self.now_ms());
        let write = move |journal: &mut Journal| {
            let event = journal.write(&identity, channel, body, now_ms)?;
            let news = News::of(journal, std::slice::from_ref(&event), false)?;
            Ok((event, news))
        };
        let (event, news) = self.try_journal(write).await?;
        self.announce(news).await;
        Ok(event)
    }

    pub async fn receive(&self, events: Vec<SignedEvent>) -> Result<Received, SessionEnd> {
        let now_ms = self.now_ms();
        let receive = move |journal: &mut Journal| {
            let received = journal.receive(events, now_ms)?;
            let news = News::of(journal, &received.new, received.group_changed)?;
            Ok((received, news))
        };
        let result = self.try_journal(receive).await;
        let (received, news) = result.map_err(|_| SessionEnd::Stopped)?;
        for &(user, device) in &received.forks {
            self.emit(CoreEvent::LogForked { user, device });
        }
        if !received.new.is_empty() {
            self.announce(news).await;
        }
        Ok(received)
    }

    /// Tells the sessions and the interface about new events in the history.
    async fn announce(&self, news: News) {
        self.news.send_modify(|count| *count += 1);
        for id in news.messages {
            self.emit(CoreEvent::Message(id));
        }
        if news.group {
            self.emit(CoreEvent::GroupChanged);
        }
        if news.members {
            self.close_unwelcome().await;
        }
    }

    /// Talks to a device although it is not in the group yet.
    pub fn expect_guest(&self, device: DeviceId, owner: Option<UserId>) {
        self.guests.lock().unwrap().insert(device, owner);
    }

    async fn close_unwelcome(&self) {
        let devices = self.connected();
        let guests = self.guests.lock().unwrap().clone();
        let split = move |journal: &mut Journal| {
            let members = journal.timeline().members();
            let (welcome, others): (Vec<_>, Vec<_>) =
                devices.into_iter().partition(|d| journal.is_welcome(d));
            // A guest may stay while the owner is a member.
            let is_guest = |device: &DeviceId| match guests.get(device) {
                Some(Some(owner)) => members.contains_key(owner),
                Some(None) => true,
                None => false,
            };
            let unwelcome: Vec<_> = others.into_iter().filter(|d| !is_guest(d)).collect();
            (welcome, unwelcome)
        };
        let (welcome, unwelcome) = self.desk.run(split).await.unwrap_or_default();
        for device in welcome {
            // From now on it can be removed like anyone else.
            self.guests.lock().unwrap().remove(&device);
        }
        let sessions = self.sessions.lock().unwrap();
        for device in &unwelcome {
            if let Some(live) = sessions.get(device) {
                close(&live.connection, &SessionEnd::NotWelcome);
            }
        }
    }

    pub fn connected(&self) -> Vec<DeviceId> {
        self.sessions.lock().unwrap().keys().copied().collect()
    }

    pub fn disconnect(&self, device: DeviceId) {
        if let Some(live) = self.sessions.lock().unwrap().get(&device) {
            close(&live.connection, &SessionEnd::Closed);
        }
    }

    pub fn paths(&self) -> Vec<(DeviceId, PathInfo)> {
        let sessions = self.sessions.lock().unwrap();
        let info = |live: &Live| {
            let paths = live.connection.paths();
            let selected = paths.iter().find(|path| path.is_selected());
            PathInfo {
                direct: selected.as_ref().is_some_and(|path| path.is_ip()),
                rtt_ms: selected.map(|path| path.rtt().as_millis() as u32),
            }
        };
        let found = sessions.iter().map(|(device, live)| (*device, info(live)));
        found.collect()
    }

    pub fn close_all(&self) {
        for live in self.sessions.lock().unwrap().values() {
            close(&live.connection, &SessionEnd::Closed);
        }
    }

    /// Of two connections between the same devices, the one opened by the
    /// smaller id stays. Both sides decide the same way without asking.
    pub fn register(
        self: &Arc<Hub>,
        device: DeviceId,
        dialer: DeviceId,
        connection: Connection,
    ) -> Result<Registered, SessionEnd> {
        let session = self.next_session.fetch_add(1, Ordering::Relaxed);
        let mut sessions = self.sessions.lock().unwrap();
        if let Some(live) = sessions.get(&device) {
            if live.dialer < dialer {
                return Err(SessionEnd::Duplicate);
            }
            close(&live.connection, &SessionEnd::Duplicate);
        }
        let is_new = sessions
            .insert(
                device,
                Live {
                    session,
                    dialer,
                    connection,
                },
            )
            .is_none();
        drop(sessions);
        if is_new {
            self.emit(CoreEvent::PeerConnected(device));
        }
        Ok(Registered {
            hub: self.clone(),
            device,
            session,
        })
    }
}

impl Drop for Registered {
    fn drop(&mut self) {
        let mut sessions = self.hub.sessions.lock().unwrap();
        // It may have been replaced by a newer connection.
        if sessions
            .get(&self.device)
            .is_some_and(|live| live.session == self.session)
        {
            sessions.remove(&self.device);
            drop(sessions);
            self.hub.guests.lock().unwrap().remove(&self.device);
            self.hub.emit(CoreEvent::PeerDisconnected(self.device));
        }
    }
}

pub(crate) fn close(connection: &Connection, end: &SessionEnd) {
    connection.close(end.code().into(), b"");
}

/// What to tell the interface about.
struct News {
    messages: Vec<EventId>,
    group: bool,
    members: bool,
}

impl News {
    fn of(
        journal: &Journal,
        events: &[VerifiedEvent],
        group_changed: bool,
    ) -> Result<News, JournalError> {
        let mut news = News {
            messages: vec![],
            group: group_changed,
            members: group_changed,
        };
        for event in events {
            let kind = event.content.kind.as_str();
            if aravan_protocol::is_control_kind(kind) {
                (news.group, news.members) = (true, true);
            } else if !kind.starts_with("message.") {
                news.group = true;
            } else if let Some((_, Stored::Accepted)) = journal.store().event(&event.id)? {
                news.messages.push(match event.body() {
                    Ok(Body::MessageEdit { target, .. } | Body::MessageDelete { target }) => target,
                    _ => event.id,
                });
            }
        }
        Ok(news)
    }
}
