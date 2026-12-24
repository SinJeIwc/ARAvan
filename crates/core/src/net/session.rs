//! One conversation with another device: who has what, old events on request,
//! new ones as they appear.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use aravan_protocol::{
    Compat, DeviceId, EventId, MAX_CLOCK_SKEW_MS, MAX_SYNC_MSG_BYTES, SignedEvent, SyncMsg,
    VersionVector, compat,
};
use iroh::endpoint::{Connection, RecvStream, SendStream};
use tokio::sync::{OwnedSemaphorePermit, mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep_until, timeout};

use super::hub::{Hub, close};
use super::{SessionEnd, device_of, frame};
use crate::CoreEvent;
use crate::journal::Journal;

/// Events loaded from the disk at a time.
const CHUNK: usize = 256;

/// How long to wait for a peer to read our last words.
pub(super) const FAREWELL: Duration = Duration::from_secs(1);

/// The other side has opened the connection.
pub(crate) async fn accept(hub: Arc<Hub>, connection: Connection) {
    let device = device_of(connection.remote_id());
    let end = async {
        if !hub.is_welcome(device).await? {
            return Err(SessionEnd::NotWelcome);
        }
        let streams = timeout(hub.config.patience, connection.accept_bi());
        let streams = streams.await.map_err(|_| SessionEnd::Silent)?;
        let streams = streams.map_err(|e| SessionEnd::from_close(&e))?;
        let end = run(hub.clone(), connection.clone(), streams, device, None).await;
        Err::<(), _>(end)
    };
    let end = end.await.expect_err("a session always ends");
    tracing::debug!(?device, "session is over: {end}");
    close(&connection, &end);
    // Lets the peer hear why.
    let _ = timeout(FAREWELL, connection.closed()).await;
}

/// We have opened the connection.
pub(crate) async fn dial(hub: Arc<Hub>, connection: Connection) -> Result<(), SessionEnd> {
    let streams = connection.open_bi().await;
    let streams = streams.map_err(|e| SessionEnd::from_close(&e))?;
    let (agreed, answer) = oneshot::channel();
    spawn(hub, connection, streams, Some(agreed));
    answer.await.unwrap_or(Err(SessionEnd::Closed))
}

/// Runs a session in the background, on a connection that we have opened.
pub(crate) fn spawn(
    hub: Arc<Hub>,
    connection: Connection,
    streams: (SendStream, RecvStream),
    agreed: Agreed,
) -> JoinHandle<SessionEnd> {
    tokio::spawn(async move {
        let device = device_of(connection.remote_id());
        let own = hub.identity.device.id();
        let end = run(hub, connection.clone(), streams, own, agreed).await;
        tracing::debug!(?device, "session is over: {end}");
        close(&connection, &end);
        let _ = timeout(FAREWELL, connection.closed()).await;
        end
    })
}

pub(crate) type Agreed = Option<oneshot::Sender<Result<(), SessionEnd>>>;

/// Runs a session on an open stream until it ends. `agreed` learns whether
/// both sides want to talk.
pub(crate) async fn run(
    hub: Arc<Hub>,
    connection: Connection,
    (send, recv): (SendStream, RecvStream),
    dialer: DeviceId,
    agreed: Agreed,
) -> SessionEnd {
    let (to_peer, outgoing) = mpsc::channel(4);
    let (incoming, from_peer) = mpsc::channel(4);
    let writer = Task(tokio::spawn(write_all(send, outgoing)));
    let _reader = Task(tokio::spawn(read_all(recv, incoming)));
    let mut session = Session {
        device: device_of(connection.remote_id()),
        dialer,
        hub,
        to_peer,
        from_peer,
        agreed,
        connection,
    };
    let result = session.talk().await;
    let end = match result {
        Err(end) => end,
        Ok(()) => SessionEnd::Closed,
    };
    let Session {
        to_peer,
        agreed,
        connection,
        ..
    } = session;
    // If the connection is gone, the peer may have said why.
    let end = match (end, connection.close_reason()) {
        (SessionEnd::Closed | SessionEnd::Network(_), Some(reason)) => {
            SessionEnd::from_close(&reason)
        }
        (end, _) => end,
    };
    if let Some(agreed) = agreed {
        let _ = agreed.send(Err(end.clone()));
    }
    if end == SessionEnd::Incompatible {
        // The peer needs our last message to understand.
        drop(to_peer);
        let _ = timeout(FAREWELL, writer.finished()).await;
    }
    end
}

/// Stops the task when dropped.
struct Task(JoinHandle<()>);

impl Task {
    async fn finished(mut self) {
        let _ = (&mut self.0).await;
    }
}

