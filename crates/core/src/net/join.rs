//! Getting into a group, seen from both sides.

use std::sync::Arc;
use std::time::Duration;

use aravan_protocol::{
    Admission, Body, Compat, DeviceId, JoinRefusal, JoinReply, JoinRequest, MAX_CLOCK_SKEW_MS,
    MAX_JOIN_MSG_BYTES, Reject, Ticket, UserId, UserKey, compat,
};
use iroh::EndpointAddr;
use iroh::endpoint::{Connection, SendStream};
use tokio::time::{Instant, sleep, timeout};

use super::hub::{Guest, Hub, close};
use super::session::{self, FAREWELL, Talk};
use super::{
    JOIN_ALPN, Node, NodeError, SessionEnd, Stopped, ahead, device_of, endpoint_id, frame,
};
use crate::journal::{Journal, JournalError};

/// Between two rounds of asking everyone in the link.
const PAUSE: Duration = Duration::from_secs(1);

/// What gives us the right to come in.
#[derive(Clone, Debug)]
#[allow(
    clippy::large_enum_variant,
    reason = "there is one of them while joining"
)]
pub enum How {
    Invite(Ticket),
    /// We are a member, restored from the recovery phrase on a new device. The
    /// other devices of ours are revoked, and that takes the key of the person.
    Recovery(UserKey),
    /// The same, but the other devices stay.
    Another,
}

#[derive(Debug, thiserror::Error)]
pub enum JoinError {
    #[error("nobody from the link is online")]
    Unreachable,
    #[error(transparent)]
    Refused(JoinRefusal),
    /// Negative if our clock is behind.
    #[error("the clock of this computer is wrong by {ahead_ms} ms")]
    WrongClock { ahead_ms: i64 },
    #[error(transparent)]
    Node(#[from] NodeError),
}

impl From<Stopped> for JoinError {
    fn from(stopped: Stopped) -> JoinError {
        JoinError::Node(stopped.into())
    }
}

// ---------- the member who lets someone in ----------

pub(super) async fn admit(hub: Arc<Hub>, connection: Connection) {
    let device = device_of(connection.remote_id());
    let end = match let_in(&hub, &connection, device).await {
        Ok(end) | Err(end) => end,
    };
    tracing::debug!(?device, "joining is over: {end}");
    close(&connection, &end);
}

async fn let_in(
    hub: &Arc<Hub>,
    connection: &Connection,
    device: DeviceId,
) -> Result<SessionEnd, SessionEnd> {
    let patience = hub.config.patience;
    let hear = async {
        let (send, mut recv) = connection.accept_bi().await.map_err(SessionEnd::network)?;
        let bytes = frame::read(&mut recv, MAX_JOIN_MSG_BYTES).await?;
        Ok::<_, SessionEnd>((send, recv, bytes.ok_or(SessionEnd::Closed)?))
    };
    let (mut send, recv, bytes) = timeout(patience, hear)
        .await
        .map_err(|_| SessionEnd::Silent)??;
    let request =
        JoinRequest::decode(&bytes).map_err(|_| SessionEnd::BadPeer("a damaged request"))?;

    let owner = match &request {
        JoinRequest::Invite { cert, .. } | JoinRequest::Device { cert, .. } => cert.user,
    };
    let decision = decide(hub, device, request).await?;
    let now_ms = hub.now_ms();
    if let Err(reason) = decision {
        let version = hub.config.version;
        let reply = JoinReply::Refused {
            reason,
            version,
            now_ms,
        };
        answer(&mut send, &reply).await?;
        let _ = send.finish();
        // The other side closes when it has read the reason.
        let _ = timeout(FAREWELL, connection.closed()).await;
        return Ok(SessionEnd::Closed);
    }
    answer(&mut send, &JoinReply::Welcome { now_ms }).await?;
    let talk = Talk {
        dialer: device,
        guest: Some(Guest::Of(owner)),
        agreed: None,
    };
    let streams = (send, recv);
    Ok(session::run(hub.clone(), connection.clone(), streams, talk).await)
}

async fn answer(send: &mut SendStream, reply: &JoinReply) -> Result<(), SessionEnd> {
    frame::write(send, &reply.encode()).await
}

async fn decide(
    hub: &Hub,
    device: DeviceId,
    request: JoinRequest,
) -> Result<Result<(), JoinRefusal>, SessionEnd> {
    let (version, cert, pass) = match request {
        JoinRequest::Invite {
            version,
            pass,
            cert,
            ..
        } => (version, cert, Some(pass)),
        JoinRequest::Device { version, cert, .. } => (version, cert, None),
    };
    if compat(hub.config.version, version) != Compat::Compatible {
        return Ok(Err(JoinRefusal::Incompatible));
    }
    let user = cert.user;
    let look = move |journal: &mut Journal| {
        let timeline = journal.timeline();
        Known {
            same_group: cert.group == journal.group(),
            valid: cert.device == device && cert.verify(),
            revoked: timeline.last_valid_seq(&user, &device).is_some(),
            member: timeline.members().contains_key(&user),
        }
    };
    let known = hub.desk.run(look).await?;
    if !known.same_group {
        return Ok(Err(JoinRefusal::WrongGroup));
    }
    // A revoked device may belong to a thief who still has the certificate.
    if !known.valid || known.revoked {
        return Ok(Err(JoinRefusal::BadCertificate));
    }
    if known.member {
        return Ok(Ok(()));
    }
    let Some(pass) = pass else {
        return Ok(Err(JoinRefusal::NotMember));
    };
    let via = Admission::Invite(pass);
    match hub.write(None, Body::MemberAdd { user, via }).await {
        Ok(_) => Ok(Ok(())),
        Err(NodeError::Journal(JournalError::Rejected(reason))) => match reason {
            Reject::UnknownInvite => Ok(Err(JoinRefusal::UnknownInvite)),
            Reject::BadInvite => Ok(Err(JoinRefusal::BadInvite)),
            Reject::InviteExpired => Ok(Err(JoinRefusal::InviteExpired)),
            Reject::InviteUsed => Ok(Err(JoinRefusal::InviteUsed)),
            Reject::InviteRevoked => Ok(Err(JoinRefusal::InviteRevoked)),
            // Let in by someone else a moment ago.
            Reject::AlreadyMember => Ok(Ok(())),
            // We may not let anyone in. Others may.
            _ => Err(SessionEnd::Closed),
        },
        Err(_) => Err(SessionEnd::Stopped),
    }
}

struct Known {
    same_group: bool,
    valid: bool,
    revoked: bool,
    member: bool,
}

// ---------- the one who comes in ----------

impl Node {
    /// Asks these devices to let us in. When it returns, the history is here
    /// and we can write.
    ///
    /// A friend who has just started the program cannot be found for some
    /// seconds, so one round of asking is not enough.
    pub async fn join(
        &self,
        peers: &[DeviceId],
        how: How,
        name: Option<&str>,
    ) -> Result<(), JoinError> {
        let deadline = Instant::now() + self.hub.config.patience * 2;
        loop {
            match self.ask_all(peers, &how).await {
                Ok(()) => return self.settle_in(&how, name).await,
                Err(e) if may_change(&e) && Instant::now() < deadline => sleep(PAUSE).await,
                Err(end) => return Err(end),
            }
        }
    }

