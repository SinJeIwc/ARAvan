//! Getting into a group, seen from both sides.

use std::sync::Arc;
use std::time::Duration;

use aravan_protocol::{
    Admission, Body, Compat, DeviceCert, DeviceId, JoinRefusal, JoinReply, JoinRequest,
    MAX_CLOCK_SKEW_MS, MAX_JOIN_MSG_BYTES, Reject, Ticket, compat,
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
    /// other devices of ours are revoked.
    Recovery,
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
    let (version, cert, ticket) = match request {
        JoinRequest::Invite {
            version,
            ticket,
            cert,
            ..
        } => (version, cert, Some(ticket)),
        JoinRequest::Device { version, cert, .. } => (version, cert, None),
    };
    if compat(hub.config.version, version) != Compat::Compatible {
        return Ok(Err(JoinRefusal::Incompatible));
    }
    let user = cert.user;
    let look = move |journal: &mut Journal| {
        let timeline = journal.timeline();
        let known = timeline.has_device(&user, &device);
        Known {
            same_group: cert.group == journal.group(),
            valid: cert.device == device && cert.verify(),
            revoked: known && !timeline.device_ok(&user, &device, u64::MAX),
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
    let Some(Ticket { invite, secret }) = ticket else {
        return Ok(Err(JoinRefusal::NotMember));
    };
    let via = Admission::Invite { invite, secret };
    match hub.write(None, Body::MemberAdd { user, via }).await {
        Ok(_) => Ok(Ok(())),
        Err(NodeError::Journal(JournalError::Rejected(reason))) => match reason {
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
                Err(JoinError::Unreachable) if Instant::now() < deadline => sleep(PAUSE).await,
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
            let request = self.request(Some(how)).await?;
            match self.ask(peer, request, Some(Guest::Host)).await {
                Ok(()) => return Ok(()),
                // Another member may know more.
                Err(JoinError::Refused(reason)) => refused = refused.or(Some(reason)),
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
        let request = self.request(None).await.map_err(|_| SessionEnd::Stopped)?;
        match self.ask(peer, request, None).await {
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

    async fn request(&self, how: Option<&How>) -> Result<JoinRequest, JoinError> {
        let (version, now_ms) = (self.hub.config.version, self.hub.now_ms());
        let cert = self.certificate().await?;
        Ok(match how {
            Some(How::Invite(ticket)) => JoinRequest::Invite {
                version,
                now_ms,
                ticket: ticket.clone(),
                cert,
            },
            Some(How::Recovery) | None => JoinRequest::Device {
                version,
                now_ms,
                cert,
            },
        })
    }

    async fn certificate(&self) -> Result<DeviceCert, JoinError> {
        let group = self.journal(|journal| journal.group()).await?;
        Ok(self.hub.identity.user.certify(group, self.device()))
    }

    /// Our first events in the group.
    async fn settle_in(&self, how: &How, name: Option<&str>) -> Result<(), JoinError> {
        let (user, device) = (self.hub.identity.user.id(), self.device());
        let known = move |journal: &mut Journal| journal.timeline().has_device(&user, &device);
        if !self.journal(known).await? {
            self.journal(move |journal| journal.follow_admission(&user))
                .await?;
            let cert = self.certificate().await?;
            self.write(None, Body::DeviceAdd { cert }).await?;
        }
        if let Some(name) = name {
            let name = name.into();
            let profile = Body::ProfileUpdate { name, avatar: None };
            self.write(None, profile).await?;
        }
        if let How::Recovery = how {
            self.revoke_other_devices().await?;
        }
        Ok(())
    }

    /// Everything our other devices have written so far stays, anything later
    /// does not count.
    async fn revoke_other_devices(&self) -> Result<(), JoinError> {
        let (user, own) = (self.hub.identity.user.id(), self.device());
        let others = move |journal: &mut Journal| {
            let member = journal.timeline().members().get(&user);
            let devices = member.map(|member| member.devices.clone());
            let active = devices.unwrap_or_default().into_iter();
            let active = active.filter(|(device, cut)| *device != own && cut.is_none());
            let last = |device| journal.have().head(&user, &device).map_or(0, |h| h.seq);
            let found: Vec<_> = active.map(|(device, _)| (device, last(device))).collect();
            (journal.group(), found)
        };
        let (group, others) = self.journal(others).await?;
        for (device, last_valid_seq) in others {
            let user = &self.hub.identity.user;
            let sig = user.sign_revocation(group, device, last_valid_seq);
            let revoke = Body::DeviceRevoke {
                device,
                last_valid_seq,
                owner_sig: Some(sig),
            };
            self.write(None, revoke).await?;
        }
        Ok(())
    }
}