impl Drop for Task {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn write_all(mut send: SendStream, mut outgoing: mpsc::Receiver<Vec<u8>>) {
    while let Some(bytes) = outgoing.recv().await {
        if frame::write(&mut send, &bytes).await.is_err() {
            return;
        }
    }
    let _ = send.finish();
    let _ = send.stopped().await;
}

async fn read_all(mut recv: RecvStream, incoming: mpsc::Sender<Result<SyncMsg, SessionEnd>>) {
    loop {
        let message = match frame::read(&mut recv, MAX_SYNC_MSG_BYTES).await {
            Ok(Some(bytes)) => {
                SyncMsg::decode(&bytes).map_err(|_| SessionEnd::BadPeer("a damaged message"))
            }
            Ok(None) => return,
            Err(end) => Err(end),
        };
        let last = message.is_err();
        if incoming.send(message).await.is_err() || last {
            return;
        }
    }
}

struct Session {
    hub: Arc<Hub>,
    device: DeviceId,
    dialer: DeviceId,
    connection: Connection,
    to_peer: mpsc::Sender<Vec<u8>>,
    from_peer: mpsc::Receiver<Result<SyncMsg, SessionEnd>>,
    agreed: Agreed,
}

/// What is left to say. Taken one message at a time, so a long answer does not
/// stop us from listening.
enum Out {
    Want(Vec<aravan_protocol::SeqRange>),
    Events(VecDeque<EventId>),
    Batch(SyncMsg),
    /// Also ends an answer to `Want`: this is all we have.
    Have,
}

impl Session {
    async fn talk(&mut self) -> Result<(), SessionEnd> {
        self.greet().await?;
        let _registered = self
            .hub
            .register(self.device, self.dialer, self.connection.clone())?;
        if let Some(agreed) = self.agreed.take() {
            let _ = agreed.send(Ok(()));
        }
        self.sync().await
    }

    async fn say(&self, message: &SyncMsg) -> Result<(), SessionEnd> {
        let bytes = message
            .encode()
            .map_err(|_| SessionEnd::BadPeer("our own message is over the limit"))?;
        let sent = self.to_peer.send(bytes).await;
        sent.map_err(|_| SessionEnd::Closed)
    }

    async fn hear(&mut self) -> Result<SyncMsg, SessionEnd> {
        self.from_peer.recv().await.ok_or(SessionEnd::Closed)?
    }

    /// Both sides say who they are and check that they can talk.
    async fn greet(&mut self) -> Result<(), SessionEnd> {
        let group = self.hub.desk.run(|journal| journal.group()).await?;
        self.say(&SyncMsg::Hello {
            version: self.hub.config.version,
            group,
            app: self.hub.config.app.clone(),
            now_ms: self.hub.now_ms(),
        })
        .await?;
        let hello = timeout(self.hub.config.patience, self.hear()).await;
        let (version, app, now_ms) = match hello.map_err(|_| SessionEnd::Silent)?? {
            SyncMsg::Hello {
                version,
                group: theirs,
                app,
                now_ms,
            } => {
                if theirs != group {
                    return Err(SessionEnd::NotWelcome);
                }
                (version, app, now_ms)
            }
            SyncMsg::Incompatible { .. } => return Err(SessionEnd::Incompatible),
            _ => return Err(SessionEnd::BadPeer("no greeting")),
        };
        let user = self.hub.owner(self.device).await?;
        if compat(self.hub.config.version, version) != Compat::Compatible {
            if let Some(user) = user {
                self.hub
                    .emit(CoreEvent::Incompatible { user, version, app });
            }
            let version = self.hub.config.version;
            self.say(&SyncMsg::Incompatible { version }).await?;
            return Err(SessionEnd::Incompatible);
        }
        let ahead_ms = now_ms as i64 - self.hub.now_ms() as i64;
        if ahead_ms.unsigned_abs() > MAX_CLOCK_SKEW_MS
            && let Some(user) = user
        {
            self.hub.emit(CoreEvent::WrongClock { user, ahead_ms });
        }
        Ok(())
    }

