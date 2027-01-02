//! One conversation with another device: who has what, old events on request,
//! new ones as they appear.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use aravan_protocol::{
    Compat, DeviceId, EventId, MAX_CLOCK_SKEW_MS, MAX_SYNC_MSG_BYTES, MAX_WANT_RANGES, SignedEvent,
    SyncMsg, VersionVector, compat,
};
use iroh::endpoint::{Connection, RecvStream, SendStream};
use tokio::sync::{OwnedSemaphorePermit, mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep_until, timeout};

use super::hub::{Guest, Hub, close};
use super::{SessionEnd, ahead, ask, device_of, frame, own, pictures, voice};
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
        let talk = Talk {
            dialer: device,
            guest: None,
            agreed: None,
        };
        let end = run(hub.clone(), connection.clone(), streams, talk).await;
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
    spawn(hub, connection, streams, None, Some(agreed));
    answer.await.unwrap_or(Err(SessionEnd::Closed))
}

/// Runs a session in the background, on a connection that we have opened.
pub(crate) fn spawn(
    hub: Arc<Hub>,
    connection: Connection,
    streams: (SendStream, RecvStream),
    guest: Option<Guest>,
    agreed: Agreed,
) -> JoinHandle<SessionEnd> {
    tokio::spawn(async move {
        let device = device_of(connection.remote_id());
        let talk = Talk {
            dialer: hub.identity.device.id(),
            guest,
            agreed,
        };
        let end = run(hub, connection.clone(), streams, talk).await;
        tracing::debug!(?device, "session is over: {end}");
        close(&connection, &end);
        let _ = timeout(FAREWELL, connection.closed()).await;
        end
    })
}

/// Learns whether both sides want to talk.
type Agreed = Option<oneshot::Sender<Result<(), SessionEnd>>>;

/// How the conversation has come about.
pub(crate) struct Talk {
    pub dialer: DeviceId,
    pub guest: Option<Guest>,
    pub agreed: Agreed,
}

