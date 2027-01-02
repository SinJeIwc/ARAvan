//! What all sessions of this device share.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aravan_media::screen::Screens;
use aravan_media::sound::Sound;
use aravan_protocol::{
    Body, ChannelId, DeviceId, Presence, Seat, SignedEvent, UserId, UserKey, VerifiedEvent,
    VersionVector,
};
use iroh::endpoint::Connection;
use tokio::sync::{Semaphore, broadcast, watch};
use tokio::time::{Instant, timeout};

use super::desk::Desk;
use super::files::Files;
use super::guess::Link;
use super::screen::Shows;
use super::session::FAREWELL;
use super::voice::{Heard, Voices};
use super::{NetConfig, NodeError, PathInfo, SessionEnd};
use crate::CoreEvent;
use crate::identity::Identity;
use crate::journal::{Journal, JournalError, Received};
use crate::store::Stored;
use crate::unread::Notice;

pub(crate) struct Hub {
    pub desk: Desk,
    pub files: Files,
    pub voices: Voices,
    pub shows: Shows,
    /// What our person is doing, for the friends.
    pub presence: watch::Sender<Presence>,
    /// Whether our person is at this computer. Also changes when they have
    /// read something.
    pub own: watch::Sender<bool>,
    pub identity: Identity,
    pub config: NetConfig,
    pub events: broadcast::Sender<CoreEvent>,
    /// Changes when there is something new to send.
    pub news: watch::Sender<u64>,
    /// Changes when names, avatars or rights may have changed.
    pub people: watch::Sender<u64>,
    /// Changes when someone, also we, has come, gone or taken another seat.
    pub moves: watch::Sender<u64>,
    /// Held by whoever is fetching avatars.
    pub pictures: Semaphore,
    /// Old events are asked from one peer at a time, or everyone would send
    /// the same history to someone who comes back after a month.
    pub catch_up: Arc<Semaphore>,
    /// Changes when a peer has nothing more for us.
    pub caught_up: watch::Sender<u64>,
    sessions: Mutex<HashMap<DeviceId, Live>>,
    /// Devices of those who are suspended.
    suspended: Arc<Mutex<HashSet<DeviceId>>>,
    /// How many sessions are open.
    open: watch::Sender<usize>,
    /// Set once, when the program is about to stop.
    leaving: watch::Sender<bool>,
    next_session: AtomicU64,
}

/// Pieces of files at the same time from one friend. All of them are in the
/// memory.
pub(crate) const LANES: usize = 4;

struct Live {
    session: u64,
    since: Instant,
    dialer: DeviceId,
    connection: Connection,
    pieces: Arc<Semaphore>,
    guest: Option<Guest>,
    /// What the friend is doing. `None` until they have told it.
    presence: Option<Presence>,
    /// This is another computer of our person, and they are sitting at it.
    is_used: bool,
}

impl Live {
    fn path(&self) -> PathInfo {
        let paths = self.connection.paths();
        let selected = paths.iter().find(|path| path.is_selected());
        PathInfo {
            direct: selected.as_ref().is_some_and(|path| path.is_ip()),
            rtt_ms: selected.map(|path| path.rtt().as_millis() as u32),
        }
    }
}

/// Someone who can be asked for files.
#[derive(Clone)]
pub(crate) struct Friend {
    pub device: DeviceId,
    /// Never comes again, unlike the id that a connection has itself.
    pub session: u64,
    pub connection: Connection,
    /// Room for the pieces that come from them.
    pub pieces: Arc<Semaphore>,
}

/// Why we talk to a device that is not in the group, while it is getting in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Guest {
    /// It belongs to this member, and its first event is still to come.
    Of(UserId),
    /// We are the one who is getting in, and do not know anyone yet.
    Host,
}

/// Keeps the session in the list while it runs.
pub(crate) struct Registered {
    hub: Arc<Hub>,
    device: DeviceId,
    pub session: u64,
}

