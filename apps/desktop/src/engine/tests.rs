use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use aravan_core::identity::MemoryKeyStore;
use aravan_core::net::{NetConfig, Network};
use aravan_core::screen::Screens;
use aravan_core::sound::{NoSound, Sound};
use aravan_core::speech::Deafness;
use aravan_protocol::{ChannelKind, ChannelLook, EventId, Look, OrderKey, Role};
use aravan_ui::link::{File, Group, Message, Person, Question};
use aravan_ui::look::{Set, Sheet, Taste};
use tokio::time::timeout;

use crate::fingers::Fingers;
use crate::firewall::Passed;
use crate::taste;

use super::*;

mod album;
mod attention;
#[path = "../../../../crates/media/tests/common/board.rs"]
#[allow(dead_code, reason = "we need only a part of it")]
mod board;
mod files;
mod household;
mod links;
mod screen;
mod talk;
mod versions;
mod voice;

/// Only for what never comes: a busy computer with a slow disk may need many
/// seconds to write down a few hundred messages.
const PATIENCE: Duration = Duration::from_secs(60);

struct Home {
    dir: tempfile::TempDir,
    keys: Arc<MemoryKeyStore>,
    diary: Diary,
}

impl Home {
    fn new() -> Home {
        Home {
            dir: tempfile::tempdir().unwrap(),
            keys: Arc::default(),
            diary: Diary::default(),
        }
    }

    fn downloads(&self) -> std::path::PathBuf {
        self.dir.path().join("загрузки")
    }

    fn config(&self, known: &[&Core]) -> Config {
        Config {
            data_dir: self.dir.path().into(),
            keys: self.keys.clone(),
            sound: Arc::new(NoSound),
            speech: Arc::new(Deafness),
            screens: Screens::none(),
            computer: "Windows".into(),
            net: NetConfig {
                network: Network::Local,
                known: known.iter().map(|core| core.node().addr()).collect(),
                backoff: [20, 40, 80, 160, 320].map(Duration::from_millis),
                ..NetConfig::default()
            },
        }
    }
}

/// Presses keys that are not there.
#[derive(Default)]
struct Hand {
    keys: Mutex<HashSet<u8>>,
    /// Like on a system that does not tell about keys.
    is_hidden: bool,
    idle: Mutex<Option<Duration>>,
}

impl Fingers for Hand {
    fn can_look(&self) -> bool {
        !self.is_hidden
    }

    fn is_down(&self, key: u8) -> bool {
        self.keys.lock().unwrap().contains(&key)
    }

    fn idle(&self) -> Option<Duration> {
        *self.idle.lock().unwrap()
    }
}

impl Hand {
    fn press(&self, key: u8) {
        self.keys.lock().unwrap().insert(key);
    }

    fn release(&self, key: u8) {
        self.keys.lock().unwrap().remove(&key);
    }

    fn rest(&self, minutes: Option<u64>) {
        *self.idle.lock().unwrap() = minutes.map(|n| Duration::from_secs(n * 60));
    }
}

/// Stands in for the firewall of the system.
#[derive(Default)]
struct Wall {
    is_shut: AtomicBool,
    /// What comes of asking, one after another.
    answers: Mutex<Vec<Passed>>,
}

impl Firewall for Wall {
    fn is_shut(&self) -> bool {
        self.is_shut.load(Ordering::SeqCst)
    }

    fn pass(&self) -> Passed {
        let passed = self.answers.lock().unwrap().remove(0);
        if passed == Passed::Yes {
            self.is_shut.store(false, Ordering::SeqCst);
        }
        passed
    }
}

struct Program {
    engine: Engine,
    notices: UnboundedReceiver<Notice>,
    errands: UnboundedReceiver<Errand>,
    on_air: watch::Receiver<Air>,
}

fn start(home: &Home, known: &[&Core]) -> Program {
    start_with(home.config(known), home, Arc::new(Hand::default()))
}

fn start_from(home: &Home, versions: Option<Source>) -> Program {
    launch(home.config(&[]), home, computer(home), versions)
}

fn computer(home: &Home) -> Computer {
    Computer {
        autostart: Autostart::none(),
        fingers: Arc::new(Hand::default()),
        firewall: Arc::new(Wall::default()),
        downloads: home.downloads(),
    }
}

fn start_with(config: Config, home: &Home, hand: Arc<Hand>) -> Program {
    let computer = Computer {
        fingers: hand,
        ..computer(home)
    };
    launch(config, home, computer, None)
}