/// Runs a session on an open stream until it ends.
pub(crate) async fn run(
    hub: Arc<Hub>,
    connection: Connection,
    (send, recv): (SendStream, RecvStream),
    talk: Talk,
) -> SessionEnd {
    let (to_peer, outgoing) = mpsc::channel(4);
    let (incoming, from_peer) = mpsc::channel(4);
    let (count, written) = watch::channel(0);
    let writer = Task(tokio::spawn(write_all(send, outgoing, count)));
    let _reader = Task(tokio::spawn(read_all(recv, incoming)));
    let mut session = Session {
        device: device_of(connection.remote_id()),
        dialer: talk.dialer,
        guest: talk.guest,
        hub,
        to_peer,
        sent: 0,
        written,
        from_peer,
        agreed: talk.agreed,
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

async fn write_all(
    mut send: SendStream,
    mut outgoing: mpsc::Receiver<Vec<u8>>,
    written: watch::Sender<u64>,
) {
    while let Some(bytes) = outgoing.recv().await {
        if frame::write(&mut send, &bytes).await.is_err() {
            return;
        }
        written.send_modify(|count| *count += 1);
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

/// Waits for the answer to a greeting. Both sides get the same time, and the
/// guesses in `net::guess` need that: one of them has waited for the whole way
/// there and back, and for the other one the greeting was there already.
async fn halfway<T>(answer: impl Future<Output = T>) -> (T, Instant) {
    let asked = Instant::now();
    let answer = answer.await;
    (answer, asked + asked.elapsed() / 2)
}

struct Session {
    hub: Arc<Hub>,
    device: DeviceId,
    dialer: DeviceId,
    guest: Option<Guest>,
    connection: Connection,
    to_peer: mpsc::Sender<Vec<u8>>,
    /// Messages given to `to_peer`, and how many of them have left us.
    sent: u64,
    written: watch::Receiver<u64>,
    from_peer: mpsc::Receiver<Result<SyncMsg, SessionEnd>>,
    agreed: Agreed,
}

/// What is left to say. Taken one message at a time, so a long answer does not
/// stop us from listening.
enum Out {
    Want(Vec<aravan_protocol::SeqRange>),
    Events(VecDeque<EventId>),
    Message(SyncMsg),
    /// What our person is doing.
    Presence,
    /// What our other computer should know.
    Own,
    /// Also ends an answer to `Want`: this is all we have.
    Have,
}

impl Session {
    async fn talk(&mut self) -> Result<(), SessionEnd> {
        let since = self.greet().await?;
        let registered = self.hub.register(
            self.device,
            self.dialer,
            since,
            self.connection.clone(),
            self.guest,
        )?;
        // They may have been removed while we were greeting each other. From
        // here on the hub watches over it.
        if !self.hub.may_stay(self.device, self.guest).await? {
            return Err(SessionEnd::NotWelcome);
        }
        tracing::debug!(device = ?self.device, "session has begun");
        if let Some(agreed) = self.agreed.take() {
            let _ = agreed.send(Ok(()));
        }
        let (hub, connection) = (self.hub.clone(), self.connection.clone());
        let _answers = Task(tokio::spawn(ask::answer(
            hub.clone(),
            self.device,
            connection.clone(),
        )));
        let _voices = Task(tokio::spawn(voice::listen(
            hub.clone(),
            self.device,
            connection.clone(),
        )));
        let _pictures = Task(tokio::spawn(pictures::take(hub, connection)));
        self.sync(registered.session).await?;
        // We are leaving. The peer closes the connection when it has read
        // everything.
        self.to_peer = mpsc::channel(1).0;
        let _ = timeout(FAREWELL, self.connection.closed()).await;
        Ok(())
    }

    async fn say(&mut self, message: &SyncMsg) -> Result<(), SessionEnd> {
        let bytes = message
            .encode()
            .map_err(|_| SessionEnd::BadPeer("our own message is over the limit"))?;
        self.sent += 1;
        let sent = self.to_peer.send(bytes).await;
        sent.map_err(|_| SessionEnd::Closed)
    }

    async fn hear(&mut self) -> Result<SyncMsg, SessionEnd> {
        self.from_peer.recv().await.ok_or(SessionEnd::Closed)?
    }

    /// Both sides say who they are and check that they can talk. Tells when
    /// that was, by [`halfway`].
    async fn greet(&mut self) -> Result<Instant, SessionEnd> {
        let group = self.hub.desk.run(|journal| journal.group()).await?;
        self.say(&SyncMsg::Hello {
            version: self.hub.config.version,
            group,
            app: self.hub.config.app.clone(),
            now_ms: self.hub.now_ms(),
        })
        .await?;
        let patience = self.hub.config.patience;
        let (hello, since) = halfway(timeout(patience, self.hear())).await;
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
        let ahead_ms = ahead(now_ms, self.hub.now_ms());
        if ahead_ms.unsigned_abs() > MAX_CLOCK_SKEW_MS
            && let Some(user) = user
        {
            self.hub.emit(CoreEvent::WrongClock { user, ahead_ms });
        }
        Ok(since)
    }

    /// Ends well only when the program is about to stop.
    async fn sync(&mut self, session: u64) -> Result<(), SessionEnd> {
        let hub = self.hub.clone();
        let patience = hub.config.patience;
        let mut news = self.hub.news.subscribe();
        let mut presence = self.hub.presence.subscribe();
        // What we have told the peer about; anything after that is news.
        let mut announced = self.hub.offer().await?;
        let have = SyncMsg::have(&announced).into_iter().map(Out::Message);
        let mut outbox: VecDeque<_> = have.chain([Out::Presence]).collect();
        // What the peer has, as far as we know, and the parts of the next list.
        let mut theirs = VersionVector::default();
        let mut coming = VersionVector::default();
        // Something is missing; the turn to ask for it; what we had when we
        // asked the last time.
        let mut hungry = false;
        let mut turn: Option<OwnedSemaphorePermit> = None;
        let mut asked: Option<VersionVector> = None;
        // How many of the missing ranges not to ask for: it has brought nothing.
        let mut skipped = 0;
        // Until when the peer has to answer, if it owes us an answer. It gets
        // more time while it is still reading what we sent before the question.
        let mut deadline = Some(Instant::now() + patience);
        // A slow answer may go on, but others get their turn.
        let mut turn_ends = Instant::now();
        // The number of our last question among the messages we have sent.
        let mut question = 0;
        // We owe the peer an answer.
        let mut answering = false;
        // What the computers of one person tell each other.
        let mut own = self.hub.own.subscribe();
        let mut tells_own = true;
        let mut told = own::Told::default();
        let mut heard = own::Heard::default();

        loop {
            // Both have the same messages, so both mean the same by "read".
            let is_even = !hungry && deadline.is_none();
            let learn = self.hub.learn(self.device, session, &mut heard, is_even);
            learn.await?;
            // The messages go first.
            if is_even && tells_own && !news.has_changed().unwrap_or(false) {
                tells_own = false;
                outbox.push_back(Out::Own);
            }
            let waits_for_turn = hungry && deadline.is_none();
            tokio::select! {
                message = self.from_peer.recv() => {
                    let message = message.ok_or(SessionEnd::Closed)??;
                    match message {
                        SyncMsg::Have { known, is_last } => {
                            let added = coming.append(known);
                            added.map_err(|_| SessionEnd::BadPeer("an endless list"))?;
                            if !is_last {
                                deadline = deadline.map(|_| Instant::now() + patience);
                                continue;
                            }
                            theirs = std::mem::take(&mut coming);
                            deadline = None;
                            turn = None;
                            let (ours, missing) = self.compare(&theirs).await?;
                            // If the last answer brought nothing, asking again
                            // will not help.
                            skipped = match asked.as_ref() == Some(&ours) {
                                true => skipped + MAX_WANT_RANGES,
                                false => 0,
                            };
                            hungry = missing > skipped;
                            if !hungry {
                                skipped = 0;
                                self.hub.caught_up(self.device).await?;
                            }
                        }
                        SyncMsg::Want(ranges) => {
                            // Whoever is honest waits for the answer first.
                            if std::mem::replace(&mut answering, true) {
                                return Err(SessionEnd::BadPeer("two questions at once"));
                            }
                            let find = move |journal: &mut Journal| journal.outgoing(&ranges);
                            let ids = self.hub.try_journal(find).await;
                            let ids = ids.map_err(|_| SessionEnd::Stopped)?;
                            outbox.push_back(Out::Events(ids.into()));
                            outbox.push_back(Out::Have);
                        }
                        SyncMsg::Events(events) => {
                            if events.is_empty() {
                                return Err(SessionEnd::BadPeer("nothing in it"));
                            }
                            if turn.is_some() || asked.is_some() && deadline.is_some() {
                                deadline = Some(Instant::now() + patience);
                            }
                            for event in &events {
                                if let Ok(event) = event.clone().trusted() {
                                    theirs.note(&event);
                                }
                            }
                            let received = self.hub.receive(events).await?;
                            if received.invalid {
                                return Err(SessionEnd::BadPeer("an invalid event"));
                            }
                            hungry |= received.incomplete && deadline.is_none();
                            if received.group_changed && deadline.is_none() && !hungry {
                                self.hub.confirm_guests().await?;
                            }
                        }
                        SyncMsg::Presence(presence) => {
                            self.hub.see(self.device, session, presence).await;
                        }
                        SyncMsg::Own(own) => heard.add(own)?,
                        SyncMsg::Hello { .. } | SyncMsg::Incompatible { .. } => {
                            return Err(SessionEnd::BadPeer("a second greeting"));
                        }
                    }
                }
                got = self.hub.catch_up.clone().acquire_owned(), if waits_for_turn => {
                    hungry = false;
                    let ours = self.hub.have().await?;
                    if asked.as_ref() != Some(&ours) {
                        skipped = 0;
                    }
                    let missing = ours.missing_from(&theirs).into_iter().skip(skipped);
                    let missing: Vec<_> = missing.take(MAX_WANT_RANGES).collect();
                    if missing.is_empty() {
                        // While we waited, somebody has sent it unasked.
                        skipped = 0;
                        self.hub.caught_up(self.device).await?;
                    } else {
                        turn = got.ok();
                        turn_ends = Instant::now() + patience * 6;
                        asked = Some(ours);
                        // The rest of a long answer can wait.
                        deadline = Some(Instant::now() + patience);
                        outbox.push_front(Out::Want(missing));
                    }
                }
                slot = self.to_peer.clone().reserve_owned(), if !outbox.is_empty() => {
                    let slot = slot.map_err(|_| SessionEnd::Closed)?;
                    let message = self.next(&mut outbox, &mut announced, &mut told).await?;
                    if let Some(message) = message {
                        self.sent += 1;
                        match &message {
                            SyncMsg::Have { is_last: true, .. } => answering = false,
                            SyncMsg::Want(_) => {
                                question = self.sent;
                                deadline = Some(Instant::now() + patience);
                            }
                            _ => {}
                        }
                        let bytes = message.encode();
                        slot.send(bytes.map_err(|_| SessionEnd::BadPeer("over the limit"))?);
                    }
                }
                changed = news.changed() => {
                    changed.map_err(|_| SessionEnd::Stopped)?;
                    news.mark_unchanged();
                    tells_own = true;
                    let ours = self.hub.offer().await?;
                    let mut fresh = announced.missing_from(&ours);
                    announced = ours;
                    fresh.retain_mut(|range| {
                        let known = theirs.head(&range.author, &range.device);
                        let known = known.map_or(0, |head| head.seq);
                        range.from = range.from.max(known.saturating_add(1));
                        range.from <= range.to
                    });
                    if !fresh.is_empty() {
                        let find = move |journal: &mut Journal| journal.outgoing(&fresh);
                        let ids = self.hub.try_journal(find).await;
                        let ids = ids.map_err(|_| SessionEnd::Stopped)?;
                        outbox.push_back(Out::Events(ids.into()));
                    }
                }
                changed = presence.changed() => {
                    changed.map_err(|_| SessionEnd::Stopped)?;
                    // Always the latest, so one is enough. It does not wait
                    // for the history.
                    if !outbox.iter().any(|out| matches!(out, Out::Presence)) {
                        outbox.push_front(Out::Presence);
                    }
                }
                changed = own.changed() => {
                    changed.map_err(|_| SessionEnd::Stopped)?;
                    tells_own = true;
                }
                changed = self.written.changed(), if deadline.is_some() => {
                    changed.map_err(|_| SessionEnd::Closed)?;
                    if *self.written.borrow_and_update() <= question {
                        deadline = Some(Instant::now() + patience);
                    }
                }
                () = hub.left(), if outbox.is_empty() => {
                    // What was written a moment ago goes first.
                    if !news.has_changed().unwrap_or(false) {
                        return Ok(());
                    }
                }
                () = sleep_until(turn_ends), if turn.is_some() => turn = None,
                () = sleep_until(deadline.unwrap_or_else(Instant::now)), if deadline.is_some() => {
                    return Err(SessionEnd::Silent);
                }
            }
        }
    }

    /// Our own vector, and from how many devices the peer has something we lack.
    /// Reports logs that have split.
    async fn compare(&self, theirs: &VersionVector) -> Result<(VersionVector, usize), SessionEnd> {
        let ours = self.hub.have().await?;
        for (user, device) in ours.forks(theirs) {
            self.hub.emit(CoreEvent::LogForked { user, device });
        }
        let missing = ours.missing_from(theirs).len();
        Ok((ours, missing))
    }

    /// The next message to send.
    async fn next(
        &self,
        outbox: &mut VecDeque<Out>,
        announced: &mut VersionVector,
        told: &mut own::Told,
    ) -> Result<Option<SyncMsg>, SessionEnd> {
        let first_of = |messages: Vec<SyncMsg>, outbox: &mut VecDeque<Out>| {
            let mut messages = messages.into_iter();
            let first = messages.next();
            for message in messages.rev() {
                outbox.push_front(Out::Message(message));
            }
            first
        };
        match outbox.pop_front() {
            None => Ok(None),
            Some(Out::Message(message)) => Ok(Some(message)),
            Some(Out::Presence) => {
                let presence = self.hub.presence.borrow().clone();
                Ok(Some(SyncMsg::Presence(presence)))
            }
            Some(Out::Own) => {
                let own = self.hub.news_for(self.device, told).await?;
                Ok(own.map(SyncMsg::Own))
            }
            Some(Out::Want(ranges)) => Ok(Some(SyncMsg::Want(ranges))),
            Some(Out::Have) => {
                *announced = self.hub.offer().await?;
                Ok(first_of(SyncMsg::have(announced), outbox))
            }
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
                Ok(first_of(SyncMsg::event_batches(events), outbox))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::sleep;

    #[tokio::test(start_paused = true)]
    async fn both_sides_count_from_the_same_time() {
        const WAY: Duration = Duration::from_millis(240);
        let (to_second, mut greeting) = mpsc::channel(1);
        let (to_first, mut answer) = mpsc::channel(1);
        let first = async {
            to_second.send(()).await.unwrap();
            let heard = async {
                answer.recv().await.unwrap();
                sleep(WAY).await;
            };
            halfway(heard).await.1
        };
        let second = async {
            greeting.recv().await.unwrap();
            sleep(WAY).await;
            to_first.send(()).await.unwrap();
            halfway(async {}).await.1
        };
        let (first, second) = tokio::join!(first, second);
        assert_eq!(first, second);
    }
}
