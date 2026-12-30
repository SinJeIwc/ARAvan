//! The files of the album: small copies, originals and films.

use aravan_core::Keeping;
use aravan_core::album::Photo;
use aravan_core::files::{Automatic, Choice, FileState};
use std::collections::HashSet;
use tempfile::TempDir;

use super::board::Board;
use super::files::{arrives, picture, write};
use super::stories::{add, album, photos_come};
use super::voice::Booth;
use super::*;

const MIB: u64 = 1024 * 1024;

/// Long enough for something that should not happen.
const WHILE: Duration = Duration::from_millis(700);

/// So slow that nothing ever comes by itself.
const STILL: u64 = 1;

struct Friend {
    core: Core,
    home: Home,
}

fn config(home: &Home, known: &[&Core], change: impl FnOnce(&mut NetConfig)) -> Config {
    let (booth, board) = (Booth::default(), Board::new(640, 360));
    let mut config = voice::config(home, &booth, &board, known);
    config.net.album_speed = 100 * MIB;
    change(&mut config.net);
    config
}

/// Anya with her album, and those whom she knows.
async fn anya() -> Vec<Friend> {
    let home = Home::new();
    let core = Core::create(config(&home, &[], |_| {}), "Друзья", "Аня").await;
    let core = core.unwrap();
    core.create_stories().await.unwrap();
    vec![Friend { core, home }]
}

async fn join(all: &mut Vec<Friend>, change: impl FnOnce(&mut NetConfig)) {
    let home = Home::new();
    let link = all[0].core.invite().await.unwrap();
    let known: Vec<_> = all.iter().map(|friend| &friend.core).collect();
    let name = ["Боря", "Вася", "Гена"][all.len() - 1];
    let core = Core::join(config(&home, &known, change), &link, name).await;
    let core = core.unwrap();
    all.push(Friend { core, home });
    for friend in &*all {
        eventually("connections", || async {
            friend.core.node().connected().len() == all.len() - 1
        })
        .await;
    }
}

/// Adds one photo and waits until the last friend knows about it.
async fn photo(all: &[Friend], dir: &TempDir, name: &str) -> Photo {
    let id = add(&all[0].core, picture(dir.path(), name), None).await;
    for friend in all {
        eventually("the photo", || async {
            let album = friend.core.album().await.unwrap().unwrap();
            album.photos.iter().any(|photo| photo.id == id)
        })
        .await;
    }
    let photos = album(&all[0].core).await.photos.into_iter();
    photos.into_iter().find(|photo| photo.id == id).unwrap()
}

async fn small_copy_arrives(core: &Core, photo: &Photo) {
    arrives(core, photo.file.preview.unwrap()).await;
}

async fn is_missing(core: &Core, photo: &Photo) {
    small_copy_arrives(core, photo).await;
    tokio::time::sleep(WHILE).await;
    assert_ne!(core.file(photo.file.hash), FileState::Here);
}

async fn room(all: &[Friend]) -> ChannelId {
    let look = ChannelLook::default();
    let id = all[0]
        .core
        .add_channel("болталка", ChannelKind::Voice, look);
    let id = id.await.unwrap();
    for friend in all {
        eventually("the room", || async {
            friend.core.channels().await.unwrap().len() == 2
        })
        .await;
    }
    id
}

