//! The core the way the interface uses it.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aravan_core::identity::MemoryKeyStore;
use aravan_core::net::{JoinError, NetConfig, Network};
use aravan_core::view::Message;
use aravan_core::{Config, Core, CoreError, CoreEvent};
use aravan_protocol::{ChannelId, DeviceLink, JoinRefusal, Role, Ticket};
use iroh::EndpointAddr;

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

async fn eventually<F: Future<Output = bool>>(what: &str, mut check: impl FnMut() -> F) {
    for _ in 0..1_000 {
        if check().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("did not happen: {what}");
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
    let mut peers = ticket.invite.invite.peers;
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
    assert!(matches!(borya.invite().await, Err(CoreError::NotAdmin)));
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
async fn person_comes_back_with_the_phrase() {
    let (at_anya, at_borya, new_home) = (Home::new(), Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    say(&borya, "запомните меня").await;
    eventually("the message", || async { texts(&anya).await.len() == 1 }).await;
    let phrase = borya.phrase();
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

#[tokio::test(flavor = "multi_thread")]
async fn admin_actions_work() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    let user = borya.user();
    let games = anya.add_channel("игры").await.unwrap();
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

#[test]
fn default_clock_is_the_real_one() {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let ours = (NetConfig::default().now_ms)();
    assert!((now.as_millis() as u64).abs_diff(ours) < 5_000);
}