impl Hub {
    /// `folder` is for the files.
    pub fn new(
        journal: Journal,
        identity: Identity,
        folder: PathBuf,
        sound: Arc<dyn Sound>,
        screens: Screens,
        config: NetConfig,
    ) -> io::Result<Hub> {
        Ok(Hub {
            files: Files::new(folder, config.album_speed)?,
            voices: Voices::new(sound),
            shows: Shows::new(screens),
            presence: watch::Sender::default(),
            own: watch::Sender::default(),
            suspended: Arc::new(Mutex::new(journal.suspended_devices())),
            desk: Desk::new(journal),
            identity,
            config,
            events: broadcast::channel(1024).0,
            news: watch::channel(0).0,
            people: watch::channel(0).0,
            moves: watch::channel(0).0,
            pictures: Semaphore::new(1),
            catch_up: Arc::new(Semaphore::new(1)),
            caught_up: watch::channel(0).0,
            sessions: Mutex::default(),
            open: watch::Sender::new(0),
            leaving: watch::Sender::new(false),
            next_session: AtomicU64::new(0),
        })
    }

    pub fn emit(&self, event: CoreEvent) {
        // Nobody listens while the window is closed.
        let _ = self.events.send(event);
    }

    pub fn moved(&self) {
        self.moves.send_modify(|count| *count += 1);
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
        let find = move |journal: &mut Journal| journal.owner(&device);
        Ok(self.desk.run(find).await?)
    }

