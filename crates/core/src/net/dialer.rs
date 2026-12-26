//! Keeps us connected to everyone who is online.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use aravan_protocol::DeviceId;
use iroh::endpoint::RelayStatus;
use iroh::{EndpointAddr, Watcher};
use tokio::sync::broadcast::error::RecvError;
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep_until, timeout};

use super::{Node, SessionEnd, endpoint_id};
use crate::CoreEvent;
use crate::journal::Journal;

struct Attempt {
    failed: usize,
    next: Instant,
    dialing: bool,
    /// Since the last time that we talked, and it is known already.
    refused: bool,
}

/// Dials every device of the group that we are not talking to. The longer it
/// does not answer, the longer the pauses. When the internet comes back
/// after a break, all of them are dialed at once: it was not their fault.
pub(crate) async fn keep_connected(node: Arc<Node>) {
    let own = node.device();
    let mut events = node.events();
    let mut relay = node.router.endpoint().home_relay_status();
    let mut online = is_online(&relay.get());
    let mut attempts: HashMap<DeviceId, Attempt> = HashMap::new();
    let mut dials: JoinSet<(DeviceId, Result<(), SessionEnd>)> = JoinSet::new();
    loop {
        let others = |journal: &mut Journal| journal.active_devices();
        let Ok(mut others) = node.journal(others).await else {
            return;
        };
        others.retain(|device| *device != own);
        attempts.retain(|device, attempt| attempt.dialing || others.contains(device));
        let connected = node.connected();
        let now = Instant::now();
        let mut wake = now + Duration::from_secs(3600);
        for device in others {
            let attempt = attempts.entry(device).or_insert(Attempt {
                failed: 0,
                next: now,
                dialing: false,
                refused: false,
            });
            if attempt.dialing || connected.contains(&device) {
                continue;
            }
            if attempt.next > now {
                wake = wake.min(attempt.next);
                continue;
            }
            attempt.dialing = true;
            let node = node.clone();
            dials.spawn(async move { (device, dial(&node, device).await) });
        }

        // Until something happens that may change whom to dial.
        loop {
            tokio::select! {
                Some(done) = dials.join_next() => {
                    let Ok((device, result)) = done else { break };
                    let Some(attempt) = attempts.get_mut(&device) else { break };
                    attempt.dialing = false;
                    attempt.failed = match &result {
                        Ok(()) | Err(SessionEnd::Duplicate) => 0,
                        Err(end) => {
                            tracing::debug!(?device, "cannot connect: {end}");
                            attempt.failed + 1
                        }
                    };
                    if result == Err(SessionEnd::NotWelcome)
                        && !std::mem::replace(&mut attempt.refused, true)
                    {
                        node.hub.emit(CoreEvent::NotWelcome(device));
                    }
                    attempt.next = Instant::now() + pause(&node, attempt.failed);
                    break;
                }
                event = events.recv() => match event {
                    Ok(CoreEvent::PeerDisconnected(device)) => {
                        if let Some(attempt) = attempts.get_mut(&device) {
                            attempt.refused = false;
                            attempt.failed = 0;
                            attempt.next = Instant::now() + pause(&node, 0);
                        }
                        break;
                    }
                    Ok(CoreEvent::GroupChanged) | Err(RecvError::Lagged(_)) => break,
                    Ok(_) => {}
                    Err(RecvError::Closed) => return,
                },
                Ok(status) = relay.updated() => {
                    let was_online = std::mem::replace(&mut online, is_online(&status));
                    if online && !was_online {
                        for attempt in attempts.values_mut() {
                            attempt.failed = 0;
                            attempt.next = Instant::now();
                        }
                        break;
                    }
                }
                () = sleep_until(wake) => break,
            }
        }
    }
}

fn is_online(relays: &[RelayStatus]) -> bool {
    relays.iter().any(RelayStatus::is_connected)
}

async fn dial(node: &Node, device: DeviceId) -> Result<(), SessionEnd> {
    let addr = EndpointAddr::new(endpoint_id(device)?);
    let dial = async {
        match node.dial(addr).await {
            Err(SessionEnd::NotWelcome) => node.introduce(device).await,
            result => result,
        }
    };
    let limit = node.hub.config.patience * 3;
    timeout(limit, dial)
        .await
        .unwrap_or(Err(SessionEnd::Silent))
}

/// With up to a fifth on top, so that a whole group does not dial in step.
fn pause(node: &Node, failed: usize) -> Duration {
    let backoff = &node.hub.config.backoff;
    let pause = backoff[failed.saturating_sub(1).min(backoff.len() - 1)];
    let mut byte = [0];
    let _ = getrandom::fill(&mut byte);
    pause + pause.mul_f32(f32::from(byte[0]) / 255.0 / 5.0)
}
