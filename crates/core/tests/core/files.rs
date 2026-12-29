//! Files that come with messages.

use std::path::{Path, PathBuf};

use aravan_core::files::{Attached, Automatic, Choice, Danger, FileState, MAX_AUTOMATIC};
use image::{ImageFormat, RgbImage};

use aravan_protocol::Ask;
use sha2::Digest;

use iroh::endpoint::SendStream;

use super::voice::Stranger;
use super::*;

const MIB: usize = 1024 * 1024;

/// Bytes that are different in every piece.
fn noise(size: usize, seed: u32) -> Vec<u8> {
    let mut x = seed;
    let words = std::iter::repeat_with(|| {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        x.to_be_bytes()
    });
    let mut bytes: Vec<u8> = words.take(size.div_ceil(4)).flatten().collect();
    bytes.truncate(size);
    bytes
}

pub fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// Too large to be its own small copy. Every name gives another one.
pub fn picture(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    let seed = name
        .bytes()
        .fold(5, |seed, byte| seed * 31 % 9973 + u32::from(byte));
    let image = RgbImage::from_raw(1200, 800, noise(1200 * 800 * 3, seed)).unwrap();
    image.save_with_format(&path, ImageFormat::Png).unwrap();
    path
}

pub async fn send(core: &Core, files: Vec<PathBuf>) {
    let channel = channel(core).await;
    core.send_files(channel, "держи", None, files)
        .await
        .unwrap();
}

/// The files of the last message.
async fn files(core: &Core) -> Vec<Attached> {
    messages(core).await.pop().map_or(vec![], |m| m.files)
}

pub async fn arrives(core: &Core, file: BlobHash) {
    eventually("the file is here", || async {
        core.file(file) == FileState::Here
    })
    .await;
}

pub fn stored(home: &Home) -> usize {
    let folder = std::fs::read_dir(home.dir.path().join("files"));
    folder.map_or(0, |folder| folder.count())
}

/// Anya, and Boris, who lets small files come by themselves.
async fn easy_going(at_anya: &Home, at_borya: &Home) -> (Core, Core) {
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    for core in [&anya, &borya] {
        core.set_automatic(Automatic::Small).await.unwrap();
    }
    (anya, borya)
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_comes_by_itself() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    let dir = tempfile::tempdir().unwrap();
    let photo = picture(dir.path(), "дача.png");
    send(&anya, vec![photo]).await;
    eventually("the message", || async { files(&borya).await.len() == 1 }).await;
    let photo = files(&borya).await[0].clone();
    let both = [photo.hash, photo.preview.unwrap()];
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(both.map(|file| borya.file(file)), [FileState::Absent; 2]);
    assert_eq!(stored(&at_borya), 0);

    let asked = borya.choose_file(photo.hash, Choice::Asked).await;
    asked.unwrap();
    for file in both {
        arrives(&borya, file).await;
    }
}

/// A photo with a date and with the place where it was taken.
pub const PHOTO: &[u8] = include_bytes!("../../testdata/photo.jpg");

pub fn has(bytes: &[u8], what: &[u8]) -> bool {
    bytes.windows(what.len()).any(|part| part == what)
}