    /// Runs `f` on the journal. If the history cannot be written, stops
    /// everything: going on would send events that are not on the disk.
    pub async fn try_journal<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Journal) -> Result<T, JournalError> + Send + 'static,
    ) -> Result<T, NodeError> {
        let result = self.desk.attempt(f).await?;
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
            let mut events = vec![event.clone()];
            events.extend(journal.confirm_guests(&identity, now_ms)?);
            Ok((event, News::of_own(journal, &events)?))
        };
        let (event, news) = self.try_journal(write).await?;
        self.announce(news).await;
        Ok(event)
    }

    /// Decisions about the group, all of them or none. They depend on the
    /// history, so nothing comes in between. See [`Journal::write_all`].
    pub async fn decide(
        &self,
        owner: Option<UserKey>,
        decisions: impl FnOnce(&mut Journal) -> Vec<Body> + Send + 'static,
    ) -> Result<(), NodeError> {
        let decide = move |journal: &mut Journal, identity: &Identity, now_ms| {
            let bodies = decisions(journal);
            journal.write_all(identity, owner.as_ref(), None, bodies, now_ms)
        };
        self.write_with(decide).await?;
        Ok(())
    }

    /// The same for events that the journal puts together itself. Returns them.
    pub async fn write_with(
        &self,
        write: impl FnOnce(&mut Journal, &Identity, u64) -> Result<Vec<VerifiedEvent>, JournalError>
        + Send
        + 'static,
    ) -> Result<Vec<VerifiedEvent>, NodeError> {
        let (identity, now_ms) = (self.identity.clone(), self.now_ms());
        let write = move |journal: &mut Journal| {
            let written = write(journal, &identity, now_ms)?;
            let mut events = written.clone();
            events.extend(journal.confirm_guests(&identity, now_ms)?);
            Ok((written, News::of_own(journal, &events)?))
        };
        let (written, news) = self.try_journal(write).await?;
        self.announce(news).await;
        Ok(written)
    }

    /// If we are an admin: from now on whoever has a link that was used cannot
    /// let in someone else with it. Called when we know as much as our friends,
    /// because they may have said it already.
    pub async fn confirm_guests(&self) -> Result<(), SessionEnd> {
        let (identity, now_ms) = (self.identity.clone(), self.now_ms());
        let confirm = move |journal: &mut Journal| {
            let events = journal.confirm_guests(&identity, now_ms)?;
            let news = News::of_own(journal, &events)?;
            Ok((!events.is_empty()).then_some(news))
        };
        let news = self.try_journal(confirm).await;
        if let Some(news) = news.map_err(|_| SessionEnd::Stopped)? {
            self.announce(news).await;
        }
        Ok(())
    }

    pub async fn receive(&self, events: Vec<SignedEvent>) -> Result<Received, SessionEnd> {
        let (me, now_ms) = (self.identity.user(), self.now_ms());
        let receive = move |journal: &mut Journal| {
            let received = journal.receive(events, now_ms)?;
            let mut news = News::of(journal, &received.new, received.group_changed)?;
            news.files = journal.files_changed();
            for event in &received.new {
                if event.content.kind == "message.create" {
                    news.notices.extend(journal.notice(&me, &event.id, now_ms)?);
                }
            }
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
        for event in news.messages {
            self.emit(event);
        }
        for notice in news.notices {
            self.emit(CoreEvent::Notice(Box::new(notice)));
        }
        if news.files {
            self.files.look_again();
        }
        if news.album {
            self.emit(CoreEvent::Album);
        }
        if news.members {
            self.look_who_is_suspended().await;
            // A computer of ours may have come in.
            self.tell_own();
        }
        if news.group {
            self.people.send_modify(|count| *count += 1);
            self.emit(CoreEvent::GroupChanged);
            self.leave_lost_room().await;
        }
        if news.members {
            self.close_unwelcome().await;
        }
    }

    /// Whoever is suspended has no seat for us, whatever they say.
    async fn look_who_is_suspended(&self) {
        let known = self.suspended.clone();
        let look = move |journal: &mut Journal| {
            let now = journal.suspended_devices();
            // In here nobody can overtake us with older news.
            let before = std::mem::replace(&mut *known.lock().unwrap(), now.clone());
            (before, now)
        };
        let Ok((before, now)) = self.desk.run(look).await else {
            return;
        };
        if before == now {
            return;
        }
        for device in now.difference(&before) {
            self.dismiss_viewer(device);
            self.voices.forget(&Heard::Voice(*device));
        }
        self.set_volumes().await;
        self.moved();
        self.emit(CoreEvent::Presence);
    }

    /// Closes the connections to those who are not in the group any more.
    async fn close_unwelcome(&self) {
        let live: Vec<_> = {
            let sessions = self.sessions.lock().unwrap();
            let live = sessions.iter().map(|(device, live)| (*device, live.guest));
            live.collect()
        };
        let filter = move |journal: &mut Journal| -> Vec<DeviceId> {
            let gone = live
                .into_iter()
                .filter(|(d, guest)| !may_stay(journal, d, *guest));
            gone.map(|(device, _)| device).collect()
        };
        for device in self.desk.run(filter).await.unwrap_or_default() {
            if let Some(live) = self.sessions.lock().unwrap().get(&device) {
                close(&live.connection, &SessionEnd::NotWelcome);
            }
        }
    }

    /// Whether the connection to a device may go on.
    pub async fn may_stay(
        &self,
        device: DeviceId,
        guest: Option<Guest>,
    ) -> Result<bool, SessionEnd> {
        let check = move |journal: &mut Journal| may_stay(journal, &device, guest);
        Ok(self.desk.run(check).await?)
    }

    /// We have the whole history now, so our host is judged like anyone else.
    pub async fn caught_up(&self, device: DeviceId) -> Result<(), SessionEnd> {
        if let Some(live) = self.sessions.lock().unwrap().get_mut(&device)
            && live.guest == Some(Guest::Host)
        {
            live.guest = None;
        }
        self.close_unwelcome().await;
        self.caught_up.send_modify(|count| *count += 1);
        self.confirm_guests().await
    }

    pub fn connected(&self) -> Vec<DeviceId> {
        self.sessions.lock().unwrap().keys().copied().collect()
    }

    /// Those whom [`Hub::friends`] gives, by their sessions.
    pub fn online(&self) -> HashSet<u64> {
        let sessions = self.sessions.lock().unwrap();
        sessions.values().map(|live| live.session).collect()
    }

    pub fn friends(&self) -> Vec<Friend> {
        let sessions = self.sessions.lock().unwrap();
        let friends = sessions.iter().map(|(device, live)| Friend {
            device: *device,
            session: live.session,
            connection: live.connection.clone(),
            pieces: live.pieces.clone(),
        });
        friends.collect()
    }

    /// Those who have told that they sit in no room, by their sessions. The
    /// others need their connection for something better than old photos.
    pub fn idle(&self) -> HashSet<u64> {
        let sessions = self.sessions.lock().unwrap();
        let is_idle = |live: &&Live| {
            let presence = live.presence.as_ref();
            presence.is_some_and(|presence| presence.room.is_none())
        };
        let idle = sessions.values().filter(is_idle);
        idle.map(|live| live.session).collect()
    }

    /// Whether we sit in a room. Whoever shows a screen does.
    pub fn is_in_room(&self) -> bool {
        self.presence.borrow().room.is_some()
    }

    /// Resolves when we enter a room.
    pub async fn enters_room(&self) {
        let mut presence = self.presence.subscribe();
        let entered = presence.wait_for(|presence| presence.room.is_some());
        let _ = entered.await;
    }

    /// Remembers what a friend is doing now.
    pub async fn see(&self, device: DeviceId, session: u64, presence: Presence) {
        let was_in = {
            let mut sessions = self.sessions.lock().unwrap();
            let live = sessions.get_mut(&device);
            let Some(live) = live.filter(|live| live.session == session) else {
                return;
            };
            live.presence.replace(presence.clone())
        };
        self.moved();
        let was_in = was_in.unwrap_or_default();
        if was_in == presence {
            return;
        }
        self.leave_lost_room().await;
        let room = |presence: &Presence| presence.room.as_ref().map(|seat| seat.channel);
        let ours = self.voices.room();
        if room(&presence) != room(&was_in) {
            self.dismiss_viewer(&device);
            if ours.is_some() && room(&presence) == ours {
                self.set_volumes().await;
            } else {
                self.voices.forget(&Heard::Voice(device));
            }
        }
        self.emit(CoreEvent::Presence);
    }

    pub fn see_used(&self, device: DeviceId, session: u64, is_used: bool) {
        let mut sessions = self.sessions.lock().unwrap();
        let live = sessions.get_mut(&device);
        if let Some(live) = live.filter(|live| live.session == session) {
            live.is_used = is_used;
        }
    }

    /// Whether our person is sitting at another computer.
    pub fn is_used_elsewhere(&self) -> bool {
        let sessions = self.sessions.lock().unwrap();
        sessions.values().any(|live| live.is_used)
    }

    pub fn seat(&self, device: &DeviceId) -> Option<Seat> {
        let sessions = self.sessions.lock().unwrap();
        self.presence_of(device, sessions.get(device)?)?
            .room
            .clone()
    }

    /// `None` also for those who are suspended.
    fn presence_of<'a>(&self, device: &DeviceId, live: &'a Live) -> Option<&'a Presence> {
        let is_suspended = self.suspended.lock().unwrap().contains(device);
        live.presence.as_ref().filter(|_| !is_suspended)
    }

    /// Whether we are in the room where the friend shows this screen. `None`
    /// if we cannot know it, because the friend is offline.
    pub fn shows_us(&self, device: &DeviceId, take: u32) -> Option<bool> {
        let ours = self
            .presence
            .borrow()
            .room
            .as_ref()
            .map(|seat| seat.channel);
        let sessions = self.sessions.lock().unwrap();
        let live = sessions.get(device)?;
        live.presence.as_ref()?;
        let seat = self.presence_of(device, live);
        let seat = seat.and_then(|presence| presence.room.as_ref());
        Some(seat.is_some_and(|seat| {
            let shown = seat.screen.as_ref().map(|screen| screen.take);
            Some(seat.channel) == ours && shown == Some(take)
        }))
    }

    pub fn connection(&self, device: &DeviceId) -> Option<Connection> {
        let sessions = self.sessions.lock().unwrap();
        sessions.get(device).map(|live| live.connection.clone())
    }

    /// Everyone in the rooms, ourselves too.
    pub fn seats(&self) -> Vec<(DeviceId, Seat)> {
        let own = self.presence.borrow().room.clone();
        let own = own.map(|seat| (self.identity.device.id(), seat));
        let sessions = self.sessions.lock().unwrap();
        let seat = |(device, live): (&DeviceId, &Live)| {
            let presence = self.presence_of(device, live)?;
            Some((*device, presence.room.clone()?))
        };
        let theirs = sessions.iter().filter_map(seat);
        own.into_iter().chain(theirs).collect()
    }

    /// Those in the room who want to hear us.
    pub fn listeners(&self, channel: ChannelId) -> Vec<(DeviceId, Connection)> {
        let sessions = self.sessions.lock().unwrap();
        let listens = |device: &DeviceId, live: &Live| {
            let presence = self.presence_of(device, live);
            let seat = presence.and_then(|presence| presence.room.as_ref());
            seat.is_some_and(|seat| seat.channel == channel && !seat.deaf)
        };
        let listeners = sessions
            .iter()
            .filter(|(device, live)| listens(device, live));
        listeners
            .map(|(device, live)| (*device, live.connection.clone()))
            .collect()
    }

    pub fn who_types(&self) -> Vec<(DeviceId, ChannelId)> {
        let sessions = self.sessions.lock().unwrap();
        let types = |(device, live): (&DeviceId, &Live)| {
            let presence = self.presence_of(device, live)?;
            Some((*device, presence.typing?))
        };
        sessions.iter().filter_map(types).collect()
    }

    pub fn count_sessions(&self) -> watch::Receiver<usize> {
        self.open.subscribe()
    }

    pub fn sessions(&self) -> usize {
        *self.open.borrow()
    }

    pub fn disconnect(&self, device: DeviceId) {
        if let Some(live) = self.sessions.lock().unwrap().get(&device) {
            close(&live.connection, &SessionEnd::Closed);
        }
    }

    pub fn paths(&self) -> Vec<(DeviceId, PathInfo)> {
        let sessions = self.sessions.lock().unwrap();
        let found = sessions.iter().map(|(device, live)| (*device, live.path()));
        found.collect()
    }

    /// For whoever looks for direct ways.
    pub fn links(&self) -> Vec<Link> {
        let sessions = self.sessions.lock().unwrap();
        let links = sessions.iter().map(|(device, live)| {
            let path = live.path();
            Link {
                device: *device,
                session: live.session,
                since: live.since,
                rtt: Duration::from_millis(path.rtt_ms.unwrap_or_default().into()),
                is_direct: path.direct,
            }
        });
        links.collect()
    }

    /// Lets every session say what it still has to say, then ends them all.
    pub async fn leave(&self) {
        self.leaving.send_replace(true);
        let mut open = self.open.subscribe();
        let _ = timeout(FAREWELL, open.wait_for(|open| *open == 0)).await;
        self.close_all();
    }

    /// Resolves when the program is about to stop.
    pub async fn left(&self) {
        let _ = self.leaving.subscribe().wait_for(|leaving| *leaving).await;
    }

    fn close_all(&self) {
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
        since: Instant,
        connection: Connection,
        guest: Option<Guest>,
    ) -> Result<Registered, SessionEnd> {
        let session = self.next_session.fetch_add(1, Ordering::Relaxed);
        let mut sessions = self.sessions.lock().unwrap();
        // Goes on until the friend tells more over the new connection.
        let mut presence = None;
        if let Some(live) = sessions.get(&device) {
            // Two calls at once: both sides keep the same one. But if we have been
            // connected for a while and they call again, their program has
            // crashed, and the old connection only seems to be alive.
            let is_race = live.since.elapsed() < self.config.patience;
            if is_race && live.dialer < dialer {
                return Err(SessionEnd::Duplicate);
            }
            close(&live.connection, &SessionEnd::Duplicate);
            presence = live.presence.clone();
        }
        let is_new = sessions
            .insert(
                device,
                Live {
                    session,
                    since,
                    dialer,
                    connection,
                    pieces: Arc::new(Semaphore::new(LANES)),
                    guest,
                    presence,
                    is_used: false,
                },
            )
            .is_none();
        drop(sessions);
        if is_new {
            self.emit(CoreEvent::PeerConnected(device));
        }
        self.moved();
        self.open.send_modify(|open| *open += 1);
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
        let is_last = sessions
            .get(&self.device)
            .is_some_and(|live| live.session == self.session);
        if is_last {
            sessions.remove(&self.device);
        }
        drop(sessions);
        self.hub.open.send_modify(|open| *open -= 1);
        if is_last {
            self.hub.voices.forget(&Heard::Voice(self.device));
            self.hub.moved();
            self.hub.emit(CoreEvent::PeerDisconnected(self.device));
        }
    }
}

