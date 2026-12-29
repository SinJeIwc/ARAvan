//! Files and pictures on their way to the window.

use std::path::{Path, PathBuf};

use aravan_core::files::{Attached, Danger};
use aravan_ui::link::{Delivery, Enclosure, Shape, Then};

use super::*;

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

pub fn png(side: u32) -> Vec<u8> {
    let dots = noise((side * side * 3) as usize);
    let picture = image::RgbImage::from_raw(side, side, dots).unwrap();
    let mut png = vec![];
    let format = image::ImageFormat::Png;
    picture
        .write_to(&mut std::io::Cursor::new(&mut png), format)
        .unwrap();
    png
}

pub fn write(home: &Home, name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let path = home.dir.path().join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// As somebody who wants to have all of them.
fn press(link: &Link, message: &Message) {
    for file in &message.files {
        order(link, Command::Fetch(file.hash));
    }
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
                if last.is_none() {
                    assert!(way == [Delivery::Absent], "nobody has asked for it");
                    press(link, &message);
                }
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

#[tokio::test(flavor = "multi_thread")]
async fn answer_to_a_file_tells_to_what() {
    let (home, table) = (Home::new(), Home::new());
    let (_program, mut link, borya, channel) = two_friends(&home).await;
    let film = write(&table, "кино.mp4", b"film");
    borya
        .send_files(channel, "", None, vec![film])
        .await
        .unwrap();
    let film = message(&mut link).await.id;
    borya.send(channel, "хорошее", Some(film)).await.unwrap();
    // The film is told about once more when it comes.
    let reply = hear(&mut link, |update| match update {
        Update::Message { message, .. } => message.reply,
        _ => None,
    });
    let reply = reply.await;
    assert_eq!(reply.text.as_deref(), Some("Файл «кино.mp4»"));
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
    assert!(file.picture.is_none() && file.pretends);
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
    let mut early = None;
    let message = hear(&mut link, |update| match update {
        Update::Message { message, .. } => Some(message),
        update => {
            early = early.take().or(seen(update));
            None
        }
    });
    let message = message.await;
    assert!(early.is_none(), "seen before the message");
    press(&link, &message);
    let shapes: Vec<_> = message
        .files
        .iter()
        .map(|file| file.picture.unwrap())
        .collect();
    assert_eq!(shapes[0].preview, None, "it is small enough itself");
    assert_eq!(shapes[0].pixels, Some((20, 20)));
    assert_eq!(shapes[1].pixels, Some((400, 400)));
    let preview = shapes[1].preview.unwrap();
    assert_ne!(preview, message.files[1].hash);
    let (picture, bytes) = hear(&mut link, seen).await;
    assert!(picture == hash && *bytes.unwrap() == *small);
    order(&link, Command::See(preview));
    let (picture, bytes) = hear(&mut link, seen).await;
    assert!(picture == preview && bytes.unwrap().len() <= 100 * 1024);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_what_can_be_seen_or_played_is_a_picture() {
    let attached = Attached {
        hash: BlobHash([1; 32]),
        name: "дача.png".into(),
        size: 1000,
        mime: "image/png".into(),
        preview: None,
        pixels: Some((4, 3)),
        danger: None,
        pretends: false,
        blocked: false,
    };
    let picture = |change: &dyn Fn(&mut Attached)| {
        let mut attached = attached.clone();
        change(&mut attached);
        super::super::files::told(attached).picture
    };
    let plain = Shape {
        preview: None,
        pixels: Some((4, 3)),
        plays: false,
    };
    let preview = Some(BlobHash([2; 32]));
    assert_eq!(picture(&|_| ()), Some(plain));
    assert_eq!(
        picture(&|file| file.preview = preview),
        Some(Shape { preview, ..plain })
    );
    assert_eq!(
        picture(&|file| file.pixels = None),
        Some(Shape {
            pixels: None,
            ..plain
        }),
        "the sender could not tell"
    );
    assert_eq!(
        picture(&|file| file.size = 260 << 20),
        Some(plain),
        "it waits for a press as any other"
    );
    assert_eq!(
        picture(&|file| file.mime = "video/mp4".into()),
        Some(Shape {
            plays: true,
            ..plain
        })
    );
    assert_eq!(
        picture(&|file| file.mime = "image/heic".into()),
        Some(plain)
    );
    let unread = picture(&|file| {
        file.mime = "image/heic".into();
        file.pixels = None;
    });
    assert_eq!(unread, None, "the sender could not open it either");
    assert_eq!(picture(&|file| file.mime = "image/svg+xml".into()), None);
    assert_eq!(picture(&|file| file.danger = Some(Danger::Program)), None);
    assert_eq!(picture(&|file| file.blocked = true), None);
}

fn enclose(link: &Link, draft: u64, channel: ChannelId, files: Vec<Enclosure>) {
    let command = Command::Send {
        draft,
        channel,
        text: String::new(),
        reply_to: None,
        files,
    };
    order(link, command);
}

/// `Ok` if the message with this draft has been sent.
async fn answer(link: &mut Link) -> (u64, Result<(), String>) {
    hear(link, |update| match update {
        Update::Sent { draft } => Some((draft, Ok(()))),
        Update::Failed { draft, text } => Some((draft?, Err(text))),
        _ => None,
    })
    .await
}

async fn errand(program: &mut Program) -> Errand {
    let next = timeout(PATIENCE, program.errands.recv());
    next.await.expect("nobody was asked").unwrap()
}

async fn alone(home: &Home) -> (Program, Link, ChannelId) {
    let program = start(home, &[]);
    let mut link = program.engine.attach();
    create(&link);
    let channel = group(&mut link).await.channels[0].id;
    (program, link, channel)
}

/// Copying a film takes a while, and the person goes on writing, or closes the
/// window.
#[tokio::test(flavor = "multi_thread")]
async fn large_file_does_not_hold_up_the_talk() {
    let (home, table) = (Home::new(), Home::new());
    let (program, mut link, channel) = alone(&home).await;
    let film = write(&table, "кино.mkv", &noise(60 << 20));
    enclose(&link, 7, channel, vec![Enclosure::File(film)]);
    send(&link, channel, "сейчас пришлю");
    assert!(answer(&mut link).await == (1, Ok(())));
    drop(link);
    program.engine.stop();

    let program = start(&home, &[]);
    let mut link = program.engine.attach();
    order(&link, Command::Load { channel, count: 0 });
    let (messages, _) = page(&mut link).await;
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1].files[0].name, "кино.mkv");
}

fn everything_in(folder: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(folder).into_iter().flatten();
    entries.map(|entry| entry.unwrap().path()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn snapshot_leaves_nothing_behind() {
    let home = Home::new();
    let (_program, mut link, channel) = alone(&home).await;
    let snapshot = |side| Enclosure::Snapshot {
        name: "Снимок.png".into(),
        png: png(side).into(),
    };
    enclose(&link, 7, channel, vec![snapshot(20), snapshot(30)]);
    // The answer and the message itself come in any order.
    let (mut sent, mut files) = (false, vec![]);
    while !sent || files.is_empty() {
        let update = hear(&mut link, Some).await;
        match update {
            Update::Sent { draft } => sent = draft == 7,
            Update::Message { message, .. } => files = message.files,
            _ => {}
        }
    }
    let names: Vec<_> = files.iter().map(|file| &*file.name).collect();
    assert_eq!(names, ["Снимок.png", "Снимок.png"]);
    assert!(files.iter().all(|file| file.picture.is_some()));
    let outbox = home.dir.path().join("outbox");
    assert!(everything_in(&outbox).is_empty());

    let nowhere = Enclosure::File(home.dir.path().join("нет такого"));
    enclose(&link, 8, channel, vec![snapshot(20), nowhere]);
    let (draft, sent) = answer(&mut link).await;
    assert!(draft == 8 && sent.unwrap_err().contains("нет такого"));
    assert!(everything_in(&outbox).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn folder_is_not_sent() {
    let home = Home::new();
    let (_program, mut link, channel) = alone(&home).await;
    let folder = home.dir.path().join("дача");
    std::fs::create_dir(&folder).unwrap();
    enclose(&link, 7, channel, vec![Enclosure::File(folder)]);
    let (draft, sent) = answer(&mut link).await;
    assert!(draft == 7 && sent.unwrap_err().contains("архив"));
}

/// The window that has asked is gone, and the next one must not think that
/// this is about a message of its own.
#[tokio::test(flavor = "multi_thread")]
async fn failure_finds_the_next_window() {
    let (home, table) = (Home::new(), Home::new());
    let (program, link, channel) = alone(&home).await;
    let film = Enclosure::File(write(&table, "кино.mkv", &noise(20 << 20)));
    let nowhere = Enclosure::File(table.dir.path().join("нет такого"));
    enclose(&link, 7, channel, vec![film, nowhere]);
    drop(link);
    let mut link = program.engine.attach();
    let failed = hear(&mut link, |update| match update {
        Update::Failed { draft, text } => Some((draft, text)),
        _ => None,
    });
    let (draft, text) = failed.await;
    assert!(draft.is_none() && text.contains("нет такого"), "{text}");
}

/// One file in the history of a group of one.
async fn kept(home: &Home, name: &str, bytes: &[u8]) -> (Program, Link, File) {
    let table = Home::new();
    let (program, mut link, channel) = alone(home).await;
    let file = Enclosure::File(write(&table, name, bytes));
    enclose(&link, 7, channel, vec![file]);
    let file = message(&mut link).await.files.remove(0);
    (program, link, file)
}

fn save(link: &Link, file: &File, folder: Option<PathBuf>, then: Then) {
    let command = Command::Save {
        file: file.hash,
        name: file.name.clone(),
        folder,
        then,
    };
    order(link, command);
}

#[tokio::test(flavor = "multi_thread")]
async fn file_is_saved_once() {
    let home = Home::new();
    let (mut program, mut link, file) = kept(&home, "песня.mp3", b"la la la").await;
    let song = home.downloads().join("песня.mp3");
    // Twice in a row, as with a double click.
    save(&link, &file, None, Then::Show);
    save(&link, &file, None, Then::Open);
    for _ in 0..2 {
        match errand(&mut program).await {
            Errand::Show(path) | Errand::Open(path) => assert_eq!(path, song),
            Errand::Browse(_) | Errand::Restart(_) => panic!("not a file"),
        }
    }
    let copies = everything_in(&home.downloads());
    assert!(copies.len() == 1 && copies[0] == song);
    assert_eq!(std::fs::read(&song).unwrap(), b"la la la");
    std::fs::remove_file(&song).unwrap();
    save(&link, &file, None, Then::Open);
    assert!(matches!(errand(&mut program).await, Errand::Open(path) if path == song));
    assert!(song.exists());

    // Where the person has told to put it, it is put.
    let folder = home.dir.path().join("музыка");
    save(&link, &file, Some(folder.clone()), Then::Stay);
    let saved = hear(&mut link, |update| match update {
        Update::Saved { folder } => Some(folder),
        _ => None,
    });
    assert_eq!(saved.await, "музыка");
    assert!(folder.join("песня.mp3").exists());
}

async fn saved(link: &mut Link) -> String {
    let saved = hear(link, |update| match update {
        Update::Saved { folder } => Some(folder),
        _ => None,
    });
    saved.await
}

#[tokio::test(flavor = "multi_thread")]
async fn file_goes_straight_to_downloads() {
    let (home, table) = (Home::new(), Home::new());
    let (_program, mut link, borya, channel) = two_friends(&home).await;
    let song = write(&table, "песня.mp3", b"la la la");
    borya
        .send_files(channel, "", None, vec![song])
        .await
        .unwrap();
    let file = message(&mut link).await.files.remove(0);
    order(&link, Command::Take(file.clone()));
    saved(&mut link).await;
    let song = home.downloads().join("песня.mp3");
    assert_eq!(std::fs::read(&song).unwrap(), b"la la la");
    // It is here already.
    std::fs::remove_file(&song).unwrap();
    order(&link, Command::Take(file));
    saved(&mut link).await;
    assert!(song.exists());
}

/// The person has pressed on a paper, not on a program.
#[tokio::test(flavor = "multi_thread")]
async fn disguised_file_stays_out_of_downloads() {
    let (home, table) = (Home::new(), Home::new());
    let (_program, mut link, borya, channel) = two_friends(&home).await;
    let files = vec![
        write(&table, "отчёт.pdf", b"MZ\x90\0"),
        write(&table, "игра.exe", b"MZ\x90\0 and more"),
    ];
    borya.send_files(channel, "", None, files).await.unwrap();
    let sent = message(&mut link).await;
    assert!(sent.files.iter().all(|file| !file.pretends));
    for file in &sent.files {
        order(&link, Command::Take(file.clone()));
    }
    // The game was called dangerous before the press.
    let (mut is_saved, mut is_named) = (false, false);
    hear(&mut link, |update| {
        match update {
            Update::Saved { .. } => is_saved = true,
            Update::Message { message, .. } if message.files[0].pretends => {
                assert_eq!(message.files[0].danger, Some("это программа"));
                is_named = true;
            }
            _ => {}
        }
        (is_saved && is_named).then_some(())
    })
    .await;
    order(
        &link,
        Command::LookInside(table.dir.path().join("отчёт.pdf")),
    );
    hear(&mut link, |update| {
        assert!(!matches!(update, Update::Saved { .. }));
        matches!(update, Update::Disguised { .. }).then_some(())
    })
    .await;
    let game = home.downloads().join("игра.exe");
    assert_eq!(everything_in(&home.downloads()), [game]);
}

#[tokio::test(flavor = "multi_thread")]
async fn sender_is_told_about_a_false_picture() {
    let (home, table) = (Home::new(), Home::new());
    let (_program, mut link, _) = alone(&home).await;
    let real = write(&table, "дача.png", &png(20));
    let fake = write(&table, "котик.jpg", b"MZ\x90\0");
    let nowhere = table.dir.path().join("нет такого.jpg");
    for path in [real, nowhere, fake.clone()] {
        order(&link, Command::LookInside(path));
    }
    let told = hear(&mut link, |update| match update {
        Update::Disguised { path, danger } => Some((path, danger)),
        _ => None,
    });
    assert_eq!(told.await, (fake, "это программа"));
}

/// `a.bat` is asked about before it is opened, and `notes.txt` is not.
#[tokio::test(flavor = "multi_thread")]
async fn click_opens_the_file_that_was_clicked() {
    let home = Home::new();
    let (mut program, link, script) = kept(&home, "a.bat", b"echo hello").await;
    let notes = File {
        name: "notes.txt".into(),
        ..script.clone()
    };
    save(&link, &script, None, Then::Show);
    save(&link, &notes, None, Then::Open);
    let mut shown = vec![];
    for _ in 0..2 {
        shown.push(match errand(&mut program).await {
            Errand::Show(path) => (false, path),
            Errand::Open(path) => (true, path),
            Errand::Browse(_) | Errand::Restart(_) => panic!("not a file"),
        });
    }
    shown.sort();
    let at = |name| home.downloads().join(name);
    assert_eq!(shown, [(false, at("a.bat")), (true, at("notes.txt"))]);
}

#[tokio::test(flavor = "multi_thread")]
async fn check_opens_the_page_by_sha256() {
    let home = Home::new();
    let (mut program, link, file) = kept(&home, "программа.txt", b"abc").await;
    order(&link, Command::Check(file.hash));
    let Errand::Browse(page) = errand(&mut program).await else {
        panic!("not a page");
    };
    let sum = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    let expected = format!("https://www.virustotal.com/gui/file/{sum}");
    assert_eq!(page, expected);
}

#[tokio::test(flavor = "multi_thread")]
async fn blocked_file_is_told_as_blocked() {
    let home = Home::new();
    let (_program, mut link, file) = kept(&home, "песня.mp3", b"la la la").await;
    assert!(!file.blocked);
    order(&link, Command::Block(file.hash));
    while !message(&mut link).await.files[0].blocked {}
}

/// Until the window hears that it is so with a file.
async fn becomes(link: &mut Link, file: BlobHash, delivery: Delivery) {
    hear(link, |update| match update {
        Update::Files(files) => files.contains(&(file, delivery)).then_some(()),
        _ => None,
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn file_can_be_called_off() {
    let (home, table) = (Home::new(), Home::new());
    let (_program, mut link, borya, channel) = two_friends(&home).await;
    let song = write(&table, "песня.mp3", b"la la la");
    borya
        .send_files(channel, "", None, vec![song])
        .await
        .unwrap();
    let file = message(&mut link).await.files.remove(0);
    borya.stop().await;
    order(&link, Command::Take(file.clone()));
    becomes(&mut link, file.hash, Delivery::Waiting).await;
    order(&link, Command::Stop(file.hash));
    becomes(&mut link, file.hash, Delivery::Absent).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn called_off_file_does_not_get_into_downloads() {
    let (home, table) = (Home::new(), Home::new());
    let (_program, mut link, borya, channel) = two_friends(&home).await;
    let song = write(&table, "песня.mp3", b"la la la");
    borya
        .send_files(channel, "", None, vec![song])
        .await
        .unwrap();
    let file = message(&mut link).await.files.remove(0);
    order(&link, Command::Take(file.clone()));
    order(&link, Command::Stop(file.hash));
    // Now only to look at it here.
    order(&link, Command::Fetch(file.hash));
    becomes(&mut link, file.hash, Delivery::Here).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(everything_in(&home.downloads()).is_empty());
}

/// It has come while the person was pressing. Nobody else may have it.
#[tokio::test(flavor = "multi_thread")]
async fn file_that_is_here_cannot_be_called_off() {
    let home = Home::new();
    let (mut program, link, file) = kept(&home, "песня.mp3", b"la la la").await;
    order(&link, Command::Stop(file.hash));
    tokio::time::sleep(Duration::from_millis(500)).await;
    save(&link, &file, None, Then::Open);
    assert!(matches!(errand(&mut program).await, Errand::Open(_)));
}
