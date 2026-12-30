//! The album of the group.

use std::path::PathBuf;

use aravan_core::album::Album;
use aravan_core::files::{Automatic, Choice, FileState};
use aravan_core::net::SessionEnd;
use aravan_core::{Shot, Source};
use aravan_protocol::{StoryCard, Taken};

use super::files::{PHOTO, arrives, has, picture, send, stored, write};
use super::*;

/// The twentieth of June 2026, 15:30:12.
const TAKEN: Taken = Taken::Moment(1_781_969_412);

fn card(name: &str) -> StoryCard {
    StoryCard {
        name: name.into(),
        ..StoryCard::default()
    }
}

pub async fn album(core: &Core) -> Album {
    core.album().await.unwrap().unwrap()
}

async fn examine(core: &Core, path: PathBuf) -> Shot {
    core.examine(Source::Disk(path)).await.unwrap()
}

/// Puts it into the album with the date it has.
pub async fn add(core: &Core, path: PathBuf, story: Option<EventId>) -> EventId {
    let shot = examine(core, path).await;
    let added = core.add_photo(&shot, story, shot.facts.taken, true).await;
    added.unwrap()
}

pub async fn photos_come(core: &Core, count: usize) {
    eventually("the photos", || async {
        let album = core.album().await.unwrap();
        album.is_some_and(|album| album.photos.len() == count)
    })
    .await;
}

/// The names of the events and how many photos are in them, the last one is of
/// those that are in none.
fn contents(album: &Album) -> Vec<(&str, usize)> {
    let count = |story: Option<EventId>| {
        let photos = album.photos.iter();
        photos.filter(|photo| photo.story == story).count()
    };
    let stories = album.stories.iter();
    let mut all: Vec<_> = stories
        .map(|story| (&story.card.name[..], count(Some(story.id))))
        .collect();
    all.push(("", count(None)));
    all
}

#[tokio::test(flavor = "multi_thread")]
async fn photo_goes_to_a_friend_with_its_date() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    assert_eq!(anya.album().await.unwrap(), None);
    let missing = anya.add_story(card("Дача")).await;
    assert!(matches!(missing, Err(CoreError::NoStories)));

    let channel = anya.create_stories().await.unwrap();
    let dacha = anya.add_story(card(" Дача ")).await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let small = write(dir.path(), "дача.jpg", PHOTO);
    let shot = examine(&anya, small.clone()).await;
    assert_eq!((shot.facts.taken, &shot.name[..]), (TAKEN, "дача.jpg"));
    assert!(shot.preview.is_some());
    let first = anya.add_photo(&shot, Some(dacha), TAKEN, true).await;
    let first = first.unwrap();
    let large = picture(dir.path(), "IMG_20260621_101500.png");
    add(&anya, large, None).await;
    assert_eq!(std::fs::read(&small).unwrap(), PHOTO, "it is not ours");

    photos_come(&borya, 2).await;
    let there = album(&borya).await;
    assert_eq!(there.channel, channel);
    assert_eq!(contents(&there), [("Дача", 1), ("", 1)]);
    let [photo, large] = &there.photos[..] else {
        panic!("{there:?}")
    };
    assert_eq!((photo.id, photo.taken), (first, TAKEN));
    assert_eq!(photo.author, anya.user());
    // The day after that one, at a quarter past ten.
    assert_eq!(large.taken, Taken::Moment(1_782_036_900));
    assert_eq!(large.file.pixels, Some((1200, 800)));
    // Everybody has the small copies, whatever they say about the chat.
    assert_eq!(borya.automatic().await.unwrap(), Automatic::Nothing);
    arrives(&borya, large.file.preview.unwrap()).await;

    borya
        .choose_file(photo.file.hash, Choice::Asked)
        .await
        .unwrap();
    arrives(&borya, photo.file.hash).await;
    let shown = borya.show_file(photo.file.hash).await.unwrap().unwrap();
    assert!(has(PHOTO, b"PLACE") && !has(&shown, b"PLACE"));
}