fn may_stay(journal: &Journal, device: &DeviceId, guest: Option<Guest>) -> bool {
    let timeline = journal.timeline();
    match guest {
        Some(Guest::Host) => true,
        // Once the device is known, being a guest protects it no more.
        Some(Guest::Of(owner)) if !timeline.knows_device(device) => {
            timeline.members().contains_key(&owner)
        }
        _ => journal.is_welcome(device),
    }
}

pub(crate) fn close(connection: &Connection, end: &SessionEnd) {
    connection.close(end.code().into(), b"");
}

/// What to tell the interface about.
struct News {
    messages: Vec<CoreEvent>,
    notices: Vec<Notice>,
    group: bool,
    members: bool,
    files: bool,
    album: bool,
}

impl News {
    fn of_own(journal: &mut Journal, events: &[VerifiedEvent]) -> Result<News, JournalError> {
        let mut news = News::of(journal, events, false)?;
        news.files = journal.files_changed();
        Ok(news)
    }

    fn of(
        journal: &Journal,
        events: &[VerifiedEvent],
        group_changed: bool,
    ) -> Result<News, JournalError> {
        let mut news = News {
            messages: vec![],
            notices: vec![],
            group: group_changed,
            members: group_changed,
            files: false,
            album: false,
        };
        for event in events {
            let kind = event.content.kind.as_str();
            if aravan_protocol::is_control_kind(kind) {
                (news.group, news.members) = (true, true);
                continue;
            }
            if kind.starts_with("story.") || kind.starts_with("photo.") {
                news.album = true;
                continue;
            }
            let message = match (kind, event.content.target) {
                (_, Some(target)) => CoreEvent::MessageChanged(target),
                ("message.create", _) => CoreEvent::Message(event.id),
                (kind, _) => {
                    let about = kind.split('.').next().unwrap_or_default();
                    news.group |= matches!(about, "channel" | "profile" | "group");
                    continue;
                }
            };
            if journal.store().status(&event.id)? == Some(Stored::Accepted) {
                news.messages.push(message);
            }
        }
        Ok(news)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::Founding;
    use crate::sound::NoSound;
    use crate::store::Store;

    fn message(text: &str) -> Body {
        Body::MessageCreate {
            text: text.into(),
            reply_to: None,
            mentions: vec![],
            attachments: vec![],
        }
    }

    #[tokio::test]
    async fn reaction_is_about_a_message_and_not_about_the_group() {
        let config = NetConfig::default();
        let founding = Founding::new((config.now_ms)()).unwrap();
        let store = Store::open_in_memory().unwrap();
        let journal = Journal::create(store, &founding, "g").unwrap();
        let channel = Some(journal.channels().unwrap()[0].id);
        let hub = Hub::new(
            journal,
            founding.keys.identity,
            "no files".into(),
            Arc::new(NoSound),
            Screens::none(),
            config,
        )
        .unwrap();
        let mut events = hub.events.subscribe();
        let target = hub.write(channel, message("привет")).await.unwrap().id;
        let emoji = "🔥".to_string();
        let add = Body::ReactionAdd {
            target,
            emoji: emoji.clone(),
        };
        hub.write(channel, add).await.unwrap();
        let remove = Body::ReactionRemove { target, emoji };
        hub.write(channel, remove).await.unwrap();
        assert_eq!(events.try_recv(), Ok(CoreEvent::Message(target)));
        for _ in 0..2 {
            assert_eq!(events.try_recv(), Ok(CoreEvent::MessageChanged(target)));
        }
        assert!(events.try_recv().is_err());
    }

    /// The disk is full. The big message does not fit, and the small one waits
    /// right behind it. If it went through, its number would leave a hole that
    /// friends can never fill.
    #[tokio::test]
    async fn failed_write_stops_the_writes_behind_it() {
        for room in 0..4 {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("history.db");
            let store = Store::open(&path).unwrap();
            let config = NetConfig::default();
            let founding = Founding::new((config.now_ms)()).unwrap();
            let journal = Journal::create(store, &founding, "g").unwrap();
            let seqs = |store: &Store| {
                let mut seqs = vec![];
                store.for_each(|e, _| seqs.push(e.content.seq)).unwrap();
                seqs
            };
            let before = seqs(journal.store());
            let channel = Some(journal.channels().unwrap()[0].id);
            let db = &journal.store().db;
            let pages: i64 = db
                .query_row("PRAGMA page_count", [], |row| row.get(0))
                .unwrap();
            let limit = format!("PRAGMA max_page_count = {}", pages + room);
            let _: i64 = db.query_row(&limit, [], |row| row.get(0)).unwrap();

            let hub = Hub::new(
                journal,
                founding.keys.identity,
                "no files".into(),
                Arc::new(NoSound),
                Screens::none(),
                config,
            )
            .unwrap();
            let big = "б".repeat(8_000);
            let (first, second) = tokio::join!(
                hub.write(channel, message(&big)),
                hub.write(channel, message("привет")),
            );
            assert!(first.is_err(), "the disk was not full");
            assert!(second.is_err(), "wrote after a failed write");
            hub.desk.stop().await;

            assert_eq!(seqs(&Store::open(&path).unwrap()), before);
        }
    }
}
