//! Several devices in one process, connected over the loopback interface.

use std::future::Future;
use std::time::Duration;

use aravan_core::CoreEvent;
use aravan_core::identity::{Identity, MemoryKeyStore};
use aravan_core::journal::Journal;
use aravan_core::net::{NetConfig, Network, Node, SYNC_ALPN, SessionEnd};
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
    identity: Identity,
    journal: Journal,
}

impl Member {
    async fn start(self) -> Node {
        self.start_with(config()).await
    }

    async fn start_with(self, config: NetConfig) -> Node {
        Node::start(self.journal, self.identity, config)
            .await
            .unwrap()
    }
}

fn copy(from: &Journal, to: &mut Journal) {
    let missing = to.have().missing_from(from.have());
    let events = from.load(&from.outgoing(&missing).unwrap()).unwrap();
    assert!(!to.receive(events, now_ms()).unwrap().incomplete);
}

/// A group whose members all know each other. The first one is the admin.
fn group_of(count: usize) -> Vec<Member> {
    let identity = || Identity::create(&MemoryKeyStore::default()).unwrap();
    let store = || Store::open_in_memory().unwrap();
    let admin = identity();
    let journal = Journal::create(store(), &admin, "Друзья", now_ms()).unwrap();
    let mut members = vec![Member {
        identity: admin,
        journal,
    }];
    for _ in 1..count {
        let identity = identity();
        let (user, via) = (identity.user.id(), Admission::ByAdmin);
        let admin = &mut members[0];
        let add = Body::MemberAdd { user, via };
        admin
            .journal
            .write(&admin.identity, None, add, now_ms())
            .unwrap();
        let group = admin.journal.group();
        let mut journal = Journal::empty(store(), group, identity.device.id()).unwrap();
        copy(&admin.journal, &mut journal);
        let cert = identity.user.certify(group, identity.device.id());
        journal
            .write(&identity, None, Body::DeviceAdd { cert }, now_ms())
            .unwrap();
        copy(&journal, &mut admin.journal);
        members.push(Member { identity, journal });
    }
    for i in 1..count {
        let (admin, others) = members.split_at_mut(1);
        copy(&admin[0].journal, &mut others[i - 1].journal);
    }
    members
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

#[tokio::test(flavor = "multi_thread")]
async fn histories_become_equal_after_connecting() {
    let mut members = group_of(2);
    for (i, count) in [(0, 300), (1, 5)] {
        let Member { identity, journal } = &mut members[i];
        for n in 0..count {
            let text = format!("сообщение {n}");
            journal
                .write(identity, CHANNEL, message(&text), now_ms())
                .unwrap();
        }
    }
    let borya = members.pop().unwrap().start().await;
    let anya = members.pop().unwrap().start().await;
    assert_ne!(history(&anya).await, history(&borya).await);
    anya.dial(borya.addr()).await.unwrap();
    become_equal(&anya, &borya).await;
    assert!(history(&anya).await.len() >= 305);
}

#[tokio::test(flavor = "multi_thread")]
async fn new_message_arrives_without_reconnecting() {
    let mut members = group_of(2);
    let borya = members.pop().unwrap().start().await;
    let anya = members.pop().unwrap().start().await;
    let mut events = borya.events();
    anya.dial(borya.addr()).await.unwrap();
    for text in ["раз", "два"] {
        let sent = anya.write(CHANNEL, message(text)).await.unwrap();
        let pick = |e| matches!(e, CoreEvent::Message(id) if id == sent.id).then_some(());
        wait_for(&mut events, pick).await;
    }
    let answer = borya.write(CHANNEL, message("три")).await.unwrap();
    eventually("the answer", || async {
        history(&anya).await.last() == Some(&(answer.id, Stored::Accepted))
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn message_reaches_a_peer_through_another() {
    let mut members = group_of(3);
    let vasya = members.pop().unwrap().start().await;
    let borya = members.pop().unwrap().start().await;
    let anya = members.pop().unwrap().start().await;
    anya.dial(borya.addr()).await.unwrap();
    borya.dial(vasya.addr()).await.unwrap();
    let sent = anya.write(CHANNEL, message("через Борю")).await.unwrap();
    eventually("the message", || async {
        history(&vasya).await.contains(&(sent.id, Stored::Accepted))
    })
    .await;
    assert_eq!(vasya.connected(), [borya.device()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn stranger_is_not_served() {
    let anya = group_of(1).pop().unwrap();
    let group = anya.journal.group();
    let anya = anya.start().await;
    let identity = Identity::create(&MemoryKeyStore::default()).unwrap();
    let store = Store::open_in_memory().unwrap();
    let journal = Journal::empty(store, group, identity.device.id()).unwrap();
    let stranger = Member { identity, journal }.start().await;
    let end = stranger.dial(anya.addr()).await;
    assert!(matches!(end, Err(SessionEnd::NotWelcome)), "{end:?}");
    assert!(history(&stranger).await.is_empty());
    assert!(anya.connected().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn removed_member_is_not_served() {
    let mut members = group_of(2);
    let user = members[1].identity.user.id();
    let borya = members.pop().unwrap().start().await;
    let anya = members.pop().unwrap().start().await;
    anya.dial(borya.addr()).await.unwrap();
    become_equal(&anya, &borya).await;

    anya.write(None, Body::MemberRemove { user }).await.unwrap();
    eventually("the end of the session", || async {
        anya.connected().is_empty() && borya.connected().is_empty()
    })
    .await;
    let after = anya.write(CHANNEL, message("без Бори")).await.unwrap();
    let end = borya.dial(anya.addr()).await;
    assert!(matches!(end, Err(SessionEnd::NotWelcome)), "{end:?}");
    let known = history(&borya).await;
    assert!(known.iter().all(|(id, _)| *id != after.id));
}

#[tokio::test(flavor = "multi_thread")]
async fn other_major_version_is_reported() {
    let mut members = group_of(2);
    let newer = ProtocolVersion { major: 9, minor: 3 };
    let borya = members.pop().unwrap();
    let user = borya.identity.user.id();
    let borya = borya
        .start_with(NetConfig {
            version: newer,
            app: "9.9.9".into(),
            ..config()
        })
        .await;
    let anya = members.pop().unwrap().start().await;
    let (mut at_anya, mut at_borya) = (anya.events(), borya.events());
    let end = anya.dial(borya.addr()).await;
    assert!(matches!(end, Err(SessionEnd::Incompatible)), "{end:?}");
    let pick = |e| match e {
        CoreEvent::Incompatible { user, version, app } => Some((user, version, app)),
        _ => None,
    };
    let seen = wait_for(&mut at_anya, pick).await;
    assert_eq!(seen, (user, newer, "9.9.9".to_string()));
    let (_, version, _) = wait_for(&mut at_borya, pick).await;
    assert_eq!(version, PROTOCOL_VERSION);
    assert!(anya.connected().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_clock_is_reported() {
    let mut members = group_of(2);
    let borya = members.pop().unwrap();
    let user = borya.identity.user.id();
    let fast = NetConfig {
        now_ms: || now_ms() + 7 * 60_000,
        ..config()
    };
    let borya = borya.start_with(fast).await;
    let anya = members.pop().unwrap().start().await;
    let mut events = anya.events();
    anya.dial(borya.addr()).await.unwrap();
    let pick = |e| match e {
        CoreEvent::WrongClock { user, ahead_ms } => Some((user, ahead_ms)),
        _ => None,
    };
    let (who, ahead_ms) = wait_for(&mut events, pick).await;
    assert_eq!(who, user);
    assert!((410_000..=420_500).contains(&ahead_ms), "{ahead_ms}");
}

#[tokio::test(flavor = "multi_thread")]
async fn split_log_is_reported() {
    let mut members = group_of(2);
    // Borya restored an old copy of his history and wrote again.
    let lost = {
        let Member { identity, journal } = &mut members[1];
        let head = journal
            .have()
            .head(&identity.user.id(), &identity.device.id());
        let hlc = Hlc { ms: now_ms(), c: 0 };
        let (user, device) = (identity.user.id(), identity.device.id());
        let body = message("потеряно");
        let content = EventContent::new(journal.group(), user, device, head, hlc, CHANNEL, &body);
        SignedEvent::sign(&content.unwrap(), &identity.device).unwrap()
    };
    members[0].journal.receive(vec![lost], now_ms()).unwrap();
    let Member { identity, journal } = &mut members[1];
    journal
        .write(identity, CHANNEL, message("снова"), now_ms())
        .unwrap();
    let who = (identity.user.id(), identity.device.id());

    let borya = members.pop().unwrap().start().await;
    let anya = members.pop().unwrap().start().await;
    let mut events = anya.events();
    anya.dial(borya.addr()).await.unwrap();
    let pick = |e| match e {
        CoreEvent::LogForked { user, device } => Some((user, device)),
        _ => None,
    };
    assert_eq!(wait_for(&mut events, pick).await, who);
    // Everything else still works.
    let sent = anya.write(CHANNEL, message("дальше")).await.unwrap();
    eventually("the message", || async {
        history(&borya).await.contains(&(sent.id, Stored::Accepted))
    })
    .await;
}

/// Speaks the wire format by hand, with the key of a real member.
async fn raw_connection(to: &Node, identity: &Identity) -> iroh::endpoint::Connection {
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
    let connection = endpoint.connect(to.addr(), SYNC_ALPN).await.unwrap();
    // The endpoint has to outlive the connection.
    std::mem::forget(endpoint);
    connection
}

#[tokio::test(flavor = "multi_thread")]
async fn oversized_frame_closes_the_connection() {
    let mut members = group_of(2);
    let borya = members.pop().unwrap().identity;
    let anya = members.pop().unwrap().start().await;
    let connection = raw_connection(&anya, &borya).await;
    let (mut send, _recv) = connection.open_bi().await.unwrap();
    send.write_all(&u32::MAX.to_le_bytes()).await.unwrap();
    let closed = tokio::time::timeout(Duration::from_secs(5), connection.closed());
    closed.await.expect("still open");
    assert!(anya.connected().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn silent_peer_is_dropped() {
    let mut members = group_of(2);
    let borya = members.pop().unwrap().identity;
    let impatient = NetConfig {
        patience: Duration::from_millis(300),
        ..config()
    };
    let anya = members.pop().unwrap().start_with(impatient).await;
    let connection = raw_connection(&anya, &borya).await;
    let (mut send, _recv) = connection.open_bi().await.unwrap();
    // The first byte of a length, and then nothing.
    send.write_all(&[1]).await.unwrap();
    let closed = tokio::time::timeout(Duration::from_secs(5), connection.closed());
    closed.await.expect("still open");
}