fn come(core: &Core, photo: &Photo) -> u64 {
    match core.file(photo.file.hash) {
        FileState::Loading { come, .. } => come,
        FileState::Here => photo.file.size,
        _ => 0,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn small_copies_come_first() {
    let dir = tempfile::tempdir().unwrap();
    let mut all = anya().await;
    let mut photos = vec![];
    for name in ["а.png", "б.png", "в.png"] {
        photos.push(photo(&all, &dir, name).await);
    }
    join(&mut all, |net| net.album_speed = STILL).await;
    let borya = &all[1].core;
    photos_come(borya, 3).await;
    for photo in &photos {
        small_copy_arrives(borya, photo).await;
        assert_ne!(borya.file(photo.file.hash), FileState::Here);
    }
    eventually("the queue", || async { borya.album_size().coming == 3 }).await;
    let small = borya.album_size().taken;
    assert!((1..=300 * 1024).contains(&small), "{small}");

    join(&mut all, |_| {}).await;
    let vasya = &all[2].core;
    let mut whole = 0;
    for photo in &photos {
        arrives(vasya, photo.file.hash).await;
        whole += photo.file.size;
    }
    let size = vasya.album_size();
    assert_eq!((size.taken, size.coming), (whole + small, 0));
    assert!(!size.is_tight);
}

#[tokio::test(flavor = "multi_thread")]
async fn originals_wait_while_we_talk() {
    let dir = tempfile::tempdir().unwrap();
    let mut all = anya().await;
    join(&mut all, |net| net.album_speed = MIB).await;
    let room = room(&all).await;
    let borya = &all[1].core;
    borya.join_room(room).await.unwrap();
    let first = photo(&all, &dir, "а.png").await;
    is_missing(borya, &first).await;
    assert_eq!(come(borya, &first), 0);

    borya.leave_room().await;
    eventually("the beginning", || async { come(borya, &first) > 0 }).await;
    borya.join_room(room).await.unwrap();
    let before = come(borya, &first);
    assert!(before < first.file.size, "it was too fast");
    tokio::time::sleep(Duration::from_secs(2)).await;
    // What was on its way may come.
    assert!(come(borya, &first) <= before + MIB);
    borya.leave_room().await;
    arrives(borya, first.file.hash).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn originals_are_not_taken_from_whoever_talks() {
    let dir = tempfile::tempdir().unwrap();
    let mut all = anya().await;
    join(&mut all, |_| {}).await;
    let room = room(&all).await;
    let [anya, borya] = &all[..] else {
        unreachable!()
    };
    anya.core.join_room(room).await.unwrap();
    eventually("her seat", || async {
        borya.core.rooms().await.unwrap().len() == 1
    })
    .await;
    let photo = photo(&all, &dir, "а.png").await;
    is_missing(&borya.core, &photo).await;
    anya.core.leave_room().await;
    arrives(&borya.core, photo.file.hash).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn slow_queue_keeps_its_speed() {
    let dir = tempfile::tempdir().unwrap();
    let mut all = anya().await;
    let photos = [
        photo(&all, &dir, "а.png").await,
        photo(&all, &dir, "б.png").await,
    ];
    let start = std::time::Instant::now();
    join(&mut all, |net| net.album_speed = 2 * MIB).await;
    let mut size = 0;
    for photo in &photos {
        arrives(&all[1].core, photo.file.hash).await;
        size += photo.file.size;
    }
    // Nobody waits after the last piece.
    let least = Duration::from_secs_f64((size - MIB) as f64 / (2 * MIB) as f64);
    assert!(start.elapsed() > least, "{:?}", start.elapsed());
}

#[tokio::test(flavor = "multi_thread")]
async fn film_comes_when_asked() {
    let dir = tempfile::tempdir().unwrap();
    let mut all = anya().await;
    join(&mut all, |_| {}).await;
    let bytes = include_bytes!("../../testdata/film.mp4");
    add(&all[0].core, write(dir.path(), "костёр.mp4", bytes), None).await;
    let borya = &all[1].core;
    photos_come(borya, 1).await;
    let film = album(borya).await.photos.remove(0).file;
    if let Some(cover) = film.preview {
        arrives(borya, cover).await;
    }
    tokio::time::sleep(WHILE).await;
    assert_eq!(borya.file(film.hash), FileState::Absent);
    let anya = &all[0].core;
    assert_eq!(borya.keepers(film.hash).await, HashSet::from([anya.user()]));
    assert!(anya.keepers(film.hash).await.is_empty());
    borya.choose_file(film.hash, Choice::Asked).await.unwrap();
    arrives(borya, film.hash).await;
    eventually("Borya keeps it", || async {
        anya.keepers(film.hash).await == HashSet::from([borya.user()])
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn friend_in_between_may_be_late() {
    let dir = tempfile::tempdir().unwrap();
    let mut all = anya().await;
    // Nothing comes to Borya by itself, not even the beginning.
    join(&mut all, |net| net.free_space = u64::MAX).await;
    let borya = &all[1].core;
    let link = all[0].core.invite().await.unwrap();
    // Vasya never meets Anya.
    let home = Home::new();
    let vasya = Core::join(config(&home, &[borya], |_| {}), &link, "Вася").await;
    vasya.unwrap().stop().await;
    let hasty = config(&home, &[borya], |net| net.patience = Duration::from_secs(2));
    let vasya = Core::open(hasty).await.unwrap().unwrap();
    let photo = photo(&all, &dir, "а.png").await;
    small_copy_arrives(&vasya, &photo).await;
    let original = photo.file.hash;
    tokio::time::sleep(WHILE).await;
    assert_ne!(vasya.file(original), FileState::Here, "Borya has none");
    borya.choose_file(original, Choice::Asked).await.unwrap();
    arrives(borya, original).await;
    arrives(&vasya, original).await;
    assert_eq!(vasya.node().connected().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn loading_stops_when_the_disk_is_full() {
    let dir = tempfile::tempdir().unwrap();
    let mut all = anya().await;
    let photos = [
        photo(&all, &dir, "а.png").await,
        photo(&all, &dir, "б.png").await,
    ];
    join(&mut all, |net| net.free_space = u64::MAX).await;
    let borya = all.pop().unwrap();
    eventually("the warning", || async { borya.core.album_size().is_tight }).await;
    for photo in &photos {
        is_missing(&borya.core, photo).await;
    }
    // The person knows what they do.
    let opened = photos[0].file.hash;
    borya.core.choose_file(opened, Choice::Asked).await.unwrap();
    arrives(&borya.core, opened).await;
    assert_eq!(borya.core.album_size().coming, 1);
    borya.core.stop().await;

    let config = config(&borya.home, &[&all[0].core], |_| {});
    let borya = Core::open(config).await.unwrap().unwrap();
    arrives(&borya, photos[1].file.hash).await;
    assert!(!borya.album_size().is_tight);
}

#[tokio::test(flavor = "multi_thread")]
async fn album_is_not_in_the_limit_of_the_chat() {
    let dir = tempfile::tempdir().unwrap();
    let mut all = anya().await;
    join(&mut all, |_| {}).await;
    let borya = &all[1].core;
    borya.set_automatic(Automatic::Small).await.unwrap();
    let photo = photo(&all, &dir, "а.png").await;
    arrives(borya, photo.file.hash).await;
    let channel = channel(&all[0].core).await;
    let note = write(dir.path(), "заметка.txt", b"0123456789");
    let sent = all[0].core.send_files(channel, "", None, vec![note]);
    sent.await.unwrap();
    eventually("the message", || async { messages(borya).await.len() == 1 }).await;
    let note = messages(borya).await[0].files[0].hash;
    arrives(borya, note).await;
    assert_eq!(borya.files_size() - borya.album_size().taken, 10);

    borya.set_file_limit(0).await.unwrap();
    eventually("the note is gone", || async {
        borya.file(note) == FileState::Absent
    })
    .await;
    assert_eq!(borya.file(photo.file.hash), FileState::Here);
}

#[tokio::test(flavor = "multi_thread")]
async fn small_disk_keeps_the_last_copy() {
    let dir = tempfile::tempdir().unwrap();
    let mut all = anya().await;
    for _ in 0..2 {
        join(&mut all, |_| {}).await;
    }
    let anya = &all[0].core;
    let vasya = &all[2].core;
    vasya.set_keeping(Keeping::Small).await.unwrap();
    assert_eq!(anya.keeping().await.unwrap(), Keeping::Originals);
    let photo = photo(&all, &dir, "а.png").await;
    let original = photo.file.hash;
    arrives(&all[1].core, original).await;
    is_missing(vasya, &photo).await;
    anya.set_keeping(Keeping::Small).await.unwrap();
    assert_eq!(anya.keeping().await.unwrap(), Keeping::Small);
    tokio::time::sleep(WHILE).await;
    assert_eq!(anya.file(original), FileState::Here, "only Borya has it");

    // Now there are two of them.
    vasya.set_keeping(Keeping::Originals).await.unwrap();
    arrives(vasya, original).await;
    vasya.node().disconnect(anya.node().device());
    eventually("the original is gone", || async {
        anya.file(original) == FileState::Absent
    })
    .await;
    small_copy_arrives(anya, &photo).await;
    anya.choose_file(original, Choice::Asked).await.unwrap();
    arrives(anya, original).await;
    tokio::time::sleep(WHILE).await;
    assert_eq!(anya.file(original), FileState::Here, "it was just opened");
}

#[tokio::test(flavor = "multi_thread")]
async fn small_disks_do_not_count_each_other() {
    let dir = tempfile::tempdir().unwrap();
    let mut all = anya().await;
    for _ in 0..3 {
        join(&mut all, |_| {}).await;
    }
    let photo = photo(&all, &dir, "а.png").await;
    let original = photo.file.hash;
    for friend in &all {
        arrives(&friend.core, original).await;
    }
    let small = &all[..3];
    let switch = async |friend: &Friend| {
        let set = friend.core.set_keeping(Keeping::Small);
        set.await.unwrap();
    };
    tokio::join!(switch(&small[0]), switch(&small[1]), switch(&small[2]));
    tokio::time::sleep(2 * WHILE).await;
    let left = small.iter().filter(|friend| {
        let state = friend.core.file(original);
        state == FileState::Here
    });
    // One of them may have asked before the others have switched.
    assert!(left.count() >= 1);
    assert_eq!(all[3].core.file(original), FileState::Here);
}

#[tokio::test(flavor = "multi_thread")]
async fn opened_photo_does_not_wait_in_the_slow_queue() {
    let dir = tempfile::tempdir().unwrap();
    let mut all = anya().await;
    join(&mut all, |net| net.album_speed = STILL).await;
    let borya = &all[1].core;
    let mut photos = vec![
        photo(&all, &dir, "а.png").await,
        photo(&all, &dir, "б.png").await,
    ];
    eventually("a slow one", || async {
        photos.iter().any(|photo| come(borya, photo) > 0)
    })
    .await;
    // First the one that waits, and then the one that is coming.
    photos.sort_by_key(|photo| come(borya, photo));
    for photo in &photos {
        assert_ne!(borya.file(photo.file.hash), FileState::Here);
        borya
            .choose_file(photo.file.hash, Choice::Asked)
            .await
            .unwrap();
        arrives(borya, photo.file.hash).await;
    }
    assert_eq!(borya.album_size().coming, 0);
}

/// Whoever loses one computer often loses both.
#[tokio::test(flavor = "multi_thread")]
async fn own_computers_do_not_count() {
    let dir = tempfile::tempdir().unwrap();
    let mut all = anya().await;
    join(&mut all, |_| {}).await;
    let anya = &all[0].core;
    let photo = photo(&all, &dir, "а.png").await;
    let laptop = Home::new();
    let link = anya.device_link().await.unwrap();
    let config = config(&laptop, &[anya, &all[1].core], |_| {});
    let laptop = Core::recover(config, &phrase(anya), &link, Others::Kept).await;
    let laptop = laptop.unwrap();
    for core in [&laptop, &all[1].core] {
        arrives(core, photo.file.hash).await;
    }
    anya.set_keeping(Keeping::Small).await.unwrap();
    tokio::time::sleep(WHILE).await;
    assert_eq!(anya.file(photo.file.hash), FileState::Here);
}
