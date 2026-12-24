//! Several devices in one process, connected over the loopback interface.

use std::future::Future;
use std::time::Duration;

use aravan_core::CoreEvent;
use aravan_core::identity::{Identity, MemoryKeyStore};
use aravan_core::journal::Journal;
use aravan_core::net::{
    How, JOIN_ALPN, JoinError, NetConfig, Network, Node, SYNC_ALPN, SessionEnd,
};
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

// ---------- joining ----------

fn new_identity() -> Identity {
    Identity::create(&MemoryKeyStore::default()).unwrap()
}

/// A device that knows the group only from a link.
async fn newcomer(identity: Identity, group: GroupId, config: NetConfig) -> Node {
    let store = Store::open_in_memory().unwrap();
    let journal = Journal::empty(store, group, identity.device.id()).unwrap();
    Member { identity, journal }.start_with(config).await
}

fn invite(admin: &Member, secret: u8, issued_ms: u64) -> Ticket {
    let issued = Hlc {
        ms: issued_ms,
        c: 0,
    };
    let group = admin.journal.group();
    Ticket::new(&admin.identity.user, group, issued, vec![], [secret; 32]).unwrap()
}

async fn members_of(node: &Node) -> Vec<UserId> {
    let read = |journal: &mut Journal| journal.timeline().members().keys().copied().collect();
    node.journal(read).await.unwrap()
}

/// Asks to be let in by these devices, in this order.
async fn join(node: &Node, through: &[&Node], how: How) -> Result<(), JoinError> {
    for peer in through {
        node.add_addr(peer.addr());
    }
    let peers: Vec<_> = through.iter().map(|peer| peer.device()).collect();
    node.join(&peers, how, Some("Вася")).await
}

#[tokio::test(flavor = "multi_thread")]
async fn newcomer_joins_by_link_and_sees_history() {
    let mut anya = group_of(1).pop().unwrap();
    let Member { identity, journal } = &mut anya;
    for n in 0..50 {
        let text = format!("до Васи {n}");
        journal
            .write(identity, CHANNEL, message(&text), now_ms())
            .unwrap();
    }
    let ticket = invite(&anya, 5, now_ms());
    let group = anya.journal.group();
    let anya = anya.start().await;
    let vasya = new_identity();
    let user = vasya.user.id();
    let vasya = newcomer(vasya, group, config()).await;
    join(&vasya, &[&anya], How::Invite(ticket)).await.unwrap();

    let read = |journal: &mut Journal| {
        let channel = CHANNEL.unwrap();
        journal.messages(&channel, None, 100).unwrap().len()
    };
    assert_eq!(vasya.journal(read).await.unwrap(), 50);
    let sent = vasya.write(CHANNEL, message("я тут")).await.unwrap();
    become_equal(&anya, &vasya).await;
    assert!(history(&anya).await.contains(&(sent.id, Stored::Accepted)));
    let people = anya.journal(|j| j.people().unwrap()).await.unwrap();
    let found = people.iter().find(|p| p.user == user).unwrap();
    assert_eq!(found.name, "Вася");
    // Now an ordinary member: the next connection needs no invite.
    let device = vasya.device();
    assert!(anya.journal(move |j| j.is_welcome(&device)).await.unwrap());
}

#[tokio::test(flavor = "multi_thread")]
async fn member_admits_while_the_admin_is_offline() {
    let mut members = group_of(2);
    let ticket = invite(&members[0], 5, now_ms());
    let group = members[0].journal.group();
    let offline = DeviceId([0x42; 32]);
    let borya = members.pop().unwrap().start().await;
    let vasya = new_identity();
    let user = vasya.user.id();
    let vasya = newcomer(vasya, group, config()).await;
    vasya.add_addr(borya.addr());
    // The first device in the link does not answer.
    let peers = [offline, borya.device()];
    vasya
        .join(&peers, How::Invite(ticket), Some("Вася"))
        .await
        .unwrap();
    assert!(members_of(&borya).await.contains(&user));
}