fn launch(config: Config, home: &Home, computer: Computer, versions: Option<Source>) -> Program {
    let (notice, notices) = mpsc::unbounded_channel();
    let (errand, errands) = mpsc::unbounded_channel();
    let air = watch::Sender::default();
    let on_air = air.subscribe();
    let reports = Reports {
        notices: notice,
        errands: errand,
        air,
    };
    let engine = Engine::start(config, computer, home.diary.clone(), versions, reports);
    Program {
        engine: engine.unwrap(),
        notices,
        errands,
        on_air,
    }
}

async fn notice(program: &mut Program) -> Notice {
    let next = timeout(PATIENCE, program.notices.recv());
    next.await.expect("the notice did not come").unwrap()
}

/// Waits for the update that `pick` is looking for, skips the others.
async fn hear<T>(link: &mut Link, mut pick: impl FnMut(Update) -> Option<T>) -> T {
    let search = async {
        loop {
            let update = link.updates.recv().await.expect("the engine has hung up");
            if let Some(found) = pick(update) {
                return found;
            }
        }
    };
    let found = timeout(PATIENCE, search).await;
    found.expect("the update did not come")
}

async fn group(link: &mut Link) -> Group {
    hear(link, |update| match update {
        Update::Group(group) => Some(group),
        _ => None,
    })
    .await
}

async fn page(link: &mut Link) -> (Vec<Message>, bool) {
    hear(link, |update| match update {
        Update::Page {
            messages, whole, ..
        } => Some((messages, whole)),
        _ => None,
    })
    .await
}

async fn message(link: &mut Link) -> Message {
    hear(link, |update| match update {
        Update::Message { message, .. } => Some(message),
        _ => None,
    })
    .await
}

async fn unread(link: &mut Link) -> usize {
    hear(link, |update| match update {
        Update::Unread(unread) => Some(unread.into_values().map(|unread| unread.messages).sum()),
        _ => None,
    })
    .await
}

fn order(link: &Link, command: Command) {
    assert!(link.commands.send(command).is_ok());
}

fn new_channel(name: &str, for_voice: bool) -> Command {
    Command::AddChannel {
        name: name.into(),
        for_voice,
        look: ChannelLook::default(),
    }
}

fn send(link: &Link, channel: ChannelId, text: &str) {
    order(
        link,
        Command::Send {
            draft: 1,
            channel,
            text: text.into(),
            reply_to: None,
            files: vec![],
        },
    );
}

fn create(link: &Link) {
    let (group, name) = ("Наши".into(), "Аня".into());
    order(link, Command::Create { group, name });
}

/// Borya has a group and Anya's program has joined it.
async fn two_friends(anya: &Home) -> (Program, Link, Core, ChannelId) {
    friends_with(anya, Gear::default()).await
}

/// What the computers of both friends have.
struct Gear {
    sound: Arc<dyn Sound>,
    screens: Screens,
    /// Only Anya has one.
    hand: Arc<Hand>,
    /// How many pictures her monitor shows. Her window says it at once, when
    /// there is no group yet.
    monitor: Option<u32>,
}

impl Default for Gear {
    fn default() -> Gear {
        Gear {
            sound: Arc::new(NoSound),
            screens: Screens::none(),
            hand: Arc::default(),
            monitor: None,
        }
    }
}

async fn friends_with(anya: &Home, gear: Gear) -> (Program, Link, Core, ChannelId) {
    let home = Home::new();
    let with_gear = |config| Config {
        sound: gear.sound.clone(),
        screens: gear.screens.clone(),
        ..config
    };
    let borya = Core::create(with_gear(home.config(&[])), "Наши", "Боря")
        .await
        .unwrap();
    // The folder has to live as long as the test.
    std::mem::forget(home);
    let config = with_gear(anya.config(&[&borya]));
    let program = start_with(config, anya, gear.hand);
    let mut link = program.engine.attach();
    order(&link, Command::Monitor(gear.monitor));
    let (invite, name) = (borya.invite().await.unwrap(), "Аня".into());
    order(&link, Command::Join { link: invite, name });
    let group = group(&mut link).await;
    assert_eq!(group.name, "Наши");
    (program, link, borya, group.channels[0].id)
}