    /// One after another, until one of them lets us in.
    async fn ask_all(&self, peers: &[DeviceId], how: &How) -> Result<(), JoinError> {
        // The first reason is the one to tell. A wrong clock comes before any
        // refusal: it is what the person can do something about.
        let (mut refused, mut wrong_clock) = (None, None);
        for &peer in peers.iter().filter(|&&peer| peer != self.device()) {
            let request = self.request(peer, Some(how));
            match self.ask(peer, request, Some(Guest::Host)).await {
                Ok(()) => return Ok(()),
                // Another member may know more.
                Err(JoinError::Refused(reason)) => {
                    let told = refused.filter(|told| *told != JoinRefusal::UnknownInvite);
                    refused = told.or(Some(reason));
                }
                // It may be their clock that is wrong.
                Err(e @ JoinError::WrongClock { .. }) => wrong_clock = wrong_clock.or(Some(e)),
                Err(JoinError::Unreachable) => {}
                Err(end) => return Err(end),
            }
        }
        let refused = refused.map(JoinError::Refused);
        Err(wrong_clock.or(refused).unwrap_or(JoinError::Unreachable))
    }

    /// Talks to a member who does not know this device yet, although its owner
    /// is a member. That happens if the connection was lost right after joining,
    /// before our first event has reached anyone.
    pub(super) async fn introduce(&self, peer: DeviceId) -> Result<(), SessionEnd> {
        match self.ask(peer, self.request(peer, None), None).await {
            Ok(()) => Ok(()),
            Err(JoinError::Refused(_)) => Err(SessionEnd::NotWelcome),
            Err(JoinError::Node(_)) => Err(SessionEnd::Stopped),
            Err(_) => Err(SessionEnd::Closed),
        }
    }