#[tokio::test(flavor = "multi_thread")]
async fn cover_comes_to_a_friend() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    anya.create_stories().await.unwrap();
    let sea = anya.add_story(card("Море")).await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let large = std::fs::read(picture(dir.path(), "море.png")).unwrap();
    let junk = anya.set_cover(sea, b"MZ".to_vec(), None).await;
    assert!(matches!(junk, Err(CoreError::NotAPicture)), "{junk:?}");
    anya.set_cover(sea, large, None).await.unwrap();

    let cover = async |core: &Core| {
        let album = core.album().await.unwrap()?;
        album.stories.first()?.cover
    };
    eventually("the cover", || async { cover(&borya).await.is_some() }).await;
    let chosen = cover(&borya).await.unwrap().picture;
    arrives(&borya, chosen).await;
    let shown = borya.show_file(chosen).await.unwrap().unwrap();
    assert!(shown.len() <= 100 * 1024, "{}", shown.len());

    anya.drop_cover(sea).await.unwrap();
    eventually("no cover", || async { cover(&borya).await.is_none() }).await;
    eventually("no file", || async {
        borya.file(chosen) != FileState::Here && anya.file(chosen) != FileState::Here
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn place_stays_in_a_photo_if_the_person_wants() {
    let core = Home::new().create().await;
    core.create_stories().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let shot = examine(&core, write(dir.path(), "дача.jpg", PHOTO)).await;
    core.add_photo(&shot, None, TAKEN, false).await.unwrap();
    let hash = album(&core).await.photos[0].file.hash;
    let shown = core.show_file(hash).await.unwrap().unwrap();
    assert!(has(&shown, b"PLACE"));
}

#[tokio::test(flavor = "multi_thread")]
async fn same_file_in_chat_and_album_lies_once() {
    let home = Home::new();
    let core = home.create().await;
    core.create_stories().await.unwrap();
    let sea = core.add_story(card("Море")).await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let photo = picture(dir.path(), "море.png");
    send(&core, vec![photo.clone()]).await;
    let lying = stored(&home);

    let first = add(&core, photo.clone(), Some(sea)).await;
    let sent = messages(&core).await[0].files[0].clone();
    // It may also come from the chat.
    let shot = core.examine(Source::Here(sent.hash)).await.unwrap();
    assert_eq!(
        (&shot.name[..], shot.pixels),
        ("море.png", Some((1200, 800)))
    );
    core.add_photo(&shot, None, Taken::Unknown, true)
        .await
        .unwrap();
    // Nothing is said about a photo that is there already.
    let again = add(&core, photo, Some(sea)).await;
    assert_eq!(again, first);
    let there = album(&core).await;
    assert_eq!(contents(&there), [("Море", 1), ("", 1)]);
    assert!(there.photos.iter().all(|it| it.file.hash == sent.hash));
    assert_eq!(stored(&home), lying);

    // The message goes, and the photo stays.
    let message = messages(&core).await[0].id;
    core.delete(message).await.unwrap();
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert_eq!(core.file(sent.hash), FileState::Here);
    for photo in there.photos {
        core.delete_photo(photo.id).await.unwrap();
    }
    eventually("the files are gone", || async { stored(&home) == 0 }).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn film_from_the_chat_keeps_its_cover() {
    let core = Home::new().create().await;
    core.create_stories().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let film = include_bytes!("../../testdata/film.mp4");
    let film = write(dir.path(), "костёр.mp4", film);
    send(&core, vec![film.clone()]).await;
    let sent = messages(&core).await[0].files[0].clone();
    let shot = core.examine(Source::Here(sent.hash)).await.unwrap();
    assert_eq!(shot.facts.seconds, Some(1));
    assert_eq!(shot.preview.is_some(), sent.preview.is_some());
    core.add_photo(&shot, None, shot.facts.taken, true)
        .await
        .unwrap();
    let added = album(&core).await.photos.remove(0);
    assert_eq!((added.file.hash, added.seconds), (sent.hash, Some(1)));
    assert_eq!(added.file.preview.is_some(), sent.preview.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn program_is_not_a_photo() {
    let home = Home::new();
    let core = home.create().await;
    core.create_stories().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let refused = async |path: PathBuf| {
        let shot = core.examine(Source::Disk(path)).await;
        assert!(matches!(shot, Err(CoreError::NotAPhoto(_))), "{shot:?}");
    };
    refused(write(dir.path(), "море.jpg", b"MZ and a program")).await;
    refused(write(dir.path(), "море.scr", PHOTO)).await;
    refused(write(dir.path(), "песня.mp3", b"ID3\x04 and a song")).await;
    refused(write(dir.path(), "пусто.jpg", b"")).await;
    let folder = core.examine(Source::Disk(dir.path().into())).await;
    assert!(matches!(folder, Err(CoreError::BadFile(..))));

    // It was a photo when it was looked at.
    let photo = write(dir.path(), "дача.jpg", PHOTO);
    let shot = examine(&core, photo.clone()).await;
    std::fs::write(&photo, b"MZ and a program").unwrap();
    let changed = core.add_photo(&shot, None, TAKEN, true).await;
    assert!(matches!(changed, Err(CoreError::NotAPhoto(_))));
    std::fs::remove_file(&photo).unwrap();
    let gone = core.add_photo(&shot, None, TAKEN, true).await;
    assert!(matches!(gone, Err(CoreError::BadFile(..))));
    assert_eq!(album(&core).await.photos, []);
    eventually("nothing is left", || async { stored(&home) == 0 }).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_what_differs_in_photos_is_written() {
    let core = Home::new().create().await;
    core.create_stories().await.unwrap();
    let sea = core.add_story(card("Море")).await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let photo = add(&core, write(dir.path(), "дача.jpg", PHOTO), None).await;
    let written = async || {
        let have = core.node().journal(|journal| journal.have().clone()).await;
        have.unwrap()
    };
    let before = written().await;
    core.change_photos(vec![(photo, None, TAKEN)])
        .await
        .unwrap();
    core.change_story(sea, card("Море ")).await.unwrap();
    assert_eq!(written().await, before);

    let day = Taken::Day(20_000);
    core.change_photos(vec![(photo, Some(sea), day)])
        .await
        .unwrap();
    core.change_story(sea, card("Озеро")).await.unwrap();
    let there = album(&core).await;
    assert_eq!(contents(&there), [("Озеро", 1), ("", 0)]);
    assert_eq!(there.photos[0].taken, day);
    let unknown = vec![(sea, None, day)];
    let unknown = core.change_photos(unknown).await;
    assert!(matches!(unknown, Err(CoreError::Unknown)));

    core.delete_story(sea).await.unwrap();
    assert_eq!(contents(&album(&core).await), [("", 1)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_one_stories_can_be_made() {
    let at_borya = Home::new();
    let anya = Home::new().create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    let refused = borya.create_stories().await;
    assert!(is(&refused.unwrap_err(), Reject::NotAllowed));
    let first = anya.create_stories().await.unwrap();
    let again = anya.create_stories().await;
    assert!(matches!(again, Err(CoreError::StoriesExist)));
    let (usual, stories) = (ChannelLook::default(), ChannelKind::Stories);
    let again = anya.add_channel("Ещё", stories, usual).await;
    assert!(matches!(again, Err(CoreError::StoriesExist)));
    anya.delete_channel(first).await.unwrap();
    assert_ne!(anya.create_stories().await.unwrap(), first);
}

/// Both have made Stories while they did not see each other.
#[tokio::test(flavor = "multi_thread")]
async fn strays_move_once() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    anya.set_role(borya.user(), Role::Admin).await.unwrap();
    eventually("the role", || async {
        role_of(&borya, borya.user()).await == Some(Role::Admin)
    })
    .await;
    borya.stop().await;

    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str, seed| {
        let bytes = [PHOTO, &[seed]].concat();
        write(dir.path(), name, &bytes)
    };
    anya.create_stories().await.unwrap();
    let sea = anya.add_story(card("Море")).await.unwrap();
    add(&anya, file("море.jpg", 1), Some(sea)).await;
    let borya = at_borya.open(&[]).await;
    borya.create_stories().await.unwrap();
    let their_sea = borya.add_story(card("море")).await.unwrap();
    let hills = borya.add_story(card("Горы")).await.unwrap();
    borya.add_story(card("Пусто")).await.unwrap();
    add(&borya, file("море.jpg", 1), Some(their_sea)).await;
    add(&borya, file("волна.jpg", 2), Some(their_sea)).await;
    add(&borya, file("гора.jpg", 3), Some(hills)).await;
    add(&borya, file("кот.jpg", 4), None).await;
    assert_eq!(borya.gather_strays().await.unwrap(), 0);

    let addr = borya.node().addr();
    // Borya may call at the same moment, and one call is enough for both.
    let call = anya.node().dial(addr).await;
    assert!(
        matches!(call, Ok(()) | Err(SessionEnd::Duplicate)),
        "{call:?}"
    );
    eventually("the first album", || async {
        album(&borya).await.author == anya.user()
    })
    .await;
    assert_eq!(album(&borya).await.strays, 4);
    assert_eq!(borya.gather_strays().await.unwrap(), 4);
    let moved = [("Море", 2), ("Горы", 1), ("", 1)];
    let there = album(&borya).await;
    assert_eq!((contents(&there), there.strays), (moved.to_vec(), 0));
    let taken = there.photos.iter().all(|photo| photo.taken == TAKEN);
    assert!(taken);
    assert_eq!(borya.gather_strays().await.unwrap(), 0);
    photos_come(&anya, 4).await;
    assert_eq!(contents(&album(&anya).await), moved);
    for photo in there.photos {
        assert_eq!(borya.file(photo.file.hash), FileState::Here);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn window_hears_that_the_album_has_changed() {
    let core = Home::new().create().await;
    core.create_stories().await.unwrap();
    let mut events = core.subscribe();
    let mut heard = async |what: &str| {
        let mut album = 0;
        loop {
            // Files come and go by themselves.
            match tokio::time::timeout(Duration::from_millis(100), events.recv()).await {
                Ok(Ok(CoreEvent::Album)) => album += 1,
                Ok(Ok(CoreEvent::Files | CoreEvent::File(_))) => {}
                Ok(other) => panic!("{what}: {other:?}"),
                Err(_) => break,
            }
        }
        assert_eq!(album, 1, "{what}");
    };
    let sea = core.add_story(card("Море")).await.unwrap();
    heard("an event").await;
    let dir = tempfile::tempdir().unwrap();
    let photo = add(&core, write(dir.path(), "дача.jpg", PHOTO), None).await;
    heard("a photo").await;
    let moved = vec![(photo, Some(sea), TAKEN)];
    core.change_photos(moved).await.unwrap();
    heard("a move").await;
    core.delete_story(sea).await.unwrap();
    heard("the end of an event").await;
    core.delete_photo(photo).await.unwrap();
    heard("the end of a photo").await;
}
