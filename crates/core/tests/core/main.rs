//! The core the way the interface uses it.

#[path = "../../../media/tests/common/board.rs"]
mod board;
mod files;
mod screen;
mod voice;

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

use aravan_core::identity::{IdentityError, KeyStore, Keys, MemoryKeyStore};
use aravan_core::journal::{Journal, JournalError};
use aravan_core::net::{JoinError, NetConfig, Network, NodeError, Reach};
use aravan_core::screen::Screens;
use aravan_core::sound::NoSound;
use aravan_core::store::Store;
use aravan_core::unread::Notice;
use aravan_core::view::{Decision, Message};
use aravan_core::{Config, Core, CoreError, CoreEvent, Standing};
use aravan_protocol::{
    Admission, BlobHash, Body, ChannelId, ChannelKind, DeviceKey, DeviceLink, EventContent,
    EventId, GroupId, Hlc, JoinRefusal, Look, MAX_AVATAR_BYTES, Reject, Role, SALT_BYTES,
    SignedEvent, Ticket, UserId, UserKey, VersionVector,
};
use iroh::{EndpointAddr, RelayMap, RelayUrl};
use iroh_relay::server::testing::self_signed_tls_certs_and_config;
use iroh_relay::server::{CertConfig, RelayConfig, RelayUrls, Server, ServerConfig, TlsConfig};
use tokio::sync::broadcast::Receiver;

/// The computer of one person.
struct Home {
    dir: tempfile::TempDir,
    keys: Arc<MemoryKeyStore>,
}

impl Home {
    fn new() -> Home {
        Home {
            dir: tempfile::tempdir().unwrap(),
            keys: Arc::default(),
        }
    }

    fn config(&self, known: &[&Core]) -> Config {
        Config {
            data_dir: self.dir.path().into(),
            keys: self.keys.clone(),
            sound: Arc::new(NoSound),
            screens: Screens::none(),
            net: NetConfig {
                network: Network::Local,
                known: known.iter().map(|core| core.node().addr()).collect(),
                backoff: [20, 40, 80, 160, 320].map(Duration::from_millis),
                ..NetConfig::default()
            },
        }
    }

    async fn create(&self) -> Core {
        Core::create(self.config(&[]), "Друзья", "Аня")
            .await
            .unwrap()
    }

    async fn open(&self, known: &[&Core]) -> Core {
        Core::open(self.config(known)).await.unwrap().unwrap()
    }

    /// Joins with a fresh link from `through`.
    async fn join(&self, through: &Core, name: &str) -> Core {
        let link = through.invite().await.unwrap();
        let config = self.config(&[through]);
        Core::join(config, &link, name).await.unwrap()
    }
}

/// The 24 words of someone who has not written them down yet.
fn phrase(core: &Core) -> String {
    core.phrase().unwrap().unwrap()
}

/// A link from someone who does not answer.
fn dead_link() -> String {
    let peers = vec![DeviceKey::from_seed([8; 32]).id()];
    let ticket = Ticket::new(GroupId([1; 32]), EventId([2; 32]), [5; 32], peers);
    ticket.unwrap().to_link()
}

fn is(error: &CoreError, expected: Reject) -> bool {
    let CoreError::Node(NodeError::Journal(JournalError::Rejected(reason))) = error else {
        return false;
    };
    *reason == expected
}

async fn channel(core: &Core) -> ChannelId {
    core.channels().await.unwrap()[0].id
}

async fn messages(core: &Core) -> Vec<Message> {
    let channel = channel(core).await;
    core.messages(channel, None, 1_000).await.unwrap()
}

async fn texts(core: &Core) -> Vec<String> {
    let messages = messages(core).await.into_iter();
    messages.filter_map(|m| m.text).collect()
}

async fn say(core: &Core, text: &str) {
    core.send(channel(core).await, text, None).await.unwrap();
}

async fn eventually<F: Future<Output = bool>>(what: &str, check: impl FnMut() -> F) {
    within(Duration::from_secs(10), what, check).await;
}