#[tokio::test(flavor = "multi_thread")]
async fn new_window_is_told_there_is_no_group() {
    let home = Home::new();
    let program = start(&home, &[]);
    let mut link = program.engine.attach();
    let trouble = hear(&mut link, |update| match update {
        Update::Outside { trouble, .. } => Some(trouble),
        _ => None,
    });
    assert_eq!(trouble.await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_the_window_keeps_the_last_change() {
    let home = Home::new();
    let program = start(&home, &[]);
    let link = program.engine.attach();
    let dense = |glass| Taste {
        glass,
        ..Taste::default()
    };
    order(&link, Command::Taste(dense(72)));
    order(&link, Command::Taste(dense(90)));
    drop(link);
    program.engine.stop();
    assert_eq!(taste::read(home.dir.path()), dense(90));
}

/// The program may stay for days, or the light may go out in a minute.
#[tokio::test(flavor = "multi_thread")]
async fn taste_is_written_while_the_program_works() {
    let home = Home::new();
    let program = start(&home, &[]);
    let link = program.engine.attach();
    let light = Taste {
        sheet: Sheet::Light,
        ..Taste::default()
    };
    order(&link, Command::Taste(light.clone()));
    let written = async {
        while taste::read(home.dir.path()) != light {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    timeout(PATIENCE, written).await.unwrap();
    program.engine.stop();
}

#[tokio::test(flavor = "multi_thread")]
async fn own_sets_survive_a_restart() {
    let home = Home::new();
    let sets = |update| match update {
        Update::Sets(sets) => Some(sets),
        _ => None,
    };
    let program = start(&home, &[]);
    let mut link = program.engine.attach();
    assert_eq!(hear(&mut link, sets).await, []);
    let evening = Set::named("Вечер", Taste::default()).unwrap();
    order(&link, Command::Sets(vec![evening.clone()]));
    program.engine.stop();
    let mut link = start(&home, &[]).engine.attach();
    assert_eq!(hear(&mut link, sets).await, [evening]);
}

#[tokio::test(flavor = "multi_thread")]
async fn picture_survives_a_restart() {
    let home = Home::new();
    let picture = |update| match update {
        Update::Picture(picture) => Some(picture.to_vec()),
        _ => None,
    };
    for number in [1, 2] {
        let program = start(&home, &[]);
        let mut link = program.engine.attach();
        order(&link, Command::Picture(vec![number; 1000]));
        // The one before it may come first.
        let new = |update| picture(update).filter(|picture| picture[0] == number);
        assert_eq!(hear(&mut link, new).await, [number; 1000]);
        // It is not kept in memory, so another window reads it anew.
        let mut link = program.engine.attach();
        assert_eq!(hear(&mut link, picture).await, [number; 1000]);
        program.engine.stop();
        let program = start(&home, &[]);
        let mut link = program.engine.attach();
        assert_eq!(hear(&mut link, picture).await, [number; 1000]);
        drop(link);
        program.engine.stop();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn created_group_opens_and_is_there_after_a_restart() {
    let home = Home::new();
    let program = start(&home, &[]);
    let mut link = program.engine.attach();
    create(&link);
    assert_eq!(words(&mut link).await.unwrap().split(' ').count(), 24);
    let created = group(&mut link).await;
    assert_eq!(created.name, "Наши");
    assert_eq!(created.channels[0].name, "общий");
    let me = &created.people[0];
    assert!(me.id == created.me && me.name == "Аня" && me.is_admin() && me.online);
    let channel = created.channels[0].id;
    send(&link, channel, "привет");
    assert_eq!(message(&mut link).await.text.unwrap(), "привет");
    program.engine.stop();

    let program = start(&home, &[]);
    let mut link = program.engine.attach();
    assert!(group(&mut link).await == created);
    order(&link, Command::Load { channel, count: 0 });
    let (messages, whole) = page(&mut link).await;
    assert_eq!(messages[0].text.as_deref(), Some("привет"));
    assert!(whole);
}

/// The words if they come before the group.
async fn words(link: &mut Link) -> Option<String> {
    hear(link, |update| match update {
        Update::Words(words) => Some(Some(words)),
        Update::Group(_) => Some(None),
        _ => None,
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn words_are_shown_at_every_start_until_they_are_written_down() {
    let home = Home::new();
    let program = start(&home, &[]);
    let mut link = program.engine.attach();
    create(&link);
    let first = words(&mut link).await.unwrap();
    // Closed without an answer.
    let mut link = program.engine.attach();
    assert_eq!(words(&mut link).await.as_ref(), Some(&first));
    order(&link, Command::WordsSeen { written: false });
    let mut link = program.engine.attach();
    assert_eq!(words(&mut link).await, None, "asked to wait");
    program.engine.stop();

    let program = start(&home, &[]);
    let mut link = program.engine.attach();
    assert_eq!(words(&mut link).await, Some(first));
    order(&link, Command::WordsSeen { written: true });
    let mut link = program.engine.attach();
    assert_eq!(words(&mut link).await, None);
    program.engine.stop();
    let program = start(&home, &[]);
    let mut link = program.engine.attach();
    assert_eq!(words(&mut link).await, None, "still on the computer");
    program.engine.stop();
}

#[tokio::test(flavor = "multi_thread")]
async fn friends_message_reaches_the_window_and_the_notices() {
    let home = Home::new();
    let (mut program, mut link, borya, channel) = two_friends(&home).await;
    borya.send(channel, "ты тут?", None).await.unwrap();
    assert_eq!(message(&mut link).await.text.unwrap(), "ты тут?");
    assert_eq!(unread(&mut link).await, 1);
    let news = notice(&mut program).await;
    assert_eq!((&*news.author, &*news.text), ("Боря", "ты тут?"));
    assert_eq!((&*news.channel_name, news.count), ("общий", 1));

    // She looks at the channel now, so nothing is news.
    order(&link, Command::Look(Some(channel)));
    assert_eq!(unread(&mut link).await, 0);
    borya.send(channel, "вижу", None).await.unwrap();
    assert_eq!(message(&mut link).await.text.unwrap(), "вижу");
    order(&link, Command::Look(None));
    borya.send(channel, "ушла?", None).await.unwrap();
    assert_eq!(message(&mut link).await.text.unwrap(), "ушла?");
    assert_eq!(notice(&mut program).await.text, "ушла?");
}

/// The history on the disk is always a bit ahead of what the window has
/// heard about.
#[tokio::test(flavor = "multi_thread")]
async fn every_message_of_a_quick_friend_is_told_about() {
    let home = Home::new();
    let (mut program, _link, borya, channel) = two_friends(&home).await;
    for n in 1..=100 {
        borya.send(channel, &n.to_string(), None).await.unwrap();
    }
    let mut told = 0;
    while told < 100 {
        let news = notice(&mut program).await;
        told += news.count;
        assert_eq!(news.text, told.to_string());
    }
    assert_eq!(told, 100);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_comes_after_she_has_looked_away_is_news() {
    let home = Home::new();
    let (mut program, mut link, borya, channel) = two_friends(&home).await;
    for n in 0..30 {
        order(&link, Command::Look(Some(channel)));
        for _ in 0..10 {
            borya.send(channel, "вижу", None).await.unwrap();
        }
        message(&mut link).await;
        order(&link, Command::Look(None));
        let last = format!("ушла? {n}");
        for text in ["эй", "ты тут?", &last] {
            borya.send(channel, text, None).await.unwrap();
        }
        let mut told = 0;
        loop {
            let news = notice(&mut program).await;
            told += news.count;
            if news.text == last {
                break;
            }
        }
        // The new window hears how many messages are unread now.
        link = program.engine.attach();
        assert_eq!(unread(&mut link).await, told);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn edited_and_own_messages_are_not_news() {
    let home = Home::new();
    let (mut program, mut link, borya, channel) = two_friends(&home).await;
    let id = borya.send(channel, "превет", None).await.unwrap();
    assert_eq!(notice(&mut program).await.text, "превет");
    borya.edit(id, "привет").await.unwrap();
    send(&link, channel, "и тебе");
    while message(&mut link).await.text.as_deref() != Some("и тебе") {}
    borya.send(channel, "конец", None).await.unwrap();
    assert_eq!(notice(&mut program).await.text, "конец");
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_the_window_does_not_lose_a_message() {
    let home = Home::new();
    let program = start(&home, &[]);
    let mut link = program.engine.attach();
    create(&link);
    let channel = group(&mut link).await.channels[0].id;
    for n in 0..20 {
        send(&link, channel, &n.to_string());
    }
    drop(link);
    let mut link = program.engine.attach();
    order(&link, Command::Load { channel, count: 0 });
    assert_eq!(page(&mut link).await.0.len(), 20);
    send(&link, channel, "последнее");
    drop(link);
    program.engine.stop();
    let program = start(&home, &[]);
    let mut link = program.engine.attach();
    order(&link, Command::Load { channel, count: 0 });
    let last = page(&mut link).await.0.pop().unwrap();
    assert_eq!(last.text.unwrap(), "последнее");
}

#[tokio::test(flavor = "multi_thread")]
async fn older_messages_come_by_page() {
    let home = Home::new();
    let program = start(&home, &[]);
    let mut link = program.engine.attach();
    create(&link);
    let channel = group(&mut link).await.channels[0].id;
    for n in 0..250 {
        send(&link, channel, &n.to_string());
    }
    order(&link, Command::Load { channel, count: 0 });
    let (mut all, mut whole) = page(&mut link).await;
    let mut pages = 1;
    while !whole {
        let before = all[0].order();
        order(&link, Command::Older { channel, before });
        let (mut older, last) = page(&mut link).await;
        older.append(&mut all);
        (all, whole, pages) = (older, last, pages + 1);
    }
    let texts: Vec<_> = all.into_iter().filter_map(|m| m.text).collect();
    assert_eq!(texts, (0..250).map(|n| n.to_string()).collect::<Vec<_>>());
    assert_eq!(pages, 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn failures_are_explained() {
    let home = Home::new();
    let program = start(&home, &[]);
    let mut link = program.engine.attach();
    let (bad, name) = ("aravan://join/???".into(), "Аня".into());
    order(&link, Command::Join { link: bad, name });
    let trouble = hear(&mut link, |update| match update {
        Update::Outside { trouble, .. } => trouble,
        _ => None,
    });
    assert!(trouble.await.contains("Ссылка"));
    // A second try is possible.
    create(&link);
    let channel = group(&mut link).await.channels[0].id;
    send(&link, channel, &"я".repeat(20_000));
    let failed = hear(&mut link, |update| match update {
        Update::Failed { draft, text } => Some((draft, text)),
        _ => None,
    });
    let (draft, text) = failed.await;
    assert_eq!(draft, Some(1));
    assert!(text.contains("длинн"), "{text}");

    // The same folder cannot be used twice.
    let second = start(&home, &[]);
    let mut link = second.engine.attach();
    let why = hear(&mut link, |update| match update {
        Update::Broken(why) => Some(why),
        _ => None,
    });
    assert!(why.await.contains("уже запущен"));
}

/// The window already shows the person as they wanted to be.
#[tokio::test(flavor = "multi_thread")]
async fn refused_profile_is_told_as_such() {
    let home = Home::new();
    let program = start(&home, &[]);
    let mut link = program.engine.attach();
    create(&link);
    group(&mut link).await;
    order(&link, Command::SetName(" ".into()));
    order(&link, Command::Avatar(Some(vec![0; 1 << 20])));
    for reason in ["пуст", "больш"] {
        let why = hear(&mut link, |update| match update {
            Update::ProfileFailed(why) => Some(why),
            Update::Failed { text, .. } => panic!("{text}"),
            _ => None,
        });
        let why = why.await;
        assert!(why.contains(reason), "{why}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn replies_quote_and_avatars_arrive() {
    let home = Home::new();
    let (_program, mut link, borya, channel) = two_friends(&home).await;
    let id = borya.send(channel, "во сколько?", None).await.unwrap();
    borya.send(channel, "ау", Some(id)).await.unwrap();
    let reply = loop {
        if let Some(reply) = message(&mut link).await.reply {
            break reply;
        }
    };
    assert_eq!(reply.text.as_deref(), Some("во сколько?"));
    assert!(reply.author == Some(borya.user()));

    borya.set_avatar(Some(b"picture".to_vec())).await.unwrap();
    loop {
        let group = group(&mut link).await;
        let mut people = group.people.into_iter();
        let borya = people.find(|person| person.name == "Боря").unwrap();
        if let Some(avatar) = borya.avatar {
            assert_eq!(&*avatar.data, b"picture");
            break;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn looks_go_both_ways() {
    let home = Home::new();
    let (_program, mut link, borya, _) = two_friends(&home).await;
    let look = |frame| Look {
        frame,
        ..Look::default()
    };
    order(&link, Command::Wear(look(4)));
    borya.set_look(look(5)).await.unwrap();
    loop {
        let group = group(&mut link).await;
        let look_of = |mine: bool| {
            let mut people = group.people.iter();
            let person = people.find(|person| (person.id == group.me) == mine);
            person.and_then(|person| person.look.clone())
        };
        if look_of(true) == Some(look(4)) && look_of(false) == Some(look(5)) {
            break;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn channel_from_a_notice_is_shown_in_the_next_window() {
    let home = Home::new();
    let program = start(&home, &[]);
    let mut link = program.engine.attach();
    create(&link);
    let channel = group(&mut link).await.channels[0].id;
    order(&link, new_channel("игры", false));
    let shown = |update| match update {
        Update::Show(channel) => Some(channel),
        _ => None,
    };
    assert!(hear(&mut link, shown).await != channel);
    drop(link);
    // Let the engine notice that the window is gone.
    tokio::time::sleep(Duration::from_millis(100)).await;
    program.engine.show(channel);
    let mut link = program.engine.attach();
    assert!(hear(&mut link, shown).await == channel);
}