    /// Gets the history from a device. A host is someone we do not know yet;
    /// with a host we also compare the clocks first.
    async fn ask(
        &self,
        peer: DeviceId,
        request: JoinRequest,
        host: Option<Guest>,
    ) -> Result<(), JoinError> {
        let unreachable = |end: SessionEnd| {
            tracing::debug!(?peer, "cannot join through this device: {end}");
            JoinError::Unreachable
        };
        let hub = &self.hub;
        let ask = async {
            let addr = EndpointAddr::new(endpoint_id(peer)?);
            let connecting = self.router.endpoint().connect(addr, JOIN_ALPN);
            let connection = connecting.await.map_err(SessionEnd::network)?;
            let streams = connection.open_bi().await.map_err(SessionEnd::network)?;
            let (mut send, mut recv) = streams;
            frame::write(&mut send, &request.encode()).await?;
            let reply = frame::read(&mut recv, MAX_JOIN_MSG_BYTES).await?;
            let reply = JoinReply::decode(&reply.ok_or(SessionEnd::Closed)?);
            let reply = reply.map_err(|_| SessionEnd::BadPeer("a damaged reply"))?;
            Ok((connection, send, recv, reply))
        };
        let answered = timeout(hub.config.patience, ask).await;
        let (connection, send, recv, reply) = answered
            .unwrap_or(Err(SessionEnd::Silent))
            .map_err(unreachable)?;

        let now_ms = match reply {
            JoinReply::Welcome { now_ms } => now_ms,
            JoinReply::Refused { reason, .. } => {
                close(&connection, &SessionEnd::Closed);
                return Err(JoinError::Refused(reason));
            }
        };
        // With a wrong clock our events would be ordered before our admission,
        // and everyone would reject them.
        let ahead_ms = ahead(hub.now_ms(), now_ms);
        if host.is_some() && ahead_ms.unsigned_abs() > MAX_CLOCK_SKEW_MS {
            close(&connection, &SessionEnd::Closed);
            return Err(JoinError::WrongClock { ahead_ms });
        }

        let mut caught_up = hub.caught_up.subscribe();
        let mut session = session::spawn(hub.clone(), connection, (send, recv), host, None);
        tokio::select! {
            _ = caught_up.changed() => Ok(()),
            end = &mut session => {
                Err(unreachable(end.unwrap_or(SessionEnd::Stopped)))
            }
        }
    }

    fn request(&self, peer: DeviceId, how: Option<&How>) -> JoinRequest {
        let (version, now_ms) = (self.hub.config.version, self.hub.now_ms());
        let cert = self.hub.identity.cert.clone();
        match how {
            Some(How::Invite(ticket)) => JoinRequest::Invite {
                version,
                now_ms,
                pass: ticket.pass(cert.user, peer),
                cert,
            },
            Some(How::Recovery(_) | How::Another) | None => JoinRequest::Device {
                version,
                now_ms,
                cert,
            },
        }
    }

    /// Our first events in the group.
    async fn settle_in(&self, how: &How, name: Option<&str>) -> Result<(), JoinError> {
        let (cert, name) = (self.hub.identity.cert.clone(), name.map(String::from));
        let owner = match how {
            How::Recovery(owner) => Some(owner.clone()),
            How::Invite(_) | How::Another => None,
        };
        let is_recovery = owner.is_some();
        // In one step: a computer that is let in while the stolen one is still
        // trusted would look as if everything was done.
        let events = move |journal: &mut Journal| {
            let (user, device) = (cert.user, cert.device);
            let mut events = vec![];
            if !journal.timeline().has_device(&user, &device) {
                journal.follow_admission(&user);
                events.push(Body::DeviceAdd { cert });
            }
            events.extend(name.map(|name| Body::ProfileUpdate { name, avatar: None }));
            if is_recovery {
                events.extend(revoke_others(journal, &user, &device));
            }
            events
        };
        Ok(self.decide(owner, events).await?)
    }
}

/// Asking once more may help: somebody else may be online by then, and the news
/// about the invite may have come.
fn may_change(error: &JoinError) -> bool {
    let unknown = JoinRefusal::UnknownInvite;
    matches!(error, JoinError::Unreachable)
        || matches!(error, JoinError::Refused(reason) if *reason == unknown)
}

/// Everything our other devices have written so far stays, anything later does
/// not count.
fn revoke_others(journal: &Journal, user: &UserId, own: &DeviceId) -> Vec<Body> {
    let member = journal.timeline().members().get(user);
    let devices = member.map(|member| &member.devices).into_iter().flatten();
    let active = devices.filter(|(device, cut)| *device != own && cut.is_none());
    let revoke = |(device, _): (&DeviceId, _)| Body::DeviceRevoke {
        user: *user,
        device: *device,
        last_valid_seq: journal.last_seq(user, device),
        owner_sig: None,
    };
    active.map(revoke).collect()
}