async fn within<F: Future<Output = bool>>(
    limit: Duration,
    what: &str,
    mut check: impl FnMut() -> F,
) {
    let start = std::time::Instant::now();
    while !check().await {
        assert!(start.elapsed() < limit, "did not happen: {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn group_survives_a_restart() {
    let home = Home::new();
    assert!(Core::open(home.config(&[])).await.unwrap().is_none());
    let core = home.create().await;
    say(&core, "раз").await;
    let again = Core::create(home.config(&[]), "Ещё одна", "Аня").await;
    assert!(matches!(again, Err(CoreError::AlreadyRunning)));
    core.stop().await;

    let again = Core::create(home.config(&[]), "Ещё одна", "Аня").await;
    assert!(matches!(again, Err(CoreError::AlreadyInGroup)));
    let core = home.open(&[]).await;
    say(&core, "два").await;
    assert_eq!(texts(&core).await, ["раз", "два"]);
    let people = core.people().await.unwrap();
    assert_eq!(people[0].name, "Аня");
    assert_eq!(people[0].role, Role::Admin);
    assert_eq!(core.channels().await.unwrap()[0].name, "общий");
    core.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn messages_written_offline_arrive_after_reconnect() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    say(&borya, "вместе").await;
    eventually("the first message", || async {
        texts(&anya).await == ["вместе"]
    })
    .await;
    borya.stop().await;

    say(&anya, "Аня одна").await;
    // Borya does not know where Anya is.
    let borya = at_borya.open(&[]).await;
    say(&borya, "Боря один").await;
    assert_eq!(texts(&borya).await, ["вместе", "Боря один"]);
    borya.node().add_addr(anya.node().addr());
    eventually("equal histories", || async {
        messages(&anya).await == messages(&borya).await && texts(&anya).await.len() == 3
    })
    .await;
    let mut all = texts(&anya).await;
    all.sort();
    assert_eq!(all, ["Аня одна", "Боря один", "вместе"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn simultaneous_dials_leave_one_session() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    let (a, b) = (anya.node().device(), borya.node().device());
    for round in 0..5 {
        // Both see the break at once and both dial again.
        borya.node().disconnect(a);
        anya.node().disconnect(b);
        let text = format!("раунд {round}");
        say(&anya, &text).await;
        eventually("the message", || async {
            texts(&borya).await.last() == Some(&text)
        })
        .await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    // Connections, not devices: the loser has to be closed on both sides.
    assert_eq!((anya.node().sessions(), borya.node().sessions()), (1, 1));
    assert_eq!(anya.node().connected(), [b]);
    assert_eq!(borya.node().connected(), [a]);
    assert_eq!(texts(&borya).await.len(), 5);
    assert_eq!(anya.peers().await.unwrap().len(), 1);
    assert!(anya.peers().await.unwrap()[0].direct);
}

/// The first event of the newcomer gets lost together with the connection.
#[tokio::test(flavor = "multi_thread")]
async fn connection_lost_right_after_joining_does_not_lock_anyone_out() {
    let anya = Home::new().create().await;
    for name in ["Боря", "Вася", "Гена"] {
        let core = Home::new().join(&anya, name).await;
        anya.node().disconnect(core.node().device());
        say(&core, name).await;
        eventually("the message", || async {
            texts(&anya).await.last().map(String::as_str) == Some(name)
        })
        .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn five_devices_converge() {
    let homes: Vec<Home> = (0..5).map(|_| Home::new()).collect();
    let mut cores = vec![homes[0].create().await];
    for (home, name) in homes[1..].iter().zip(["Боря", "Вася", "Гена", "Даша"]) {
        let core = home.join(&cores[0], name).await;
        cores.push(core);
    }
    for round in 0..3 {
        for (i, core) in cores.iter().enumerate() {
            say(core, &format!("{i}-{round}")).await;
        }
    }
    let cores = &cores;
    eventually("equal histories", || async {
        let expected = messages(&cores[0]).await;
        for core in &cores[1..] {
            if messages(core).await != expected {
                return false;
            }
        }
        expected.len() == 15
    })
    .await;
    for core in cores {
        assert_eq!(core.people().await.unwrap().len(), 5);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn invite_lists_several_devices() {
    let homes: Vec<Home> = (0..3).map(|_| Home::new()).collect();
    let anya = homes[0].create().await;
    let borya = homes[1].join(&anya, "Боря").await;
    let vasya = homes[2].join(&anya, "Вася").await;
    // Everyone has to hear about everyone first.
    for core in [&anya, &borya] {
        eventually("three devices", || async {
            let devices = core.node().journal(|j| j.active_devices());
            devices.await.unwrap().len() == 3
        })
        .await;
    }
    let ticket = Ticket::from_link(&anya.invite().await.unwrap()).unwrap();
    let mut peers = ticket.peers;
    assert_eq!(
        peers.remove(0),
        anya.node().device(),
        "the inviter is first"
    );
    peers.sort();
    let mut others = [borya.node().device(), vasya.node().device()];
    others.sort();
    assert_eq!(peers, others);
    let link = DeviceLink::from_link(&borya.device_link().await.unwrap()).unwrap();
    assert_eq!(link.peers.len(), 3);
    assert!(matches!(borya.invite().await, Err(e) if is(&e, Reject::NotAllowed)));
}

#[tokio::test(flavor = "multi_thread")]
async fn refused_link_does_not_spoil_the_folder() {
    let (at_anya, at_borya, at_vasya) = (Home::new(), Home::new(), Home::new());
    let anya = at_anya.create().await;
    let link = anya.invite().await.unwrap();
    let _borya = Core::join(at_borya.config(&[&anya]), &link, "Боря")
        .await
        .unwrap();
    let late = Core::join(at_vasya.config(&[&anya]), &link, "Вася").await;
    let used = JoinRefusal::InviteUsed;
    assert!(
        matches!(&late, Err(CoreError::Join(JoinError::Refused(r))) if *r == used),
        "{:?}",
        late.err()
    );
    let bad = Core::join(at_vasya.config(&[&anya]), "aravan://join/мусор", "Вася").await;
    assert!(matches!(bad, Err(CoreError::Link(_))));
    assert!(Core::open(at_vasya.config(&[])).await.unwrap().is_none());
    let vasya = at_vasya.join(&anya, "Вася").await;
    say(&vasya, "со второго раза").await;
    assert_eq!(vasya.people().await.unwrap().len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelled_link_lets_nobody_in() {
    let (at_anya, at_borya, at_vasya) = (Home::new(), Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    // The link has to lead to both.
    eventually("the device of Borya", || async {
        let devices = anya.node().journal(|j| j.active_devices());
        devices.await.unwrap().len() == 2
    })
    .await;
    let lost = anya.invite().await.unwrap();
    let id = Ticket::from_link(&lost).unwrap().invite;
    // The one that Borya has used is not here any more.
    let open = anya.invites().await.unwrap();
    assert_eq!(
        open.iter().map(|invite| invite.id).collect::<Vec<_>>(),
        [id]
    );
    // First of all he has to hear of it.
    eventually("the refusal", || async {
        matches!(borya.cancel_invite(id).await, Err(e) if is(&e, Reject::NotAdmin))
    })
    .await;

    anya.cancel_invite(id).await.unwrap();
    assert!(anya.invites().await.unwrap().is_empty());
    let twice = anya.cancel_invite(id).await;
    assert!(matches!(twice, Err(e) if is(&e, Reject::InviteRevoked)));
    // Borya hears of it from Anya, so his computer refuses as well.
    eventually("the news", || async {
        let known = borya
            .node()
            .journal(move |j| j.timeline().check_invite(&id));
        known.await.unwrap() == Err(Reject::InviteRevoked)
    })
    .await;
    for host in [&anya, &borya] {
        let late = Core::join(at_vasya.config(&[host]), &lost, "Вася").await;
        let revoked = JoinRefusal::InviteRevoked;
        assert!(
            matches!(&late, Err(CoreError::Join(JoinError::Refused(r))) if *r == revoked),
            "{:?}",
            late.err()
        );
    }
    assert_eq!(anya.people().await.unwrap().len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn open_invites_are_remembered_until_they_expire() {
    let home = Home::new();
    let anya = home.create().await;
    let first = Ticket::from_link(&anya.invite().await.unwrap()).unwrap();
    let second = Ticket::from_link(&anya.invite().await.unwrap()).unwrap();
    anya.stop().await;

    let anya = home.open(&[]).await;
    let open = anya.invites().await.unwrap();
    let found: Vec<_> = open.iter().map(|i| i.id).collect();
    assert_eq!(found, [first.invite, second.invite]);
    anya.stop().await;

    static LATER: AtomicU64 = AtomicU64::new(0);
    LATER.store(open[1].expires_ms + 1, SeqCst);
    let mut config = home.config(&[]);
    config.net.now_ms = || LATER.load(SeqCst);
    let anya = Core::open(config).await.unwrap().unwrap();
    assert!(anya.invites().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn person_comes_back_with_the_phrase() {
    let (at_anya, at_borya, new_home) = (Home::new(), Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    say(&borya, "запомните меня").await;
    eventually("the message", || async { texts(&anya).await.len() == 1 }).await;
    let phrase = phrase(&borya);
    let old = borya.node().device();
    borya.stop().await;

    let link = anya.device_link().await.unwrap();
    let wrong = "abandon ".repeat(24);
    let bad = Core::recover(new_home.config(&[&anya]), &wrong, &link).await;
    assert!(matches!(bad, Err(CoreError::Identity(_))));
    let borya = Core::recover(new_home.config(&[&anya]), &phrase, &link)
        .await
        .unwrap();
    assert_eq!(texts(&borya).await, ["запомните меня"]);
    say(&borya, "я вернулся").await;
    eventually("the message", || async {
        texts(&anya).await == ["запомните меня", "я вернулся"]
    })
    .await;
    let people = anya.people().await.unwrap();
    assert_eq!(people.len(), 2);
    assert!(people.iter().any(|p| p.name == "Боря"));
    let welcome = anya.node().journal(move |j| j.is_welcome(&old));
    assert!(
        !welcome.await.unwrap(),
        "the lost computer is still trusted"
    );
}

/// Whoever steals the computer after that has only the computer.
#[tokio::test(flavor = "multi_thread")]
async fn words_are_shown_until_they_are_written_down() {
    let home = Home::new();
    let anya = home.create().await;
    let words = phrase(&anya);
    let seed = UserKey::from_phrase(&words).unwrap().seed();
    anya.stop().await;
    let anya = home.open(&[]).await;
    assert_eq!(phrase(&anya), words);

    anya.forget_phrase().unwrap();
    assert_eq!(anya.phrase().unwrap(), None);
    let record = home.keys.load().unwrap().unwrap();
    assert!(!record.windows(32).any(|part| part == seed));
    anya.stop().await;
    let anya = home.open(&[]).await;
    assert_eq!(anya.phrase().unwrap(), None);
    say(&anya, "я всё ещё тут").await;
}

/// Borya has two computers, and one of them is lost.
#[tokio::test(flavor = "multi_thread")]
async fn own_computer_is_cut_off_only_with_the_words() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    let words = phrase(&borya);
    let person = UserKey::from_phrase(&words).unwrap();
    let group = Keys::load(&*at_borya.keys)
        .unwrap()
        .unwrap()
        .identity
        .group();
    let other = DeviceKey::from_seed([7; 32]);
    let lost = other.id();
    let cert = person.certify(group, lost);
    let body = Body::DeviceAdd { cert }.seal([0; SALT_BYTES]).unwrap();
    let at = Hlc {
        ms: real() + 10,
        c: 0,
    };
    let added = EventContent::new(group, borya.user(), lost, None, at, None, &body);
    let added = SignedEvent::sign(&added, body.bytes, &other).unwrap();
    let receive = move |j: &mut Journal| j.receive(vec![added], real()).unwrap().new.len();
    assert_eq!(borya.node().journal(receive).await.unwrap(), 1);

    let without = borya.revoke(lost, None).await;
    assert!(matches!(without, Err(CoreError::PhraseNeeded)));
    let others = borya.revoke(lost, Some(&phrase(&anya))).await;
    assert!(matches!(others, Err(CoreError::PhraseNeeded)));
    let wrong = borya.revoke(lost, Some("abandon")).await;
    assert!(matches!(
        wrong,
        Err(CoreError::Identity(IdentityError::BadPhrase))
    ));
    borya.revoke(lost, Some(&words)).await.unwrap();
    let welcome = borya.node().journal(move |j| j.is_welcome(&lost));
    assert!(!welcome.await.unwrap());

    // An admin does not need the words of the person.
    let device = borya.node().device();
    eventually("the news", || async {
        anya.revoke(device, None).await.is_ok()
    })
    .await;
}

/// The computer of Borya is stolen, and he is an admin.
#[tokio::test(flavor = "multi_thread")]
async fn founder_stays_whatever_a_later_admin_does() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    anya.set_role(borya.user(), Role::Admin).await.unwrap();
    eventually("the role", || async { borya.invite().await.is_ok() }).await;
    let (founder, device) = (anya.user(), anya.node().device());
    let attempts = [
        borya.remove(founder).await,
        borya.set_role(founder, Role::Member).await,
        borya.revoke(device, None).await,
    ];
    for attempt in attempts {
        let error = attempt.unwrap_err();
        assert!(is(&error, Reject::NotSenior), "{error}");
    }
    anya.remove(borya.user()).await.unwrap();
    assert_eq!(anya.people().await.unwrap().len(), 1);
}

/// Whoever steals the computer of the founder cannot take the group away.
#[tokio::test(flavor = "multi_thread")]
async fn giving_up_ones_rights_takes_the_words() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    let (founder, words) = (anya.user(), phrase(&anya));
    anya.set_role(borya.user(), Role::Admin).await.unwrap();
    let without = [
        anya.remove(founder).await,
        anya.set_role(founder, Role::Member).await,
        anya.leave(&phrase(&borya)).await,
        anya.step_down(&phrase(&borya)).await,
    ];
    for attempt in without {
        assert!(matches!(attempt, Err(CoreError::PhraseNeeded)));
    }
    let is_admin = || async {
        let people = borya.people().await.unwrap();
        let anya = people.iter().find(|person| person.user == founder);
        anya.map(|anya| anya.role == Role::Admin)
    };
    assert_eq!(is_admin().await, Some(true));
    anya.step_down(&words).await.unwrap();
    eventually("the news", || async { is_admin().await == Some(false) }).await;
    anya.leave(&words).await.unwrap();
    eventually("the news", || async { is_admin().await.is_none() }).await;
    let last = borya.leave(&phrase(&borya)).await;
    let is_last = matches!(
        last,
        Err(CoreError::Node(NodeError::Journal(JournalError::LastAdmin)))
    );
    assert!(is_last, "{:?}", last.err());
}

/// The thief of the founder's computer has thrown Vasya out and left a friend
/// of theirs in the group. She comes back with her words and undoes it.
#[tokio::test(flavor = "multi_thread")]
async fn owner_undoes_what_the_thief_has_decided() {
    let homes: Vec<Home> = (0..5).map(|_| Home::new()).collect();
    let stolen = homes[0].create().await;
    let words = phrase(&stolen);
    let borya = homes[1].join(&stolen, "Боря").await;
    let vasya = homes[2].join(&stolen, "Вася").await;
    stolen.remove(vasya.user()).await.unwrap();
    let sock = homes[3].join(&stolen, "Вор").await;
    eventually("the news", || async {
        let people = borya.people().await.unwrap();
        people.iter().any(|person| person.name == "Вор")
    })
    .await;
    stolen.stop().await;

    let link = borya.device_link().await.unwrap();
    let config = homes[4].config(&[&borya]);
    let anya = Core::recover(config, &words, &link).await.unwrap();
    // Nobody can tell what the thief has done, so all of that is still there.
    assert_eq!(anya.people().await.unwrap().len(), 3);
    let decisions = anya.decisions_of(anya.user()).await.unwrap();
    let removal = decisions
        .iter()
        .find(|d| matches!(d.what, Body::MemberRemove { user, .. } if user == vasya.user()))
        .unwrap();
    let wrong = anya.disown(removal, Some(&phrase(&borya))).await;
    assert!(matches!(wrong, Err(CoreError::PhraseNeeded)));
    anya.disown(removal, Some(&words)).await.unwrap();
    for core in [&anya, &borya] {
        eventually("the old group", || async {
            let people = core.people().await.unwrap();
            let mut people: Vec<_> = people.iter().map(|person| person.user).collect();
            let mut expected = [anya.user(), borya.user(), vasya.user()];
            people.sort();
            expected.sort();
            people == expected
        })
        .await;
    }
    assert_ne!(sock.user(), vasya.user());
    let left = anya.decisions_of(anya.user()).await.unwrap();
    assert!(left.len() < decisions.len() && !left.contains(removal));
    assert!(borya.decisions_of(borya.user()).await.unwrap().is_empty());
}

async fn role_of(core: &Core, user: UserId) -> Option<Role> {
    let people = core.people().await.unwrap();
    let person = people.into_iter().find(|person| person.user == user);
    person.map(|person| person.role)
}

fn removal_of(user: UserId, decisions: &[Decision]) -> Decision {
    let is_it = |d: &&Decision| matches!(d.what, Body::MemberRemove { user: u, .. } if u == user);
    decisions.iter().find(is_it).unwrap().clone()
}

/// The thief has the computer of Borya, and he has not come back yet.
#[tokio::test(flavor = "multi_thread")]
async fn admin_undoes_what_the_thief_of_a_friend_has_decided() {
    let homes: Vec<Home> = (0..3).map(|_| Home::new()).collect();
    let anya = homes[0].create().await;
    let stolen = homes[1].join(&anya, "Боря").await;
    let vasya = homes[2].join(&anya, "Вася").await;
    let (borya, device) = (stolen.user(), stolen.node().device());
    anya.set_role(borya, Role::Admin).await.unwrap();
    eventually("the role", || async {
        stolen.remove(vasya.user()).await.is_ok()
    })
    .await;
    eventually("the news", || async {
        role_of(&anya, vasya.user()).await.is_none()
    })
    .await;

    let decisions = anya.decisions_of(borya).await.unwrap();
    let removal = removal_of(vasya.user(), &decisions);
    assert_eq!(removal.about, ["Вася"]);
    anya.disown(&removal, None).await.unwrap();
    assert_eq!(role_of(&anya, vasya.user()).await, Some(Role::Member));
    assert_eq!(role_of(&anya, borya).await, Some(Role::Admin));
    let welcome = anya.node().journal(move |j| j.is_welcome(&device));
    assert!(!welcome.await.unwrap());
}

/// Borya became an admin before Vasya. When he is one no more, Vasya can cut off
/// his computer, but what he decided back then is not for Vasya to undo.
#[tokio::test(flavor = "multi_thread")]
async fn decision_of_a_senior_admin_outlives_the_computer() {
    let homes: Vec<Home> = (0..4).map(|_| Home::new()).collect();
    let anya = homes[0].create().await;
    let borya = homes[1].join(&anya, "Боря").await;
    let vasya = homes[2].join(&anya, "Вася").await;
    let gena = homes[3].join(&anya, "Гена").await;
    for user in [borya.user(), vasya.user()] {
        anya.set_role(user, Role::Admin).await.unwrap();
    }
    eventually("the role", || async {
        borya.remove(gena.user()).await.is_ok()
    })
    .await;
    eventually("the news", || async {
        role_of(&anya, gena.user()).await.is_none()
    })
    .await;
    anya.set_role(borya.user(), Role::Member).await.unwrap();
    eventually("the news", || async {
        role_of(&vasya, borya.user()).await == Some(Role::Member)
            && role_of(&vasya, gena.user()).await.is_none()
    })
    .await;

    let decisions = vasya.decisions_of(borya.user()).await.unwrap();
    let removal = removal_of(gena.user(), &decisions);
    let undone = vasya.disown(&removal, None).await;
    assert!(matches!(undone, Err(CoreError::StillStands)), "{undone:?}");
    let device = borya.node().device();
    let welcome = vasya.node().journal(move |j| j.is_welcome(&device));
    assert!(!welcome.await.unwrap());
    assert_eq!(role_of(&vasya, gena.user()).await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn decisions_name_those_who_came_in_with_a_link() {
    let homes: Vec<Home> = (0..3).map(|_| Home::new()).collect();
    let anya = homes[0].create().await;
    let borya = homes[1].join(&anya, "Боря").await;
    let vasya = homes[2].join(&anya, "Вася").await;
    anya.set_role(borya.user(), Role::Admin).await.unwrap();
    eventually("the role", || async { borya.invite().await.is_ok() }).await;
    let decisions = borya.decisions_of(anya.user()).await.unwrap();
    let used = decisions
        .iter()
        .filter(|d| matches!(d.what, Body::InviteSeen { .. }));
    let about: Vec<_> = used.flat_map(|d| &d.about).collect();
    assert_eq!(about, ["Боря", "Вася"]);
    drop(vasya);
}

#[tokio::test(flavor = "multi_thread")]
async fn removed_person_comes_back_on_the_same_computer() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    let user = borya.user();
    say(&borya, "привет").await;
    eventually("the message", || async { texts(&anya).await.len() == 1 }).await;
    anya.remove(user).await.unwrap();
    // His program does not know: nobody talks to it any more.
    borya.stop().await;
    let borya = at_borya.join(&anya, "Боря").await;
    say(&borya, "снова я").await;
    eventually("the message", || async {
        texts(&anya).await == ["привет", "снова я"]
    })
    .await;
    borya.stop().await;

    // The link of someone who is still in the group stays good.
    let link = anya.invite().await.unwrap();
    let borya = Core::join(at_borya.config(&[&anya]), &link, "Боря");
    let borya = borya.await.unwrap();
    assert_eq!(borya.user(), user);
    assert_eq!(anya.invites().await.unwrap().len(), 1);
}

/// In their own history they are still a member: nobody has told them.
#[tokio::test(flavor = "multi_thread")]
async fn removed_person_can_go_to_another_group() {
    let (at_anya, at_borya, at_vasya) = (Home::new(), Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    borya.stop().await;
    let vasya = Core::create(at_vasya.config(&[]), "Другие", "Вася");
    let vasya = vasya.await.unwrap();
    let link = vasya.invite().await.unwrap();
    let refused = Core::join(at_borya.config(&[&vasya]), &link, "Боря").await;
    assert!(matches!(refused, Err(CoreError::AlreadyInGroup)));

    // Nobody is there to let him in, so he still has the group that he had.
    let nobody = Core::join_instead(at_borya.config(&[]), "aravan://?", "Боря").await;
    assert!(nobody.is_err());
    let cancelled = Ticket::from_link(&link).unwrap().invite;
    vasya.cancel_invite(cancelled).await.unwrap();
    let refused = Core::join_instead(at_borya.config(&[&vasya]), &link, "Боря").await;
    assert!(matches!(refused, Err(CoreError::Join(_))));
    assert!(Core::has_group(&at_borya.config(&[])).await.unwrap());
    let borya = at_borya.open(&[]).await;
    assert_eq!(borya.group_name().await.unwrap(), "Друзья");
    borya.stop().await;

    let link = vasya.invite().await.unwrap();
    let borya = Core::join_instead(at_borya.config(&[&vasya]), &link, "Боря").await;
    assert_eq!(borya.unwrap().group_name().await.unwrap(), "Другие");
    assert!(at_borya.dir.path().join("history-old-1.db").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn removed_person_can_found_a_group() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let config = || at_borya.config(&[]);
    assert!(!Core::has_group(&config()).await.unwrap());
    let anya = at_anya.create().await;
    at_borya.join(&anya, "Боря").await.stop().await;
    let refused = Core::create(config(), "Другие", "Боря").await;
    assert!(matches!(refused, Err(CoreError::AlreadyInGroup)));
    let borya = Core::create_instead(config(), "Другие", "Боря").await;
    assert_eq!(borya.unwrap().group_name().await.unwrap(), "Другие");
}

/// A program that ends in the middle of `work`.
async fn dies_during<F: Future>(work: impl FnOnce() -> F + Send + 'static) {
    let life = move || {
        let program = tokio::runtime::Runtime::new().unwrap();
        let work = async { tokio::time::timeout(Duration::from_millis(700), work()).await };
        assert!(program.block_on(work).is_err(), "it has come to an end");
    };
    tokio::task::spawn_blocking(life).await.unwrap();
}

/// Borya has a group with a message and a file in it.
async fn borya_in_a_group(at_borya: &Home) -> UserId {
    let at_anya = Home::new();
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    say(&borya, "привет").await;
    let user = borya.user();
    borya.stop().await;
    let files = at_borya.dir.path().join("files");
    std::fs::create_dir_all(&files).unwrap();
    std::fs::write(files.join("mark"), "here").unwrap();
    user
}

async fn still_has_it(at_borya: &Home, user: UserId) {
    assert!(Core::has_group(&at_borya.config(&[])).await.unwrap());
    let borya = at_borya.open(&[]).await;
    assert_eq!(borya.group_name().await.unwrap(), "Друзья");
    assert_eq!(borya.user(), user);
    assert_eq!(texts(&borya).await, ["привет"]);
    assert!(borya.phrase().unwrap().is_some());
    borya.stop().await;
    let mark = std::fs::read(at_borya.dir.path().join("files/mark"));
    assert_eq!(mark.unwrap(), b"here");
}

#[tokio::test(flavor = "multi_thread")]
async fn way_to_another_group_may_be_cut_short() {
    let at_borya = Home::new();
    let user = borya_in_a_group(&at_borya).await;
    for _ in 0..2 {
        let config = at_borya.config(&[]);
        dies_during(async || Core::join_instead(config, &dead_link(), "Боря").await).await;
        still_has_it(&at_borya, user).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn impossible_group_does_not_cost_the_old_one() {
    let at_borya = Home::new();
    let user = borya_in_a_group(&at_borya).await;
    let long = "ы".repeat(65);
    for (group, name) in [(&*long, "Боря"), ("Другие", &*long)] {
        let refused = Core::create_instead(at_borya.config(&[]), group, name).await;
        assert!(refused.is_err());
        still_has_it(&at_borya, user).await;
        // The same with a computer that has no group at all.
        let new = Home::new();
        let refused = Core::create(new.config(&[]), group, name).await;
        assert!(refused.is_err());
        assert!(Core::open(new.config(&[])).await.unwrap().is_none());
        new.create().await;
    }
}

/// The system may refuse to keep the keys at any moment.
struct Moody {
    keys: Arc<MemoryKeyStore>,
    /// So many times it still does.
    patience: AtomicU64,
}

impl KeyStore for Moody {
    fn load(&self) -> Result<Option<Vec<u8>>, IdentityError> {
        self.keys.load()
    }

    fn save(&self, record: &[u8]) -> Result<(), IdentityError> {
        if self.patience.load(SeqCst) == 0 {
            return Err(IdentityError::Unavailable("not now".into()));
        }
        self.patience.fetch_sub(1, SeqCst);
        self.keys.save(record)
    }

    fn delete(&self) -> Result<(), IdentityError> {
        self.keys.delete()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_has_come_in_stays_in() {
    let (at_vasya, at_borya) = (Home::new(), Home::new());
    borya_in_a_group(&at_borya).await;
    let vasya = Core::create(at_vasya.config(&[]), "Другие", "Вася");
    let vasya = vasya.await.unwrap();
    let link = vasya.invite().await.unwrap();
    let moody = |patience| Config {
        keys: Arc::new(Moody {
            keys: at_borya.keys.clone(),
            patience: AtomicU64::new(patience),
        }),
        ..at_borya.config(&[&vasya])
    };
    // Not even the first step is possible.
    let refused = Core::join_instead(moody(0), &link, "Боря").await;
    assert!(matches!(refused, Err(CoreError::Identity(_))));
    assert_eq!(vasya.people().await.unwrap().len(), 1);
    // The last step fails, but the friends know the new device already.
    let borya = Core::join_instead(moody(1), &link, "Боря").await.unwrap();
    let (user, words) = (borya.user(), phrase(&borya));
    borya.stop().await;
    assert!(Core::has_group(&at_borya.config(&[])).await.unwrap());
    let borya = at_borya.open(&[&vasya]).await;
    assert_eq!(borya.group_name().await.unwrap(), "Другие");
    assert_eq!((borya.user(), phrase(&borya)), (user, words));
}

/// That puts an end to what may still come from them.
#[tokio::test(flavor = "multi_thread")]
async fn someone_who_has_left_can_be_removed() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    let (user, device) = (borya.user(), borya.node().device());
    borya.leave(&phrase(&borya)).await.unwrap();
    eventually("the news", || async {
        anya.people().await.unwrap().len() == 1
    })
    .await;
    anya.remove(user).await.unwrap();
    anya.revoke(device, None).await.unwrap();
    let nobody = anya.remove(UserId([9; 32])).await;
    assert!(matches!(nobody, Err(e) if is(&e, Reject::NotMember)));
}

#[tokio::test(flavor = "multi_thread")]
async fn removed_person_is_told() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    let mut events = borya.subscribe();
    let user = borya.user();
    anya.remove(user).await.unwrap();
    let told = async {
        while events.recv().await.unwrap() != CoreEvent::NotWelcome(anya.node().device()) {}
    };
    tokio::time::timeout(Duration::from_secs(10), told)
        .await
        .expect("not told");
}

/// Most of the time nobody is there when a program starts.
#[tokio::test(flavor = "multi_thread")]
async fn removed_person_is_told_after_a_silence() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    let (user, anyas) = (borya.user(), anya.node().device());
    borya.stop().await;
    anya.remove(user).await.unwrap();
    let mut config = at_borya.config(&[]);
    config.net.patience = Duration::from_millis(100);
    let borya = Core::open(config).await.unwrap().unwrap();
    let mut events = borya.subscribe();
    // A few dials end in silence.
    tokio::time::sleep(Duration::from_secs(1)).await;
    borya.node().add_addr(anya.node().addr());
    let told = async { while events.recv().await.unwrap() != CoreEvent::NotWelcome(anyas) {} };
    let told = tokio::time::timeout(Duration::from_secs(10), told).await;
    assert!(told.is_ok(), "not told");
    // Once is enough.
    let again = async { while events.recv().await.unwrap() != CoreEvent::NotWelcome(anyas) {} };
    let again = tokio::time::timeout(Duration::from_secs(1), again).await;
    assert!(again.is_err(), "told twice");
}

#[tokio::test(flavor = "multi_thread")]
async fn admin_actions_work() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    let user = borya.user();
    let games = anya.add_channel("игры", ChannelKind::Text).await.unwrap();
    eventually("the channel", || async {
        borya.channels().await.unwrap().len() == 2
    })
    .await;
    let id = borya.send(games, "превет", None).await.unwrap();
    borya.edit(id, "привет").await.unwrap();
    eventually("the edit", || async {
        let messages = anya.messages(games, None, 10).await.unwrap();
        messages.len() == 1 && messages[0].text.as_deref() == Some("привет")
    })
    .await;
    anya.delete(id).await.unwrap();
    eventually("the deletion", || async {
        borya.messages(games, None, 10).await.unwrap()[0]
            .text
            .is_none()
    })
    .await;
    anya.suspend(user, true).await.unwrap();
    eventually("the suspension", || async {
        borya.send(games, "эй", None).await.is_err()
    })
    .await;
    anya.suspend(user, false).await.unwrap();
    anya.set_role(user, Role::Admin).await.unwrap();
    eventually("the role", || async { borya.invite().await.is_ok() }).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn standing_is_known() {
    let (at_anya, at_borya, at_vasya) = (Home::new(), Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    let vasya = at_vasya.join(&anya, "Вася").await;
    let standing = async |core: &Core| core.standing().await.unwrap();
    assert_eq!(standing(&borya).await, Standing::Member);
    eventually("both friends", || async {
        anya.juniors().await.unwrap() == sorted([borya.user(), vasya.user()])
    })
    .await;
    assert!(borya.juniors().await.unwrap().is_empty());

    anya.suspend(borya.user(), true).await.unwrap();
    eventually("the suspension", || async {
        standing(&borya).await == Standing::Suspended
    })
    .await;
    anya.suspend(borya.user(), false).await.unwrap();
    eventually("the end of it", || async {
        standing(&borya).await == Standing::Member
    })
    .await;

    borya.leave(&phrase(&borya)).await.unwrap();
    assert_eq!(standing(&borya).await, Standing::Out);
    let device = vasya.node().device();
    vasya.revoke(device, Some(&phrase(&vasya))).await.unwrap();
    assert_eq!(standing(&vasya).await, Standing::CutOff);
}

fn sorted<const N: usize>(mut people: [UserId; N]) -> [UserId; N] {
    people.sort();
    people
}

#[tokio::test(flavor = "multi_thread")]
async fn anybody_renames_a_channel() {
    let at_borya = Home::new();
    let anya = Home::new().create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    let games = anya.add_channel("ирги", ChannelKind::Text).await.unwrap();
    let names = async |core: &Core| {
        let channels = core.channels().await.unwrap().into_iter();
        channels.map(|channel| channel.name).collect::<Vec<_>>()
    };
    eventually("the channel", || async { names(&borya).await.len() == 2 }).await;
    borya.rename_channel(games, " игры ").await.unwrap();
    eventually("the name", || async {
        names(&anya).await == ["общий", "игры"]
    })
    .await;
    let nameless = anya.rename_channel(games, " ").await;
    assert!(matches!(nameless, Err(CoreError::NoName)));
    let refused = borya.delete_channel(games).await;
    assert!(matches!(refused, Err(e) if is(&e, Reject::NotAllowed)));
}

/// No direct way between the two, like behind the worst home routers.
#[tokio::test(flavor = "multi_thread")]
async fn peers_meet_through_a_relay_only() {
    let (map, url, _server) = iroh::test_utils::run_relay_server().await.unwrap();
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let config = |home: &Home, known: Vec<EndpointAddr>| {
        let mut config = home.config(&[]);
        config.net.network = Network::OnlyRelay(map.clone());
        config.net.known = known;
        config
    };
    let anya = Core::create(config(&at_anya, vec![]), "Друзья", "Аня")
        .await
        .unwrap();
    let link = anya.invite().await.unwrap();
    let id = anya.node().addr().id;
    let known = vec![EndpointAddr::new(id).with_relay_url(url)];
    let borya = Core::join(config(&at_borya, known), &link, "Боря")
        .await
        .unwrap();
    say(&borya, "через ретранслятор").await;
    eventually("the message", || async {
        texts(&anya).await == ["через ретранслятор"]
    })
    .await;
    assert!(!anya.peers().await.unwrap()[0].direct);
}

#[tokio::test(flavor = "multi_thread")]
async fn check_without_a_network_ends() {
    let nobody: RelayUrl = "https://127.0.0.1:1".parse().unwrap();
    let networks = [
        Network::OnlyRelay(RelayMap::from(nobody)),
        // There is nobody to ask, so there is nothing to wait for.
        Network::Local,
    ];
    for (network, patience) in networks.into_iter().zip([1, 60]) {
        let home = Home::new();
        let mut config = home.config(&[]);
        config.net.network = network;
        config.net.patience = Duration::from_secs(patience);
        let anya = Core::create(config, "Друзья", "Аня").await.unwrap();
        let before = std::time::Instant::now();
        let around = anya.surroundings().await;
        assert!(before.elapsed() < Duration::from_secs(3));
        assert_eq!((around.reach, around.address), (Reach::Unknown, None));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn relay_alone_is_not_the_whole_internet() {
    let (map, _, _server) = iroh::test_utils::run_relay_server().await.unwrap();
    let home = Home::new();
    let mut config = home.config(&[]);
    config.net.network = Network::OnlyRelay(map);
    config.net.patience = Duration::from_secs(5);
    let anya = Core::create(config, "Друзья", "Аня").await.unwrap();
    let around = anya.surroundings().await;
    assert_eq!(around.reach, Reach::Blocked);
    assert!(around.relay_ms.is_some());
}

/// A relay that starts at this address again after it was stopped.
async fn relay_at(address: std::net::SocketAddr) -> (Server, RelayMap, RelayUrl) {
    let (_, server_config) = self_signed_tls_certs_and_config();
    let listener = std::net::TcpListener::bind(address).unwrap();
    let cert = CertConfig::Manual { server_config };
    let tls = TlsConfig::from_https_listener(listener, cert).unwrap();
    let url: RelayUrl = format!("https://{}", tls.https_bind_addr).parse().unwrap();
    let mut relay = RelayConfig::new((std::net::Ipv4Addr::LOCALHOST, 0));
    relay.tls = Some(tls);
    relay.relay_urls = Some(RelayUrls::new([url.clone()]).unwrap());
    let mut config = ServerConfig::default();
    config.relay = Some(relay);
    let server = Server::spawn(config).await.unwrap();
    (server, RelayMap::from(url.clone()), url)
}

/// The router was off for so long that the next attempt is an hour away.
#[tokio::test(flavor = "multi_thread")]
async fn friends_meet_as_soon_as_the_internet_is_back() {
    let (server, map, url) = relay_at(([127, 0, 0, 1], 0).into()).await;
    let address = server.https_addr().unwrap();
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let config = |home: &Home, known: Vec<EndpointAddr>| {
        let mut config = home.config(&[]);
        config.net.network = Network::OnlyRelay(map.clone());
        config.net.known = known;
        config.net.patience = Duration::from_millis(500);
        config.net.backoff = [Duration::from_secs(3_600); 5];
        config
    };
    let at_relay = |id| vec![EndpointAddr::new(id).with_relay_url(url.clone())];
    let anya = Core::create(config(&at_anya, vec![]), "Друзья", "Аня");
    let anya = anya.await.unwrap();
    let to_anya = at_relay(anya.node().addr().id);
    let mut patient = config(&at_borya, to_anya.clone());
    patient.net.patience = Duration::from_secs(10);
    let link = anya.invite().await.unwrap();
    let borya = Core::join(patient, &link, "Боря").await.unwrap();
    let to_borya = at_relay(borya.node().addr().id);
    borya.stop().await;
    anya.stop().await;

    server.shutdown().await.unwrap();
    // Turns everyone away at once. Windows alone would let them wait.
    let closed = tokio::net::TcpListener::bind(address).await.unwrap();
    let closed = tokio::spawn(async move { while closed.accept().await.is_ok() {} });
    let anya = Core::open(config(&at_anya, to_borya))
        .await
        .unwrap()
        .unwrap();
    let borya = Core::open(config(&at_borya, to_anya))
        .await
        .unwrap()
        .unwrap();
    // Longer than an attempt takes.
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(anya.peers().await.unwrap().is_empty());

    closed.abort();
    let _ = closed.await;
    let _server = relay_at(address).await;
    // Without a relay at the start, iroh looks for one every 26 seconds.
    within(Duration::from_secs(40), "the meeting", || async {
        !anya.peers().await.unwrap().is_empty() && !borya.peers().await.unwrap().is_empty()
    })
    .await;
}

#[test]
fn default_clock_is_the_real_one() {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let ours = (NetConfig::default().now_ms)();
    assert!((now.as_millis() as u64).abs_diff(ours) < 5_000);
}

/// People say good night and close the program.
#[tokio::test(flavor = "multi_thread")]
async fn last_words_are_delivered() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    let words: Vec<_> = (0..20)
        .map(|n| format!("{n} {}", "м".repeat(7_000)))
        .collect();
    for text in &words {
        say(&borya, text).await;
    }
    borya.stop().await;
    assert_eq!(texts(&anya).await, words);
}

// ---------- things that go wrong half way ----------

fn real() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    now.as_millis() as u64
}

impl Home {
    fn at(&self, known: &[&Core], clock: fn() -> u64) -> Config {
        let mut config = self.config(known);
        config.net.now_ms = clock;
        config
    }

    fn database(&self) -> std::path::PathBuf {
        self.dir.path().join("history.db")
    }
}

/// The program was closed after the history had come, but before the first
/// event of the newcomer.
#[tokio::test(flavor = "multi_thread")]
async fn interrupted_join_can_be_repeated() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let link = anya.invite().await.unwrap();
    let ticket = Ticket::from_link(&link).unwrap();
    let keys = Keys::of_newcomer(ticket.group).unwrap();
    keys.save(&*at_borya.keys).unwrap();
    let borya = keys.identity;
    let user = borya.user();
    let via = Admission::Invite(ticket.pass(user, anya.node().device()));
    let add = Body::MemberAdd { user, via };
    anya.node().write(None, add).await.unwrap();
    let everything = |j: &mut Journal| {
        let missing = VersionVector::default().missing_from(j.have());
        let events = j.load(&j.outgoing(&missing).unwrap()).unwrap();
        (j.group(), events)
    };
    let (group, events) = anya.node().journal(everything).await.unwrap();
    let store = Store::open(&at_borya.database()).unwrap();
    let mut journal = Journal::empty(store, group, borya.device.id()).unwrap();
    journal.receive(events, real()).unwrap();
    drop(journal);

    assert!(Core::open(at_borya.config(&[])).await.unwrap().is_none());
    let borya = Core::join(at_borya.config(&[&anya]), &link, "Боря")
        .await
        .unwrap();
    say(&borya, "привет").await;
    eventually("the message", || async {
        texts(&anya).await == ["привет"]
    })
    .await;
}

/// The program was closed while it was looking for someone online.
#[tokio::test(flavor = "multi_thread")]
async fn interrupted_recovery_can_be_repeated() {
    let (at_anya, new_home) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let (phrase, link) = (phrase(&anya), anya.device_link().await.unwrap());
    let user = UserKey::from_phrase(&phrase).unwrap();
    let group = DeviceLink::from_link(&link).unwrap().group;
    let unfinished = Keys::of_member(&user, group).unwrap();
    unfinished.save(&*new_home.keys).unwrap();
    let config = new_home.config(&[&anya]);
    let again = Core::recover(config, &phrase, &link).await.unwrap();
    assert_eq!(again.user(), anya.user());
    // The person has just typed them.
    assert_eq!(again.phrase().unwrap(), None);
    say(&again, "я").await;
    again.stop().await;

    // A profile that is in use stays what it is.
    let other = UserKey::from_seed([9; 32]).to_phrase();
    let other = Core::recover(new_home.config(&[&anya]), &other, &link).await;
    assert!(matches!(other, Err(CoreError::AlreadyInGroup)));
    assert!(Core::open(new_home.config(&[])).await.unwrap().is_some());
}

/// He has come back on another computer, and then the lost one was found. It
/// does not know that it was revoked.
#[tokio::test(flavor = "multi_thread")]
async fn found_computer_comes_back_with_the_words() {
    let (at_anya, at_borya, elsewhere) = (Home::new(), Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    say(&borya, "привет").await;
    eventually("the message", || async { texts(&anya).await.len() == 1 }).await;
    let (words, lost) = (phrase(&borya), borya.node().device());
    borya.stop().await;
    let link = anya.device_link().await.unwrap();
    let new = Core::recover(elsewhere.config(&[&anya]), &words, &link);
    let second = new.await.unwrap().node().device();

    let found = Core::recover(at_borya.config(&[&anya]), &words, &link);
    let found = found.await.unwrap();
    assert_eq!(texts(&found).await, ["привет"]);
    say(&found, "нашёлся").await;
    eventually("the message", || async { texts(&anya).await.len() == 2 }).await;
    for gone in [lost, second] {
        let is_welcome = move |journal: &mut Journal| journal.is_welcome(&gone);
        assert!(!anya.node().journal(is_welcome).await.unwrap());
    }
}

/// The history of protocol 2 cannot be read, but the old program still can, as
/// long as it has its keys.
#[tokio::test(flavor = "multi_thread")]
async fn profile_of_an_older_version_stays_what_it_is() {
    let (at_anya, home) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let history = rusqlite::Connection::open(home.dir.path().join("history.db")).unwrap();
    history.pragma_update(None, "user_version", 4).unwrap();
    drop(history);
    let old = [&[1][..], &[7; 64]].concat();
    home.keys.save(&old).unwrap();
    let (words, device) = (phrase(&anya), anya.device_link().await.unwrap());
    let invite = anya.invite().await.unwrap();
    let config = || home.config(&[&anya]);
    let attempts = [
        Core::open(config()).await.map(drop),
        Core::create(config(), "Друзья", "Боря").await.map(drop),
        Core::join(config(), &invite, "Боря").await.map(drop),
        Core::recover(config(), &words, &device).await.map(drop),
    ];
    for attempt in attempts {
        let text = attempt.unwrap_err().to_string();
        assert!(text.contains("before protocol 3"), "{text}");
        assert_eq!(home.keys.load().unwrap().unwrap(), old);
    }
    assert_eq!(anya.invites().await.unwrap().len(), 1);
}

/// Nobody is online. The next attempt may be with another link.
#[tokio::test(flavor = "multi_thread")]
async fn failed_recovery_leaves_the_keys_as_they_were() {
    let words = UserKey::from_seed([9; 32]).to_phrase();
    let nobody = vec![DeviceKey::from_seed([8; 32]).id()];
    let link = DeviceLink {
        group: GroupId([1; 32]),
        peers: nobody,
    };
    let home = Home::new();
    let mut keys = vec![None, Some(vec![2; 10])];
    let invited = Keys::of_newcomer(GroupId([3; 32])).unwrap();
    invited.save(&*home.keys).unwrap();
    keys.push(home.keys.load().unwrap());
    for before in keys {
        match &before {
            Some(record) => home.keys.save(record).unwrap(),
            None => home.keys.delete().unwrap(),
        }
        let mut config = home.config(&[]);
        config.net.patience = Duration::from_millis(200);
        let failed = Core::recover(config, &words, &link.to_link()).await;
        assert!(matches!(
            failed,
            Err(CoreError::Join(JoinError::Unreachable))
        ));
        assert_eq!(home.keys.load().unwrap(), before);
    }
}

/// The keys are damaged, and the program says: come back with your 24 words.
#[tokio::test(flavor = "multi_thread")]
async fn words_help_when_the_keys_are_damaged() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    let (user, words) = (borya.user(), phrase(&borya));
    borya.stop().await;
    at_borya.keys.save(&[2; 10]).unwrap();
    let damaged = Core::open(at_borya.config(&[])).await;
    assert!(matches!(
        damaged,
        Err(CoreError::Identity(IdentityError::Damaged))
    ));
    let link = anya.device_link().await.unwrap();
    let borya = Core::recover(at_borya.config(&[&anya]), &words, &link);
    assert_eq!(borya.await.unwrap().user(), user);
}

static ANYA_AHEAD_MS: AtomicU64 = AtomicU64::new(10 * 60_000);

/// The clock of the admin was 10 minutes fast. Everything she wrote then is
/// ahead of the real time, and so is the admission of the newcomer.
#[tokio::test(flavor = "multi_thread")]
async fn newcomer_joins_although_the_clock_of_the_admin_was_wrong() {
    let anyas_clock = || real() + ANYA_AHEAD_MS.load(SeqCst);
    let (at_anya, at_borya, at_vasya) = (Home::new(), Home::new(), Home::new());
    let config = at_anya.at(&[], anyas_clock);
    let anya = Core::create(config, "Друзья", "Аня").await.unwrap();
    let link = anya.invite().await.unwrap();
    let first = Core::join(at_borya.config(&[&anya]), &link, "Боря").await;
    let told = matches!(first, Err(CoreError::Join(JoinError::WrongClock { .. })));
    assert!(told, "{:?}", first.err());

    ANYA_AHEAD_MS.store(0, SeqCst);
    let borya = Core::join(at_borya.config(&[&anya]), &link, "Боря")
        .await
        .unwrap();
    say(&borya, "ура").await;
    eventually("the message", || async { texts(&anya).await == ["ура"] }).await;
    let vasya = at_vasya.join(&anya, "Вася").await;
    say(&vasya, "и я").await;
    eventually("the message", || async {
        texts(&borya).await == ["ура", "и я"]
    })
    .await;
}

/// Nobody is a minute away from the one who lets the newcomer in, but the
/// newcomer is more than a minute behind someone else.
#[tokio::test(flavor = "multi_thread")]
async fn newcomer_joins_when_all_clocks_differ_a_little() {
    let (at_anya, at_borya, at_vasya) = (Home::new(), Home::new(), Home::new());
    let anya = at_anya.create().await;
    let link = anya.invite().await.unwrap();
    let fast = at_borya.at(&[&anya], || real() + 55_000);
    let borya = Core::join(fast, &link, "Боря").await.unwrap();
    say(&borya, "привет").await;
    eventually("the message", || async { texts(&anya).await.len() == 1 }).await;
    let link = anya.invite().await.unwrap();
    let slow = at_vasya.at(&[&anya], || real() - 20_000);
    let vasya = Core::join(slow, &link, "Вася").await.unwrap();
    say(&vasya, "я тут").await;
    eventually("the message", || async { texts(&anya).await.len() == 2 }).await;
}

/// The keys are gone from the key store, but the history is still there.
#[tokio::test(flavor = "multi_thread")]
async fn history_outlives_lost_keys() {
    let (at_borya, mut at_anya) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    say(&anya, "единственная копия").await;
    let phrase = phrase(&anya);
    anya.stop().await;
    let old_keys = std::mem::take(&mut at_anya.keys);

    let lost = Core::open(at_anya.config(&[])).await;
    assert!(matches!(lost, Err(CoreError::KeysLost)));
    let joined = Core::join(at_anya.config(&[]), &dead_link(), "Аня").await;
    assert!(joined.is_err());
    at_anya.keys = old_keys.clone();
    let anya = at_anya.open(&[]).await;
    assert_eq!(texts(&anya).await, ["единственная копия"]);
    anya.stop().await;

    // The phrase brings the person back to the same history.
    at_anya.keys = Arc::default();
    let link = borya.device_link().await.unwrap();
    let anya = Core::recover(at_anya.config(&[&borya]), &phrase, &link)
        .await
        .unwrap();
    assert_eq!(texts(&anya).await, ["единственная копия"]);
}

/// Borya leaves the group and founds another one in the same folder.
#[tokio::test(flavor = "multi_thread")]
async fn old_history_is_set_aside_and_not_deleted() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    say(&borya, "на память").await;
    borya.leave(&phrase(&borya)).await.unwrap();
    borya.stop().await;
    let new = Core::create(at_borya.config(&[]), "Другая", "Боря")
        .await
        .unwrap();
    assert!(texts(&new).await.is_empty());
    new.stop().await;
    let files = std::fs::read_dir(at_borya.dir.path()).unwrap();
    let old: Vec<_> = files
        .map(|file| file.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "db"))
        .filter(|path| *path != at_borya.database())
        .collect();
    assert_eq!(old.len(), 1);
    let mut found = false;
    let store = Store::open(&old[0]).unwrap();
    store
        .for_each(|event, _| {
            let body = event.body();
            found |= matches!(body, Ok(Body::MessageCreate { text, .. }) if text == "на память");
        })
        .unwrap();
    assert!(found, "the old messages are gone");
}

#[tokio::test(flavor = "multi_thread")]
async fn read_mark_survives_a_restart() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    say(&anya, "давно").await;
    let borya = at_borya.join(&anya, "Боря").await;
    assert_eq!(anya.group_name().await.unwrap(), "Друзья");
    assert_eq!(borya.group_name().await.unwrap(), "Друзья");
    let channel = channel(&borya).await;
    let unread = async |core: &Core| {
        let unread = core.unread().await.unwrap();
        unread.get(&channel).copied().unwrap_or_default().messages
    };
    assert_eq!(
        unread(&borya).await,
        0,
        "what was here before us is not news"
    );

    say(&anya, "раз").await;
    eventually("the message arrives", || async {
        unread(&borya).await == 1
    })
    .await;
    assert_eq!(unread(&anya).await, 0, "our own message is not news");
    borya.mark_read(channel).await.unwrap();
    assert_eq!(unread(&borya).await, 0);
    borya.stop().await;
    let borya = at_borya.open(&[]).await;
    assert_eq!(unread(&borya).await, 0);
    let last = messages(&borya).await.pop().unwrap();
    let found = borya.message(last.id).await.unwrap();
    assert_eq!(found, Some((channel, last)));
}

/// The next notice about a message, if there is one soon.
async fn notice(events: &mut Receiver<CoreEvent>) -> Option<Notice> {
    let next = async {
        loop {
            if let CoreEvent::Notice(notice) = events.recv().await.unwrap() {
                return *notice;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(1), next)
        .await
        .ok()
}

#[tokio::test(flavor = "multi_thread")]
async fn notices_tell_who_is_called() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    let channel = channel(&anya).await;
    let mut events = borya.subscribe();
    // Anya has to learn the name before she can call it.
    eventually("the name", async || {
        let people = anya.people().await.unwrap();
        people.iter().any(|person| person.name == "Боря")
    })
    .await;

    say(&anya, "всем привет").await;
    let first = notice(&mut events).await.unwrap();
    assert_eq!(first.message.text.as_deref(), Some("всем привет"));
    assert!(!first.mentions_me);
    anya.edit(first.message.id, "всем приветы").await.unwrap();
    assert_eq!(notice(&mut events).await, None, "a correction is not news");

    borya.mute(channel, true).await.unwrap();
    assert!(borya.channels().await.unwrap()[0].muted);
    let own = borya.send(channel, "сам пишу", None).await.unwrap();
    eventually("the question", async || {
        anya.message(own).await.unwrap().is_some()
    })
    .await;
    say(&anya, "шум").await;
    anya.send(channel, "@Боря, ау", None).await.unwrap();
    let called = notice(&mut events).await.unwrap();
    assert_eq!(called.message.text.as_deref(), Some("@Боря, ау"));
    assert!(called.mentions_me);
    anya.send(channel, "отвечаю", Some(own)).await.unwrap();
    let answer = notice(&mut events).await.unwrap();
    assert_eq!(answer.message.mentions, [borya.user()]);
    let unread = borya.unread().await.unwrap()[&channel];
    assert_eq!((unread.messages, unread.mentions), (4, 2));

    let id = called.message.id;
    borya.react(id, "👀", true).await.unwrap();
    eventually("the reaction", async || {
        let (_, message) = anya.message(id).await.unwrap().unwrap();
        message.reactions.iter().any(|r| r.by == [borya.user()])
    })
    .await;
    borya.react(id, "👀", false).await.unwrap();

    let found = borya.search("ау бор", None, None, 10).await.unwrap();
    assert_eq!(found, [(channel, called.message)]);
}

async fn avatar(core: &Core, name: &str) -> Option<Vec<u8>> {
    let people = core.people().await.unwrap();
    let person = people.into_iter().find(|person| person.name == name)?;
    core.picture(person.avatar?).await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn avatar_reaches_everyone_and_survives_its_owner_leaving() {
    let (at_borya, at_vasya) = (Home::new(), Home::new());
    let anya = Home::new().create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    let picture = vec![7; MAX_AVATAR_BYTES];
    borya.set_avatar(Some(picture.clone())).await.unwrap();
    assert_eq!(avatar(&borya, "Боря").await, Some(picture.clone()));
    eventually("the avatar", || async {
        avatar(&anya, "Боря").await.as_ref() == Some(&picture)
    })
    .await;
    borya.stop().await;

    // Vasya has never met Borya and gets the picture from Anya.
    let vasya = at_vasya.join(&anya, "Вася").await;
    eventually("the avatar of someone offline", || async {
        avatar(&vasya, "Боря").await.as_ref() == Some(&picture)
    })
    .await;
    vasya.stop().await;
    let vasya = at_vasya.open(&[]).await;
    assert_eq!(avatar(&vasya, "Боря").await, Some(picture));
}

#[tokio::test(flavor = "multi_thread")]
async fn look_reaches_friends_and_is_written_once() {
    let at_borya = Home::new();
    let anya = Home::new().create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    let look = Look {
        frame: 2,
        colours: [[255, 0, 0], [0, 0, 255]],
        shines: true,
        entrance: 5,
        status: "в пути".into(),
    };
    let mut news = anya.subscribe();
    borya.set_look(look.clone()).await.unwrap();
    while !matches!(news.recv().await, Ok(CoreEvent::GroupChanged)) {}
    eventually("the look", || async {
        let people = anya.people().await.unwrap();
        let borya = people.iter().find(|person| person.name == "Боря");
        borya.unwrap().look.as_ref() == Some(&look)
    })
    .await;

    let mut own = borya.subscribe();
    borya.set_look(look.clone()).await.unwrap();
    assert!(own.try_recv().is_err(), "nothing has changed");
    let long = Look {
        status: "я".repeat(41),
        ..look
    };
    assert!(borya.set_look(long).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn new_name_keeps_the_picture() {
    let at_borya = Home::new();
    let anya = Home::new().create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    borya.set_avatar(Some(b"face".to_vec())).await.unwrap();
    borya.set_name(" Борис ").await.unwrap();
    eventually("the name and the picture", || async {
        avatar(&anya, "Борис").await == Some(b"face".to_vec())
    })
    .await;

    let mut own = borya.subscribe();
    borya.set_name("Борис").await.unwrap();
    assert!(own.try_recv().is_err(), "nothing has changed");
    assert!(matches!(borya.set_name("  ").await, Err(CoreError::NoName)));
}

#[tokio::test(flavor = "multi_thread")]
async fn avatar_can_be_replaced_and_taken_back() {
    let home = Home::new();
    let anya = home.create().await;
    let large = vec![0; MAX_AVATAR_BYTES + 1];
    let refused = anya.set_avatar(Some(large)).await;
    assert!(matches!(refused, Err(CoreError::PictureTooLarge)));
    let first = BlobHash::of(b"first");
    anya.set_avatar(Some(b"first".to_vec())).await.unwrap();
    anya.set_avatar(Some(b"second".to_vec())).await.unwrap();
    assert_eq!(avatar(&anya, "Аня").await, Some(b"second".to_vec()));
    anya.stop().await;
    let anya = home.open(&[]).await;
    assert_eq!(anya.picture(first).await.unwrap(), None, "it is not needed");
    assert_eq!(avatar(&anya, "Аня").await, Some(b"second".to_vec()));
    anya.set_avatar(None).await.unwrap();
    assert_eq!(anya.people().await.unwrap()[0].avatar, None);
    assert_eq!(anya.people().await.unwrap()[0].name, "Аня");
}

/// Someone may type them into the wrong field.
#[tokio::test(flavor = "multi_thread")]
async fn the_24_words_are_never_sent() {
    let home = Home::new();
    let anya = home.create().await;
    let words = phrase(&anya);
    let channel = anya.channels().await.unwrap()[0].id;
    let sent = anya.send(channel, "привет", None).await.unwrap();
    let refused = [
        anya.send(channel, &words, None).await.map(drop),
        anya.send_files(channel, &words, None, vec![])
            .await
            .map(drop),
        anya.edit(sent, &words).await,
    ];
    for refused in refused {
        assert!(matches!(refused, Err(CoreError::PhraseInText)));
    }
    assert_eq!(texts(&anya).await, ["привет"]);
}
