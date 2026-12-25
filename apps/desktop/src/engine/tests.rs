use std::time::Duration;

use aravan_core::identity::MemoryKeyStore;
use aravan_core::net::{NetConfig, Network};
use aravan_core::screen::Screens;
use aravan_core::sound::NoSound;
use aravan_ui::look::{Sheet, Taste};
use tokio::time::timeout;

use aravan_ui::link::Delivery;

use crate::taste;

use aravan_core::files::{Attached, Danger};

use super::*;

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
}

struct Program {
    engine: Engine,
    notices: UnboundedReceiver<Notice>,
}

fn start(home: &Home, known: &[&Core]) -> Program {
    let (send, notices) = mpsc::unbounded_channel();
    let engine = Engine::start(home.config(known), Autostart::none(), send).unwrap();
    Program { engine, notices }
}

async fn notice(program: &mut Program) -> Notice {
    let next = timeout(Duration::from_secs(10), program.notices.recv());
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
    let found = timeout(Duration::from_secs(10), search).await;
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
        Update::Unread(unread) => Some(unread.into_values().sum()),
        _ => None,
    })
    .await
}

fn order(link: &Link, command: Command) {
    assert!(link.commands.send(command).is_ok());
}

fn send(link: &Link, channel: ChannelId, text: &str) {
    order(
        link,
        Command::Send {
            draft: 1,
            channel,
            text: text.into(),
            reply_to: None,
        },
    );
}

fn create(link: &Link) {
    let (group, name) = ("Наши".into(), "Аня".into());
    order(link, Command::Create { group, name });
}