    async fn sync(&mut self) -> Result<(), SessionEnd> {
        let patience = self.hub.config.patience;
        let mut news = self.hub.news.subscribe();
        // What we have told the peer about; anything after that is news.
        let mut announced = self.hub.offer().await?;
        self.say(&SyncMsg::Have(announced.clone())).await?;
        // What the peer has, as far as we know.
        let mut theirs = VersionVector::default();
        let mut outbox: VecDeque<Out> = VecDeque::new();
        // Something is missing; the turn to ask for it; what we had when we
        // asked the last time.
        let mut hungry = false;
        let mut turn: Option<OwnedSemaphorePermit> = None;
        let mut asked: Option<VersionVector> = None;
        // Set while the peer owes us an answer.
        let mut deadline = Some(Instant::now() + patience);

        loop {
            let waits_for_turn = hungry && turn.is_none();
            tokio::select! {
                message = self.from_peer.recv() => {
                    let message = message.ok_or(SessionEnd::Closed)??;
                    if deadline.is_some() {
                        deadline = Some(Instant::now() + patience);
                    }
                    match message {
                        SyncMsg::Have(have) => {
                            theirs = have;
                            deadline = None;
                            turn = None;
                            let (ours, missing) = self.compare(&theirs).await?;
                            // If the last answer brought nothing, asking again
                            // will not help.
                            hungry = missing && asked.as_ref() != Some(&ours);
                            if !hungry {
                                self.hub.caught_up.send_modify(|count| *count += 1);
                            }
                        }
                        SyncMsg::Want(ranges) => {
                            let find = move |journal: &mut Journal| journal.outgoing(&ranges);
                            let ids = self.hub.try_journal(find).await;
                            let ids = ids.map_err(|_| SessionEnd::Stopped)?;
                            outbox.push_back(Out::Events(ids.into()));
                            outbox.push_back(Out::Have);
                        }
                        SyncMsg::Events(events) => {
                            for event in &events {
                                if let Ok(event) = event.clone().trusted() {
                                    theirs.note(&event);
                                }
                            }
                            let received = self.hub.receive(events).await?;
                            if received.invalid {
                                return Err(SessionEnd::BadPeer("an invalid event"));
                            }
                            hungry |= received.incomplete && turn.is_none();
                        }
                        SyncMsg::Hello { .. } | SyncMsg::Incompatible { .. } => {
                            return Err(SessionEnd::BadPeer("a second greeting"));
                        }
                    }
                }
                got = self.hub.catch_up.clone().acquire_owned(), if waits_for_turn => {
                    hungry = false;
                    let ours = self.hub.have().await?;
                    let missing = ours.missing_from(&theirs);
                    if !missing.is_empty() {
                        turn = got.ok();
                        asked = Some(ours);
                        deadline = Some(Instant::now() + patience);
                        outbox.push_back(Out::Want(missing));
                    }
                }
                slot = self.to_peer.clone().reserve_owned(), if !outbox.is_empty() => {
                    let slot = slot.map_err(|_| SessionEnd::Closed)?;
                    if let Some(message) = self.next(&mut outbox).await? {
                        if let SyncMsg::Have(have) = &message {
                            announced = have.clone();
                        }
                        let bytes = message.encode();
                        slot.send(bytes.map_err(|_| SessionEnd::BadPeer("over the limit"))?);
                    }
                }
                changed = news.changed() => {
                    changed.map_err(|_| SessionEnd::Stopped)?;
                    news.mark_unchanged();
                    let ours = self.hub.offer().await?;
                    let mut fresh = announced.missing_from(&ours);
                    announced = ours;
                    fresh.retain_mut(|range| {
                        let known = theirs.head(&range.author, &range.device);
                        range.from = range.from.max(known.map_or(0, |head| head.seq) + 1);
                        range.from <= range.to
                    });
                    if !fresh.is_empty() {
                        let find = move |journal: &mut Journal| journal.outgoing(&fresh);
                        let ids = self.hub.try_journal(find).await;
                        let ids = ids.map_err(|_| SessionEnd::Stopped)?;
                        outbox.push_back(Out::Events(ids.into()));
                    }
                }
                () = sleep_until(deadline.unwrap_or_else(Instant::now)), if deadline.is_some() => {
                    return Err(SessionEnd::Silent);
                }
            }
        }
    }

    /// Our own vector, and whether the peer has something we lack. Reports
    /// logs that have split.
    async fn compare(&self, theirs: &VersionVector) -> Result<(VersionVector, bool), SessionEnd> {
        let ours = self.hub.have().await?;
        for (user, device) in ours.forks(theirs) {
            self.hub.emit(CoreEvent::LogForked { user, device });
        }
        let missing = !ours.missing_from(theirs).is_empty();
        Ok((ours, missing))
    }

    /// The next message to send.
    async fn next(&self, outbox: &mut VecDeque<Out>) -> Result<Option<SyncMsg>, SessionEnd> {
        match outbox.pop_front() {
            None => Ok(None),
            Some(Out::Batch(message)) => Ok(Some(message)),
            Some(Out::Want(ranges)) => Ok(Some(SyncMsg::Want(ranges))),
            Some(Out::Have) => Ok(Some(SyncMsg::Have(self.hub.offer().await?))),
            Some(Out::Events(mut ids)) => {
                let chunk: Vec<EventId> = ids.drain(..ids.len().min(CHUNK)).collect();
                if !ids.is_empty() {
                    outbox.push_front(Out::Events(ids));
                }
                let load = move |journal: &mut Journal| journal.load(&chunk);
                let events: Vec<SignedEvent> = self
                    .hub
                    .try_journal(load)
                    .await
                    .map_err(|_| SessionEnd::Stopped)?;
                let mut batches = SyncMsg::event_batches(events).into_iter();
                let first = batches.next();
                for batch in batches.rev() {
                    outbox.push_front(Out::Batch(batch));
                }
                Ok(first)
            }
        }
    }
}