#[tokio::test(flavor = "multi_thread")]
async fn photo_in_the_chat_loses_its_place() {
    let home = Home::new();
    let core = home.create().await;
    let dir = tempfile::tempdir().unwrap();
    let photo = write(dir.path(), "дача.jpg", PHOTO);
    assert!(core.washes().await.unwrap());
    send(&core, vec![photo.clone()]).await;
    let sent = files(&core).await.remove(0);
    let shown = core.show_file(sent.hash).await.unwrap().unwrap();
    assert!(has(PHOTO, b"PLACE") && !has(&shown, b"PLACE"));
    assert!(has(&shown, b"2026:06:20 15:30:12"));
    assert_eq!(
        (sent.size, sent.pixels),
        (PHOTO.len() as u64, Some((64, 48)))
    );
    // The photo of the person stays as it was.
    assert_eq!(std::fs::read(&photo).unwrap(), PHOTO);
    core.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn photo_from_an_iphone_is_shown_to_everyone() {
    let home = Home::new();
    let core = home.create().await;
    let dir = tempfile::tempdir().unwrap();
    let photo = include_bytes!("../../testdata/photo.heic");
    let whole = write(dir.path(), "IMG_1.HEIC", photo);
    let broken = write(dir.path(), "IMG_2.HEIC", &photo[..300]);
    send(&core, vec![whole, broken]).await;
    let sent = files(&core).await;
    assert_eq!(
        (&*sent[0].mime, sent[0].pixels),
        ("image/heic", Some((200, 320)))
    );
    // The windows of the others cannot open it themselves.
    let shown = core.show_file(sent[0].hash).await.unwrap().unwrap();
    let shown = image::load_from_memory_with_format(&shown, ImageFormat::Jpeg);
    assert_eq!(shown.unwrap().width(), 200);
    let small = core.show_file(sent[0].preview.unwrap()).await.unwrap();
    assert!(image::load_from_memory(&small.unwrap()).is_ok());

    assert_eq!((sent[1].pixels, sent[1].preview), (None, None));
    assert_eq!(core.show_file(sent[1].hash).await.unwrap(), None);
    core.stop().await;
}

#[cfg(any(windows, target_os = "macos"))]
#[tokio::test(flavor = "multi_thread")]
async fn film_comes_with_a_cover() {
    // The Windows of GitHub is a server and does not make them.
    if std::env::var_os("ARAVAN_NO_COVERS").is_some() {
        return;
    }
    let home = Home::new();
    let core = home.create().await;
    let dir = tempfile::tempdir().unwrap();
    let film = include_bytes!("../../testdata/film.mp4");
    send(&core, vec![write(dir.path(), "костёр.mp4", film)]).await;
    let sent = files(&core).await.remove(0);
    assert_eq!(sent.mime, "video/mp4");
    let cover = core.show_file(sent.preview.unwrap()).await.unwrap();
    let cover = image::load_from_memory(&cover.unwrap()).unwrap();
    // A Mac leaves it as small as the film is, and Windows makes it bigger.
    assert_eq!(cover.width() * 9, cover.height() * 16);
    assert!((320..=640).contains(&cover.width()), "{}", cover.width());
    let (width, height) = sent.pixels.unwrap();
    assert_eq!(width * 9, height * 16);
    assert_eq!(core.show_file(sent.hash).await.unwrap(), None);
    core.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn place_stays_if_the_person_wants() {
    let home = Home::new();
    let core = home.create().await;
    let dir = tempfile::tempdir().unwrap();
    let photo = write(dir.path(), "дача.jpg", PHOTO);
    core.set_washes(false).await.unwrap();
    core.stop().await;
    let core = home.open(&[]).await;
    assert!(!core.washes().await.unwrap());
    send(&core, vec![photo]).await;
    let sent = files(&core).await.remove(0);
    let shown = core.show_file(sent.hash).await.unwrap();
    assert_eq!(shown.as_deref(), Some(PHOTO));
    core.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_here_stays_when_nothing_comes_by_itself() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let (anya, borya) = easy_going(&at_anya, &at_borya).await;
    let dir = tempfile::tempdir().unwrap();
    send(&anya, vec![write(dir.path(), "a.txt", b"a")]).await;
    eventually("the message", || async { files(&borya).await.len() == 1 }).await;
    let file = files(&borya).await[0].hash;
    arrives(&borya, file).await;
    borya.set_automatic(Automatic::Nothing).await.unwrap();
    borya.stop().await;

    let borya = at_borya.open(&[]).await;
    assert_eq!(borya.automatic().await.unwrap(), Automatic::Nothing);
    // It has looked through all of them by then.
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(borya.file(file), FileState::Here);
}

#[tokio::test(flavor = "multi_thread")]
async fn asked_is_loaded_even_if_it_is_larger_than_the_place() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    borya.set_file_limit(100).await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    send(&anya, vec![write(dir.path(), "a.bin", &noise(1000, 1))]).await;
    eventually("the message", || async { files(&borya).await.len() == 1 }).await;
    let file = files(&borya).await[0].hash;
    borya.choose_file(file, Choice::Asked).await.unwrap();
    arrives(&borya, file).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(borya.file(file), FileState::Here, "nor does it go at once");
}

#[tokio::test(flavor = "multi_thread")]
async fn files_come_with_the_message() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let (anya, borya) = easy_going(&at_anya, &at_borya).await;
    let dir = tempfile::tempdir().unwrap();
    let photo = dir.path().join("дача.png");
    let image = RgbImage::from_raw(1200, 800, noise(1200 * 800 * 3, 5)).unwrap();
    image.save_with_format(&photo, ImageFormat::Png).unwrap();
    let film = noise(3 * MIB + 5, 1);
    let paths = vec![photo.clone(), write(dir.path(), "кино.mp4", &film)];
    send(&anya, paths).await;
    // It is a copy.
    std::fs::remove_file(dir.path().join("кино.mp4")).unwrap();

    eventually("the message", || async { files(&borya).await.len() == 2 }).await;
    let [shown, second] = &files(&borya).await[..] else {
        panic!("two files were sent");
    };
    assert_eq!((&*shown.name, &*shown.mime), ("дача.png", "image/png"));
    assert_eq!(shown.pixels, Some((1200, 800)));
    assert_eq!((second.size, second.preview), (film.len() as u64, None));
    let preview = shown.preview.unwrap();
    for file in [shown.hash, preview, second.hash] {
        arrives(&borya, file).await;
        assert_eq!(anya.file(file), FileState::Here);
    }
    let bytes = borya.show_file(shown.hash).await.unwrap().unwrap();
    assert_eq!(bytes, std::fs::read(&photo).unwrap());
    let small = borya.show_file(preview).await.unwrap().unwrap();
    assert!(image::load_from_memory(&small).unwrap().width() < 1200);
    let film_shown = borya.show_file(second.hash).await.unwrap();
    assert_eq!(film_shown, None, "only pictures are shown");

    let folder = dir.path().join("Загрузки");
    let saved = borya.save_file(second, &folder).await.unwrap();
    assert_eq!(saved, folder.join("кино.mp4"));
    assert!(std::fs::read(saved).unwrap() == film);
    let again = borya.save_file(second, &folder).await.unwrap();
    assert_eq!(again, folder.join("кино (2).mp4"));
    let link = borya.virustotal_link(shown.hash).await.unwrap();
    let sum = sha2::Sha256::digest(bytes).to_vec();
    let sum = data_encoding::HEXLOWER.encode(&sum);
    assert_eq!(link, format!("https://www.virustotal.com/gui/file/{sum}"));
    #[cfg(windows)]
    {
        let mark = std::fs::read_to_string(format!("{}:Zone.Identifier", again.display()));
        assert!(mark.unwrap().contains("ZoneId=3"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn large_and_dangerous_files_wait_for_the_person() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let (anya, borya) = easy_going(&at_anya, &at_borya).await;
    let dir = tempfile::tempdir().unwrap();
    let paths = vec![
        write(
            dir.path(),
            "кино.mkv",
            &noise(MAX_AUTOMATIC as usize + 1, 2),
        ),
        write(dir.path(), "игра.exe", b"MZ and so on"),
        write(dir.path(), "не игра.txt", b"MZ and so on, too"),
        write(dir.path(), "заметки.txt", "купить хлеб".as_bytes()),
    ];
    send(&anya, paths).await;
    eventually("the message", || async { files(&borya).await.len() == 4 }).await;
    let all = files(&borya).await;
    arrives(&borya, all[3].hash).await;
    assert_eq!(borya.file(all[0].hash), FileState::Absent);
    assert_eq!(borya.file(all[1].hash), FileState::Absent);
    assert_eq!(all[1].danger, Some(Danger::Program));
    assert_eq!(files(&anya).await[2].danger, Some(Danger::Program));
    arrives(&borya, all[2].hash).await;
    eventually("a look inside", || async {
        files(&borya).await[2].danger == Some(Danger::Program)
    })
    .await;

    let mut events = borya.subscribe();
    borya.choose_file(all[0].hash, Choice::Asked).await.unwrap();
    arrives(&borya, all[0].hash).await;
    for part in ["beginning", "end"] {
        let told = async { while events.recv().await != Ok(CoreEvent::File(all[0].hash)) {} };
        let told = tokio::time::timeout(Duration::from_secs(5), told).await;
        told.expect(part);
    }
    borya.choose_file(all[0].hash, Choice::Drop).await.unwrap();
    eventually("it is gone", || async {
        borya.file(all[0].hash) == FileState::Absent
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn download_goes_on_with_another_friend() {
    let (at_anya, at_borya, at_vika) = (Home::new(), Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    let vika = at_vika.join(&anya, "Вика").await;
    let dir = tempfile::tempdir().unwrap();
    let film = write(dir.path(), "кино.mkv", &noise(40 * MIB, 3));
    send(&anya, vec![film]).await;
    for core in [&borya, &vika] {
        eventually("the message", || async { files(core).await.len() == 1 }).await;
    }
    let film = files(&vika).await[0].hash;
    borya.choose_file(film, Choice::Asked).await.unwrap();
    arrives(&borya, film).await;
    borya.stop().await;

    vika.choose_file(film, Choice::Asked).await.unwrap();
    let mut had = 0;
    eventually("a part of it", || {
        if let FileState::Loading { come, size } = vika.file(film) {
            had = come;
            assert_eq!(size, 40 * MIB as u64);
        }
        async move { had > 0 }
    })
    .await;
    // Both at once: Anya is gone in the middle, and Vika has a new start.
    tokio::join!(anya.stop(), vika.stop());
    let borya = at_borya.open(&[]).await;
    let vika = at_vika.open(&[]).await;
    if vika.file(film) != FileState::Here {
        eventually("a look at the history", || async {
            vika.file(film) == FileState::Waiting
        })
        .await;
        vika.node().add_addr(borya.node().addr());
        eventually("it goes on", || async {
            match vika.file(film) {
                FileState::Loading { come, .. } => come >= had,
                state => state == FileState::Here,
            }
        })
        .await;
    }
    arrives(&vika, film).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn deleted_and_blocked_files_disappear() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let (anya, borya) = easy_going(&at_anya, &at_borya).await;
    let dir = tempfile::tempdir().unwrap();
    let secret = write(dir.path(), "секрет.txt", b"secret");
    send(&borya, vec![secret]).await;
    eventually("the message", || async { files(&anya).await.len() == 1 }).await;
    let secret = files(&anya).await[0].hash;
    arrives(&anya, secret).await;
    let id = messages(&borya).await.pop().unwrap().id;
    borya.delete(id).await.unwrap();
    for home in [&at_anya, &at_borya] {
        eventually("nothing is left", || async { stored(home) == 0 }).await;
    }

    let virus = write(dir.path(), "virus.txt", b"virus");
    send(&borya, vec![virus.clone()]).await;
    eventually("the message", || async { files(&anya).await.len() == 1 }).await;
    let hash = files(&anya).await[0].hash;
    arrives(&anya, hash).await;
    anya.block_file(hash).await.unwrap();
    for (core, home) in [(&anya, &at_anya), (&borya, &at_borya)] {
        eventually("nothing is left", || async { stored(home) == 0 }).await;
        assert!(files(core).await[0].blocked);
    }
    let channel = channel(&borya).await;
    let sent = borya.send_files(channel, "", None, vec![virus]).await;
    assert!(matches!(sent, Err(CoreError::FileBlocked)));
    for choice in [Choice::Keep, Choice::Asked] {
        let asked = borya.choose_file(hash, choice).await;
        assert!(matches!(asked, Err(CoreError::FileBlocked)));
    }
    eventually("nothing is left", || async { stored(&at_borya) == 0 }).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn old_files_make_room_for_new_ones() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let (anya, borya) = easy_going(&at_anya, &at_borya).await;
    borya.set_file_limit(2_500).await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut hashes = vec![];
    for n in 0..4 {
        let name = format!("{n}.bin");
        let path = write(dir.path(), &name, &noise(1_000, 10 + n));
        send(&anya, vec![path]).await;
        eventually("the message", || async {
            files(&borya)
                .await
                .first()
                .is_some_and(|file| file.name == name)
        })
        .await;
        hashes.push(files(&borya).await[0].hash);
        arrives(&borya, hashes[n as usize]).await;
    }
    let states = |core: &Core| {
        hashes
            .iter()
            .map(|hash| core.file(*hash))
            .collect::<Vec<_>>()
    };
    use FileState::{Absent, Here};
    eventually("two of them stay", || async {
        states(&borya) == [Absent, Absent, Here, Here]
    })
    .await;
    assert_eq!(states(&anya), [Here; 4], "she has sent them");
    assert_eq!((borya.files_size(), anya.files_size()), (2_000, 4_000));

    borya.set_file_limit(1_500).await.unwrap();
    eventually("less place, less files", || async {
        borya.files_size() == 1_000
    })
    .await;
    assert_eq!(states(&borya), [Absent, Absent, Absent, Here]);
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_files_are_not_sent() {
    let home = Home::new();
    let anya = home.create().await;
    let dir = tempfile::tempdir().unwrap();
    let small = write(dir.path(), "a.txt", b"a");
    let channel = channel(&anya).await;
    for (files, expected) in [
        (vec![small.clone(); 11], "at most 10 files"),
        (vec![small.clone(), dir.path().join("нет такого")], "a.txt"),
        (vec![dir.path().into()], "folder"),
    ] {
        let sent = anya.send_files(channel, "", None, files).await;
        assert!(sent.is_err(), "{expected}");
    }
    assert!(messages(&anya).await.is_empty());
    eventually("nothing is left", || async { stored(&home) == 0 }).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn files_stay_with_the_old_history() {
    let home = Home::new();
    let anya = home.create().await;
    let dir = tempfile::tempdir().unwrap();
    let photo = write(dir.path(), "дача.txt", "на память".as_bytes());
    send(&anya, vec![photo]).await;
    let hash = files(&anya).await[0].hash;
    anya.stop().await;

    let old_keys = home.keys.clone();
    let stranger = Home {
        dir: home.dir,
        keys: Arc::default(),
    };
    // Nobody answers at this link, so everything has to be as before.
    let joined = Core::join(stranger.config(&[]), &dead_link(), "Аня").await;
    assert!(joined.is_err());
    let home = Home {
        dir: stranger.dir,
        keys: old_keys,
    };
    let anya = home.open(&[]).await;
    assert_eq!(anya.file(hash), FileState::Here);

    // She leaves and founds another group in the same folder.
    anya.stop().await;
    let other = Home {
        dir: home.dir,
        keys: Arc::default(),
    };
    let new = Core::create(other.config(&[]), "Другая", "Аня")
        .await
        .unwrap();
    assert_eq!(new.file(hash), FileState::Absent);
    let old = other.dir.path().join("files-old-1");
    assert_eq!(std::fs::read_dir(old).unwrap().count(), 1);
}

/// An empty answer usually means that a friend does not have the file.
#[tokio::test(flavor = "multi_thread")]
async fn empty_file_comes_too() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let (anya, borya) = easy_going(&at_anya, &at_borya).await;
    let dir = tempfile::tempdir().unwrap();
    send(&anya, vec![write(dir.path(), "пусто.txt", b"")]).await;
    eventually("the message", || async { files(&borya).await.len() == 1 }).await;
    arrives(&borya, files(&borya).await[0].hash).await;
}

/// Waits until she asks what he has of a file.
async fn question(borya: &Stranger) -> SendStream {
    let asked = async {
        loop {
            let (send, mut recv) = borya.connection.accept_bi().await.unwrap();
            let mut len = [0; 4];
            recv.read_exact(&mut len).await.unwrap();
            let mut ask = vec![0; u32::from_le_bytes(len) as usize];
            recv.read_exact(&mut ask).await.unwrap();
            if let Some(Ask::Stock(_)) = Ask::decode(&ask) {
                return send;
            }
        }
    };
    let asked = tokio::time::timeout(Duration::from_secs(5), asked).await;
    asked.expect("she does not ask")
}

async fn has_nothing(mut question: SendStream) {
    question.write_all(&0u32.to_le_bytes()).await.unwrap();
    question.finish().unwrap();
}

/// A film that Anya wants to have, and Boris, who has lost it.
async fn lost_film() -> (Vec<super::voice::Friend>, Stranger, BlobHash) {
    let mut all = super::voice::friends(&["Аня", "Боря"]).await;
    let borya = all.pop().unwrap();
    let anya = &all[0].core;
    let dir = tempfile::tempdir().unwrap();
    let film = write(dir.path(), "кино.mkv", &noise(26 * MIB, 3));
    send(&borya.core, vec![film]).await;
    eventually("the message", || async { files(anya).await.len() == 1 }).await;
    let film = files(anya).await[0].hash;
    let borya = Stranger::instead_of(borya, anya).await;
    anya.choose_file(film, Choice::Asked).await.unwrap();
    (all, borya, film)
}

/// She looks through all files again, and for a moment sees nothing else.
async fn keep_busy(anya: &Core, film: BlobHash) {
    for _ in 0..2 {
        anya.choose_file(film, Choice::Asked).await.unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// The number of friends stays the same.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_calls_again_is_asked_again() {
    let (all, mut borya, film) = lost_film().await;
    let anya = &all[0].core;
    for _ in 0..3 {
        has_nothing(question(&borya).await).await;
        tokio::time::sleep(Duration::from_millis(400)).await;
        keep_busy(anya, film).await;
        borya = borya.calls_again(anya).await;
    }
    question(&borya).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_comes_when_the_others_had_nothing_is_asked() {
    let (all, mut borya, film) = lost_film().await;
    let anya = &all[0].core;
    // What she sees first is chance.
    for _ in 0..8 {
        let question = question(&borya).await;
        tokio::time::sleep(Duration::from_millis(400)).await;
        keep_busy(anya, film).await;
        has_nothing(question).await;
        tokio::time::sleep(Duration::from_millis(20)).await;
        borya = borya.calls_again(anya).await;
    }
    question(&borya).await;
}

/// The size of the film is only what a friend has said, and nobody knows
/// whether it ever comes.
#[tokio::test(flavor = "multi_thread")]
async fn old_files_stay_until_the_new_one_comes() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let (anya, borya) = easy_going(&at_anya, &at_borya).await;
    let dir = tempfile::tempdir().unwrap();
    send(&anya, vec![write(dir.path(), "old.txt", b"old")]).await;
    eventually("the message", || async { files(&borya).await.len() == 1 }).await;
    let old = files(&borya).await[0].hash;
    arrives(&borya, old).await;
    borya.set_automatic(Automatic::Nothing).await.unwrap();
    borya.set_file_limit(MIB as u64).await.unwrap();
    let film = write(dir.path(), "film.mkv", &noise(2 * MIB, 3));
    send(&anya, vec![film]).await;
    eventually("the film", || async {
        files(&borya).await[0].name == "film.mkv"
    })
    .await;
    let film = files(&borya).await[0].hash;
    anya.stop().await;

    borya.choose_file(film, Choice::Asked).await.unwrap();
    eventually("the wait", || async {
        borya.file(film) == FileState::Waiting
    })
    .await;
    assert_eq!(borya.file(old), FileState::Here);

    let _anya = at_anya.open(&[&borya]).await;
    arrives(&borya, film).await;
    eventually("the place", || async {
        borya.file(old) == FileState::Absent
    })
    .await;
}