/// Borya has a group and Anya's program has joined it.
async fn two_friends(anya: &Home) -> (Program, Link, Core, ChannelId) {
    let home = Home::new();
    let borya = Core::create(home.config(&[]), "Наши", "Боря")
        .await
        .unwrap();
    // The folder has to live as long as the test.
    std::mem::forget(home);
    let program = start(anya, &[&borya]);
    let mut link = program.engine.attach();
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
        Update::Outside { trouble } => Some(trouble),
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
    timeout(Duration::from_secs(10), written).await.unwrap();
    program.engine.stop();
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
    assert!(me.id == created.me && me.name == "Аня" && me.admin && me.online);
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
        Update::Outside { trouble } => trouble,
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
async fn channel_from_a_notice_is_shown_in_the_next_window() {
    let home = Home::new();
    let program = start(&home, &[]);
    let mut link = program.engine.attach();
    create(&link);
    let channel = group(&mut link).await.channels[0].id;
    order(&link, Command::AddChannel("игры".into()));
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

fn noise(size: usize) -> Vec<u8> {
    let mut x: u32 = 1;
    let step = || {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        x.to_be_bytes()
    };
    let mut bytes: Vec<u8> = std::iter::repeat_with(step)
        .take(size.div_ceil(4))
        .flatten()
        .collect();
    bytes.truncate(size);
    bytes
}

fn png(side: u32) -> Vec<u8> {
    let dots = noise((side * side * 3) as usize);
    let picture = image::RgbImage::from_raw(side, side, dots).unwrap();
    let mut png = vec![];
    let format = image::ImageFormat::Png;
    picture
        .write_to(&mut std::io::Cursor::new(&mut png), format)
        .unwrap();
    png
}

fn write(home: &Home, name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let path = home.dir.path().join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// The last a window knows about a message with one file when it has come.
async fn delivered(link: &mut Link) -> (Message, Vec<Delivery>) {
    let (mut last, mut way) = (None, vec![]);
    loop {
        let update = hear(link, |update| match update {
            Update::Message { .. } | Update::Files(_) => Some(update),
            _ => None,
        });
        match update.await {
            Update::Message { message, .. } => {
                assert!(!way.is_empty(), "nothing is known about the file");
                last = Some(message);
            }
            Update::Files(files) => way.extend(files.into_iter().map(|(_, now)| now)),
            _ => {}
        }
        if matches!(way.last(), Some(Delivery::Here)) {
            return (last.expect("a file without a message"), way);
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn file_travels_with_its_progress() {
    let (home, table) = (Home::new(), Home::new());
    let (_program, mut link, borya, channel) = two_friends(&home).await;
    let film = write(&table, "кино.mp4", &noise(3 << 20));
    let sent = borya.send_files(channel, "держи", None, vec![film]);
    sent.await.unwrap();
    let (message, way) = delivered(&mut link).await;
    let file = &message.files[0];
    assert_eq!((&*file.name, file.size), ("кино.mp4", 3 << 20));
    assert!(file.picture.is_none() && file.danger.is_none() && !file.blocked);
    let come = way.iter().filter_map(|now| match now {
        Delivery::Coming(come) => Some(*come),
        _ => None,
    });
    let come: Vec<_> = come.collect();
    assert!(come.is_sorted() && come.iter().all(|come| *come <= 3 << 20));
}

/// The sender has not told, and the window must not offer to open it as if it
/// was a photo.
#[tokio::test(flavor = "multi_thread")]
async fn disguised_program_is_named_when_it_comes() {
    let (home, table) = (Home::new(), Home::new());
    let (_program, mut link, borya, channel) = two_friends(&home).await;
    let program = write(&table, "фото.jpg", &[b"MZ", &noise(200_000)[..]].concat());
    let sent = borya.send_files(channel, "", None, vec![program]);
    sent.await.unwrap();
    let (message, _) = delivered(&mut link).await;
    let file = &message.files[0];
    assert_eq!(file.danger, Some("это программа"));
    assert!(file.picture.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn picture_is_told_when_it_is_here() {
    let (home, table) = (Home::new(), Home::new());
    let (_program, mut link, borya, channel) = two_friends(&home).await;
    let (small, large) = (png(20), png(400));
    let seen = |update| match update {
        Update::Seen { picture, bytes } => Some((picture, bytes)),
        _ => None,
    };
    // Nobody has sent it yet.
    let hash = BlobHash::of(&small);
    order(&link, Command::See(hash));
    let files = vec![
        write(&table, "а.png", &small),
        write(&table, "б.png", &large),
    ];
    borya.send_files(channel, "", None, files).await.unwrap();
    let message = message(&mut link).await;
    let shapes: Vec<_> = message
        .files
        .iter()
        .map(|file| file.picture.unwrap())
        .collect();
    assert_eq!((shapes[0].preview, shapes[0].pixels), (hash, (20, 20)));
    assert_eq!(shapes[1].pixels, (400, 400));
    assert_ne!(shapes[1].preview, message.files[1].hash);
    let (picture, bytes) = hear(&mut link, seen).await;
    assert!(picture == hash && *bytes.unwrap() == *small);
    order(&link, Command::See(shapes[1].preview));
    let (picture, bytes) = hear(&mut link, seen).await;
    assert!(picture == shapes[1].preview && bytes.unwrap().len() <= 100 * 1024);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_what_can_be_seen_is_a_picture() {
    let attached = Attached {
        hash: BlobHash([1; 32]),
        name: "дача.png".into(),
        size: 1000,
        mime: "image/png".into(),
        preview: None,
        pixels: Some((4, 3)),
        danger: None,
        blocked: false,
    };
    let picture = |change: &dyn Fn(&mut Attached)| {
        let mut attached = attached.clone();
        change(&mut attached);
        files::told(attached).picture.map(|picture| picture.preview)
    };
    let (own, small) = (BlobHash([1; 32]), BlobHash([2; 32]));
    assert_eq!(picture(&|_| ()), Some(own));
    assert_eq!(picture(&|file| file.preview = Some(small)), Some(small));
    assert_eq!(picture(&|file| file.mime = "image/svg+xml".into()), None);
    assert_eq!(picture(&|file| file.pixels = None), None);
    assert_eq!(picture(&|file| file.danger = Some(Danger::Program)), None);
    assert_eq!(picture(&|file| file.blocked = true), None);
    assert_eq!(
        picture(&|file| file.size = 26 << 20),
        None,
        "does not come by itself"
    );
    let large = |file: &mut Attached| (file.size, file.preview) = (26 << 20, Some(small));
    assert_eq!(picture(&large), Some(small));
}

#[tokio::test(flavor = "multi_thread")]
async fn reaction_changes_the_message_and_is_no_news() {
    let home = Home::new();
    let (mut program, mut link, borya, channel) = two_friends(&home).await;
    let id = borya.send(channel, "едем, @Аня?", None).await.unwrap();
    let first = message(&mut link).await;
    assert!(first.to_me && first.text.unwrap()[first.names[0].clone()] == *"@Аня");
    assert_eq!(notice(&mut program).await.count, 1);
    borya.react(id, "🔥", true).await.unwrap();
    let fire = || String::from("🔥");
    order(
        &link,
        Command::React {
            message: id,
            emoji: fire(),
            put: true,
        },
    );
    let by = loop {
        let changed = hear(&mut link, |update| match update {
            Update::Message { message, new, .. } => Some((message, new)),
            _ => None,
        });
        let (message, new) = changed.await;
        assert!(!new);
        assert_eq!(message.reactions[0].emoji, "🔥");
        if message.reactions[0].by.len() == 2 {
            break message.reactions[0].by.clone();
        }
    };
    assert!(by.contains(&borya.user()));
    order(
        &link,
        Command::React {
            message: id,
            emoji: fire(),
            put: false,
        },
    );
    while message(&mut link).await.reactions[0].by.len() == 2 {}
    borya.send(channel, "конец", None).await.unwrap();
    let news = notice(&mut program).await;
    assert_eq!((&*news.text, news.count), ("конец", 1));
}
