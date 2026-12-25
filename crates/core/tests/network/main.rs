//! Several devices in one process, connected over the loopback interface.

mod files;
mod hostile;
mod joining;
mod sync;

use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};

use aravan_core::CoreEvent;
use aravan_core::identity::{Founding, Identity, Keys};
use aravan_core::journal::Journal;
use aravan_core::net::{
    How, JOIN_ALPN, JoinError, NetConfig, Network, Node, SYNC_ALPN, SessionEnd,
};
use aravan_core::screen::Screens;
use aravan_core::sound::NoSound;
use aravan_core::store::{Store, Stored};
use aravan_protocol::*;
use tokio::sync::broadcast;

const CHANNEL: Option<ChannelId> = Some(ChannelId(EventId([7; 32])));

fn now_ms() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    now.unwrap().as_millis() as u64
}

fn message(text: &str) -> Body {
    Body::MessageCreate {
        text: text.into(),
        reply_to: None,
        mentions: vec![],
        attachments: vec![],
    }
}

fn config() -> NetConfig {
    NetConfig {
        network: Network::Local,
        now_ms,
        ..NetConfig::default()
    }
}

struct Member {
    person: UserKey,
    identity: Identity,
    journal: Journal,
}

impl Member {
    fn new(keys: Keys, journal: Journal) -> Member {
        Member {
            person: keys.user.unwrap(),
            identity: keys.identity,
            journal,
        }
    }

    async fn start(self) -> Node {
        self.start_with(config()).await
    }

    async fn start_with(self, config: NetConfig) -> Node {
        start(self.identity, self.journal, config).await
    }
}

async fn start(identity: Identity, journal: Journal, config: NetConfig) -> Node {
    let (sound, screens) = (Arc::new(NoSound), Screens::none());
    let node = Node::start(journal, identity, "no files".into(), sound, screens, config);
    node.await.unwrap()
}

fn copy(from: &Journal, to: &mut Journal) {
    let missing = to.have().missing_from(from.have());
    let events = from.load(&from.outgoing(&missing).unwrap()).unwrap();
    assert!(!to.receive(events, now_ms()).unwrap().incomplete);
}

/// A group whose members all know each other. The first one is the admin.
fn group_of(count: usize) -> Vec<Member> {
    let store = || Store::open_in_memory().unwrap();
    let founding = Founding::new(now_ms()).unwrap();
    let journal = Journal::create(store(), &founding, "Друзья").unwrap();
    let mut members = vec![Member::new(founding.keys, journal)];
    for _ in 1..count {
        let admin = &mut members[0];
        let keys = Keys::of_newcomer(admin.journal.group()).unwrap();
        let identity = &keys.identity;
        let (user, via) = (identity.user(), Admission::ByAdmin);
        let add = Body::MemberAdd { user, via };
        admin
            .journal
            .write(&admin.identity, None, add, now_ms())
            .unwrap();
        let group = admin.journal.group();
        let mut journal = Journal::empty(store(), group, identity.device.id()).unwrap();
        copy(&admin.journal, &mut journal);
        let cert = identity.cert.clone();
        journal
            .write(identity, None, Body::DeviceAdd { cert }, now_ms())
            .unwrap();
        copy(&journal, &mut admin.journal);
        members.push(Member::new(keys, journal));
    }
    for i in 1..count {
        let (admin, others) = members.split_at_mut(1);
        copy(&admin[0].journal, &mut others[i - 1].journal);
    }
    members
}

async fn remove(node: &Node, user: UserId) {
    let seen = node.journal(move |j| j.seen(&user)).await.unwrap();
    let remove = Body::MemberRemove {
        user,
        seen,
        owner_sig: None,
    };
    node.write(None, remove).await.unwrap();
}

/// Everything in the history with its verdict.
async fn history(node: &Node) -> Vec<(EventId, Stored)> {
    let read = |journal: &mut Journal| {
        let mut all = vec![];
        let store = journal.store();
        store
            .for_each(|e, status| all.push((e.id, status)))
            .unwrap();
        all
    };
    node.journal(read).await.unwrap()
}

async fn eventually<F: Future<Output = bool>>(what: &str, mut check: impl FnMut() -> F) {
    for _ in 0..1_000 {
        if check().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("did not happen: {what}");
}

async fn become_equal(a: &Node, b: &Node) {
    eventually("equal histories", || async {
        history(a).await == history(b).await
    })
    .await;
}

async fn wait_for<T>(
    events: &mut broadcast::Receiver<CoreEvent>,
    mut pick: impl FnMut(CoreEvent) -> Option<T>,
) -> T {
    let wait = async {
        loop {
            if let Some(found) = pick(events.recv().await.unwrap()) {
                return found;
            }
        }
    };
    let found = tokio::time::timeout(Duration::from_secs(10), wait).await;
    found.expect("the event did not come")
}

/// All that a device has, in one message.
fn have(known: VersionVector) -> SyncMsg {
    let is_last = true;
    SyncMsg::Have { known, is_last }
}

/// Speaks the wire format by hand, with the key of a real member.
async fn raw_connection(to: &Node, identity: &Identity) -> iroh::endpoint::Connection {
    raw_connection_to(to, identity, SYNC_ALPN).await
}

async fn raw_connection_to(
    to: &Node,
    identity: &Identity,
    alpn: &[u8],
) -> iroh::endpoint::Connection {
    use iroh::endpoint::presets;
    let key = iroh::SecretKey::from_bytes(&identity.device.seed());
    let endpoint = iroh::Endpoint::builder(presets::Minimal)
        .relay_mode(iroh::RelayMode::Disabled)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .unwrap()
        .secret_key(key)
        .bind()
        .await
        .unwrap();
    let connection = endpoint.connect(to.addr(), alpn).await.unwrap();
    // The endpoint has to outlive the connection.
    std::mem::forget(endpoint);
    connection
}