#[tokio::test(flavor = "multi_thread")]
async fn used_and_expired_links_are_refused_with_a_reason() {
    const WEEK: u64 = 7 * 24 * 60 * 60 * 1000;
    let anya = group_of(1).pop().unwrap();
    let group = anya.journal.group();
    let ticket = invite(&anya, 5, now_ms());
    let expired = invite(&anya, 6, now_ms() - WEEK - 1_000);
    let mut forged = invite(&anya, 7, now_ms());
    forged.secret = [8; 32];
    let anya = anya.start().await;
    let first = newcomer(new_identity(), group, config()).await;
    join(&first, &[&anya], How::Invite(ticket.clone()))
        .await
        .unwrap();
    for (ticket, reason) in [
        (ticket, JoinRefusal::InviteUsed),
        (expired, JoinRefusal::InviteExpired),
        (forged, JoinRefusal::BadInvite),
    ] {
        let late = newcomer(new_identity(), group, config()).await;
        let end = join(&late, &[&anya], How::Invite(ticket)).await;
        assert!(
            matches!(&end, Err(JoinError::Refused(r)) if *r == reason),
            "{end:?}"
        );
        assert!(history(&late).await.is_empty());
    }
    assert_eq!(members_of(&anya).await.len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn loser_of_an_invite_race_can_use_the_next_link() {
    let mut members = group_of(2);
    let group = members[0].journal.group();
    let (shared, next) = (
        invite(&members[0], 5, now_ms()),
        invite(&members[0], 6, now_ms()),
    );
    let borya = members.pop().unwrap().start().await;
    let anya = members.pop().unwrap().start().await;
    // Anya and Borya are not connected, so both let someone in.
    let (vasya, gena) = (new_identity(), new_identity());
    let people = [vasya.user.id(), gena.user.id()];
    let vasya = newcomer(vasya, group, config()).await;
    let gena = newcomer(gena, group, config()).await;
    join(&vasya, &[&anya], How::Invite(shared.clone()))
        .await
        .unwrap();
    join(&gena, &[&borya], How::Invite(shared)).await.unwrap();
    anya.dial(borya.addr()).await.unwrap();
    // Borya also keeps what the loser wrote, so only the outcome is the same.
    eventually("the same members", || async {
        let (a, b) = (members_of(&anya).await, members_of(&borya).await);
        a == b && a.len() == 3
    })
    .await;
    let left = members_of(&anya).await;
    let losers: Vec<_> = people.iter().filter(|p| !left.contains(p)).collect();
    assert_eq!(losers.len(), 1);
    let loser = if *losers[0] == people[0] {
        &vasya
    } else {
        &gena
    };
    // Nobody talks to the loser any more, so they hear about it only as a refusal.
    let end = loser.dial(borya.addr()).await;
    assert!(matches!(end, Err(SessionEnd::NotWelcome)), "{end:?}");
    join(loser, &[&anya], How::Invite(next)).await.unwrap();
    let sent = loser.write(CHANNEL, message("ура")).await.unwrap();
    eventually("the message", || async {
        history(&borya).await.contains(&(sent.id, Stored::Accepted))
    })
    .await;
}

static CLOCK_ERROR_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(7 * 60_000);

/// The clock of the newcomer is 7 minutes slow, then it is corrected.
#[tokio::test(flavor = "multi_thread")]
async fn newcomer_with_wrong_clock_is_told_so() {
    use std::sync::atomic::Ordering::SeqCst;
    let anya = group_of(1).pop().unwrap();
    let (group, ticket) = (anya.journal.group(), invite(&anya, 5, now_ms()));
    let anya = anya.start().await;
    let vasya = new_identity();
    let device = vasya.device.id();
    let slow = NetConfig {
        now_ms: || now_ms() - CLOCK_ERROR_MS.load(SeqCst),
        ..config()
    };
    let vasya = newcomer(vasya, group, slow).await;
    let end = join(&vasya, &[&anya], How::Invite(ticket.clone())).await;
    let Err(JoinError::WrongClock { ahead_ms }) = end else {
        panic!("{end:?}");
    };
    assert!((-425_000..=-419_000).contains(&ahead_ms), "{ahead_ms}");
    let own = move |j: &mut Journal| j.store().last_own(&device).unwrap().is_some();
    assert!(
        !vasya.journal(own).await.unwrap(),
        "wrote with a wrong clock"
    );

    CLOCK_ERROR_MS.store(0, SeqCst);
    join(&vasya, &[&anya], How::Invite(ticket)).await.unwrap();
    become_equal(&anya, &vasya).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn recovery_by_phrase_revokes_the_old_device() {
    let mut members = group_of(2);
    let group = members[0].journal.group();
    let lost = members.pop().unwrap().identity;
    let anya = members.pop().unwrap().start().await;
    let phrase = lost.user.to_phrase();
    let found = Identity::recover(&MemoryKeyStore::default(), &phrase).unwrap();
    let new_device = found.device.id();
    let borya = newcomer(found, group, config()).await;
    join(&borya, &[&anya], How::Recovery).await.unwrap();
    become_equal(&anya, &borya).await;
    let old_device = lost.device.id();
    let check = move |j: &mut Journal| (j.is_welcome(&new_device), j.is_welcome(&old_device));
    assert_eq!(anya.journal(check).await.unwrap(), (true, false));
    assert_eq!(members_of(&anya).await.len(), 2);

    // Whoever has the old device cannot come back with it, even as a new one.
    let thief = newcomer(lost, group, config()).await;
    let end = join(&thief, &[&anya], How::Recovery).await;
    let refused = matches!(end, Err(JoinError::Refused(JoinRefusal::BadCertificate)));
    assert!(refused, "{end:?}");
    assert!(history(&thief).await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn device_link_does_not_admit_a_stranger() {
    let anya = group_of(1).pop().unwrap();
    let group = anya.journal.group();
    let anya = anya.start().await;
    let stranger = newcomer(new_identity(), group, config()).await;
    let end = join(&stranger, &[&anya], How::Recovery).await;
    let refused = matches!(end, Err(JoinError::Refused(JoinRefusal::NotMember)));
    assert!(refused, "{end:?}");
    let elsewhere = newcomer(new_identity(), GroupId([1; 32]), config()).await;
    let end = join(&elsewhere, &[&anya], How::Recovery).await;
    let refused = matches!(end, Err(JoinError::Refused(JoinRefusal::WrongGroup)));
    assert!(refused, "{end:?}");
    assert!(anya.connected().is_empty());
}

/// The certificate is right, but it was made for another device.
#[tokio::test(flavor = "multi_thread")]
async fn stolen_certificate_does_not_help() {
    let mut members = group_of(2);
    let group = members[0].journal.group();
    let borya = members.pop().unwrap().identity;
    let anya = members.pop().unwrap().start().await;
    let thief = new_identity();
    let connection = raw_connection_to(&anya, &thief, JOIN_ALPN).await;
    let request = JoinRequest::Device {
        version: PROTOCOL_VERSION,
        now_ms: now_ms(),
        cert: borya.user.certify(group, borya.device.id()),
    };
    let (mut send, mut recv) = connection.open_bi().await.unwrap();
    let bytes = request.encode();
    send.write_all(&(bytes.len() as u32).to_le_bytes())
        .await
        .unwrap();
    send.write_all(&bytes).await.unwrap();
    let mut len = [0; 4];
    recv.read_exact(&mut len).await.unwrap();
    let mut reply = vec![0; u32::from_le_bytes(len) as usize];
    recv.read_exact(&mut reply).await.unwrap();
    let reply = JoinReply::decode(&reply).unwrap();
    let bad = JoinRefusal::BadCertificate;
    assert!(
        matches!(reply, JoinReply::Refused { reason, .. } if reason == bad),
        "{reply:?}"
    );
}
