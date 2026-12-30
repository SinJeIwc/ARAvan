//! The album: what the window hears about it, and batches of photos.

use std::path::Path;

use aravan_protocol::{StoryCard, Taken};
use aravan_ui::link::{Adding, Album, Chosen, Delivery, NewCover, PhotoChange, Shot, Where};

use super::files::{png, write};
use super::*;

const DAY: i32 = 20_624;

/// Those that were made on the twentieth of June, minute by minute.
fn photos(home: &Home, count: u32) -> Vec<PathBuf> {
    let photo = |n| write(home, &format!("IMG_20260620_15{n:02}00.png"), &png(8 + n));
    (0..count).map(photo).collect()
}

fn card(name: &str) -> StoryCard {
    StoryCard {
        name: name.into(),
        ..StoryCard::default()
    }
}

async fn album(link: &mut Link, is_wanted: impl Fn(&Album) -> bool) -> Arc<Album> {
    hear(link, |update| match update {
        Update::Album(Some(album)) if is_wanted(&album) => Some(album),
        _ => None,
    })
    .await
}

/// Waits until all of them have been looked at.
async fn shots(link: &mut Link) -> Vec<Shot> {
    let mut all = vec![];
    let mut seen = hear(link, |update| match update {
        Update::Shots { shots, left } => {
            all.extend(shots);
            (left == 0).then(|| std::mem::take(&mut all))
        }
        _ => None,
    })
    .await;
    seen.sort_by_key(|shot| shot.id);
    seen
}

async fn added(link: &mut Link) -> Adding {
    hear(link, |update| match update {
        Update::Adding(adding) if adding.is_over() => Some(adding),
        _ => None,
    })
    .await
}

fn chosen(shots: &[Shot], to: Where) -> Vec<Chosen> {
    let chosen = shots.iter().map(|shot| Chosen {
        shot: shot.id,
        to,
        taken: shot.taken,
    });
    chosen.collect()
}

fn add(link: &Link, stories: Vec<StoryCard>, shots: Vec<Chosen>) {
    order(
        link,
        Command::AddShots {
            stories,
            shots,
            wash: true,
        },
    );
}

/// A group with an empty album.
async fn with_stories(home: &Home) -> (Program, Link) {
    let program = start(home, &[]);
    let mut link = program.engine.attach();
    create(&link);
    group(&mut link).await;
    order(&link, Command::MakeStories);
    album(&mut link, |_| true).await;
    (program, link)
}

#[tokio::test(flavor = "multi_thread")]
async fn stories_open_when_they_are_made() {
    let home = Home::new();
    let program = start(&home, &[]);
    let mut link = program.engine.attach();
    create(&link);
    let none = hear(&mut link, |update| match update {
        Update::Album(album) => Some(album.is_none()),
        _ => None,
    });
    assert!(none.await);
    order(&link, Command::MakeStories);
    let made = album(&mut link, |_| true).await;
    let shown = hear(&mut link, |update| match update {
        Update::Show(channel) => Some(channel),
        _ => None,
    });
    assert_eq!(shown.await, made.channel);
    order(&link, Command::MakeStories);
    let trouble = hear(&mut link, |update| match update {
        Update::Failed { text, .. } => Some(text),
        _ => None,
    });
    assert!(trouble.await.contains("уже есть"));
    order(&link, Command::AddStory(card("Море")));
    let story = album(&mut link, |album| !album.stories.is_empty()).await;
    let shown = hear(&mut link, |update| match update {
        Update::ShowStory(story) => Some(story),
        _ => None,
    });
    assert_eq!(shown.await, story.stories[0].id);
}

#[tokio::test(flavor = "multi_thread")]
async fn event_gets_a_cover_and_loses_it() {
    let home = Home::new();
    let (_program, mut link) = with_stories(&home).await;
    order(&link, Command::AddStory(card("Море")));
    let made = album(&mut link, |album| !album.stories.is_empty()).await;
    let story = made.stories[0].id;
    let set = |link: &Link, picture: &[u8]| {
        let picture = picture.to_vec();
        let cover = Some(NewCover {
            picture,
            photo: None,
        });
        order(link, Command::SetCover { story, cover });
    };
    set(&link, &png(40));
    let covered = album(&mut link, |album| album.stories[0].cover.is_some()).await;
    let cover = covered.stories[0].cover.unwrap();
    assert_eq!(cover.photo, None);
    order(&link, Command::See(cover.picture));
    let seen = hear(&mut link, |update| match update {
        Update::Seen { picture, bytes } => (picture == cover.picture).then_some(bytes),
        _ => None,
    });
    assert!(seen.await.is_some());

    set(&link, b"not a picture");
    let trouble = hear(&mut link, |update| match update {
        Update::Failed { text, .. } => Some(text),
        _ => None,
    });
    assert_eq!(trouble.await, "Это не похоже на картинку.");
    order(&link, Command::SetCover { story, cover: None });
    album(&mut link, |album| album.stories[0].cover.is_none()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn batch_makes_its_events_first() {
    let home = Home::new();
    let (_program, mut link) = with_stories(&home).await;
    order(&link, Command::Examine(photos(&home, 3)));
    let shots = shots(&mut link).await;
    assert_eq!(shots.len(), 3);
    let noon = i64::from(DAY) * 86_400 + 15 * 3600;
    assert_eq!(shots[1].taken, Taken::Moment(noon + 60));
    assert!(shots.iter().all(|shot| shot.trouble.is_none()));
    assert!(shots.iter().all(|shot| shot.preview.is_some()));

    let mut batch = chosen(&shots[..2], Where::New(1));
    batch.extend(chosen(&shots[2..], Where::Nowhere));
    batch[0].taken = Taken::Day(DAY - 1);
    add(&link, vec![card("Горы"), card("Море")], batch);
    let end = added(&mut link).await;
    assert_eq!((end.all, end.done, end.failed), (3, 3, 0));
    let album = album(&mut link, |album| album.photos.len() == 3).await;
    let names: Vec<_> = album.stories.iter().map(|it| &*it.card.name).collect();
    assert_eq!(names, ["Горы", "Море"]);
    let sea = Some(album.stories[1].id);
    let lie: Vec<_> = album.photos.iter().map(|photo| photo.story).collect();
    assert_eq!(lie, [sea, sea, None]);
    assert_eq!(album.photos[0].taken, Taken::Day(DAY - 1));
    assert!(
        album
            .photos
            .iter()
            .all(|photo| photo.file.picture.is_some())
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn one_bad_file_does_not_stop_the_batch() {
    let home = Home::new();
    let (_program, mut link) = with_stories(&home).await;
    let mut paths = photos(&home, 3);
    paths.push(write(&home, "заметки.txt", b"some words"));
    order(&link, Command::Examine(paths.clone()));
    let shots = shots(&mut link).await;
    let bad: Vec<_> = shots.iter().filter(|shot| shot.trouble.is_some()).collect();
    assert_eq!(bad.len(), 1);
    assert_eq!(bad[0].name, "заметки.txt");
    // Somebody takes the memory card out.
    std::fs::remove_file(&paths[1]).unwrap();
    add(&link, vec![], chosen(&shots, Where::Nowhere));
    let end = added(&mut link).await;
    assert_eq!((end.all, end.done, end.failed), (3, 2, 1));
    assert!(end.troubles[0].contains("IMG_20260620_150100.png"));
    album(&mut link, |album| album.photos.len() == 2).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn closed_window_does_not_stop_the_batch() {
    let home = Home::new();
    let (program, mut link) = with_stories(&home).await;
    order(&link, Command::Examine(photos(&home, 12)));
    let shots = shots(&mut link).await;
    add(&link, vec![card("Море")], chosen(&shots, Where::New(0)));
    drop(link);
    let mut link = program.engine.attach();
    let album = album(&mut link, |album| album.photos.len() == 12).await;
    assert!(album.photos.iter().all(|photo| photo.story.is_some()));
}

/// What was looked at for one window is nothing to another.
#[tokio::test(flavor = "multi_thread")]
async fn forgotten_shots_are_not_added() {
    let home = Home::new();
    let (_program, mut link) = with_stories(&home).await;
    order(&link, Command::Examine(photos(&home, 2)));
    let old = shots(&mut link).await;
    order(&link, Command::ForgetShots);
    add(&link, vec![card("Море")], chosen(&old, Where::New(0)));
    order(&link, Command::AddStory(card("Горы")));
    let shown = hear(&mut link, |update| match update {
        Update::Adding(_) => panic!("there is nothing to add"),
        Update::ShowStory(story) => Some(story),
        _ => None,
    });
    shown.await;
}

#[tokio::test(flavor = "multi_thread")]
async fn folder_means_what_is_in_it() {
    let home = Home::new();
    let (_program, mut link) = with_stories(&home).await;
    let folder = home.dir.path().join("Море");
    std::fs::create_dir_all(folder.join("ещё")).unwrap();
    for (n, path) in photos(&home, 2).into_iter().enumerate() {
        std::fs::rename(path, folder.join(format!("{n}.png"))).unwrap();
    }
    order(&link, Command::Examine(vec![folder]));
    let names: Vec<_> = shots(&mut link)
        .await
        .into_iter()
        .map(|it| it.name)
        .collect();
    assert_eq!(names, ["0.png", "1.png"]);
}

async fn put(core: &Core, path: &Path, story: Option<EventId>) -> EventId {
    let shot = core.examine(aravan_core::Source::Disk(path.into())).await;
    let shot = shot.unwrap();
    let taken = shot.facts.taken;
    core.add_photo(&shot, story, taken, true).await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn friend_hears_about_a_batch_once() {
    let (home, table) = (Home::new(), Home::new());
    let (mut program, mut link, borya, channel) = two_friends(&home).await;
    borya.create_stories().await.unwrap();
    let story = borya.add_story(card("Море")).await.unwrap();
    for path in photos(&table, 5) {
        put(&borya, &path, Some(story)).await;
    }
    album(&mut link, |album| album.photos.len() == 5).await;
    let photos = notice(&mut program).await;
    assert_eq!(photos.about, Subject::Photos);
    assert_eq!((&*photos.author, &*photos.channel_name), ("Боря", "Море"));
    // Everything that comes now is about something else.
    borya.send(channel, "смотрите", None).await.unwrap();
    let words = notice(&mut program).await;
    assert_eq!((words.about, &*words.text), (Subject::Words, "смотрите"));
}

/// A part of them may have been deleted a moment ago.
#[tokio::test(flavor = "multi_thread")]
async fn photo_is_deleted_with_all_its_copies() {
    let home = Home::new();
    let (_program, mut link) = with_stories(&home).await;
    let two = photos(&home, 2);
    let paths = vec![two[0].clone(), two[0].clone(), two[1].clone()];
    order(&link, Command::Examine(paths));
    let shots = shots(&mut link).await;
    let mut batch = chosen(&shots, Where::Nowhere);
    batch[0].to = Where::New(0);
    add(&link, vec![card("Море")], batch);
    let three = album(&mut link, |album| album.photos.len() == 3).await;
    let [first, second, gone] = [0, 1, 2].map(|n| three.photos[n].id);
    order(&link, Command::DeletePhotos(vec![gone]));
    order(
        &link,
        Command::ChangePhotos(vec![PhotoChange {
            photo: second,
            story: three.photos[0].story,
            taken: three.photos[0].taken,
        }]),
    );
    let one = album(&mut link, |album| album.photos.len() == 1).await;
    let photo = &one.photos[0];
    assert_eq!(photo.id, first);
    assert_eq!(photo.copies, [(second, photo.author)]);
    order(&link, Command::DeletePhotos(vec![gone, first, second]));
    album(&mut link, |album| album.photos.is_empty()).await;
}

/// Whoever looks at the album has seen what comes to it.
#[tokio::test(flavor = "multi_thread")]
async fn open_album_is_read() {
    let (home, table) = (Home::new(), Home::new());
    let (mut program, mut link, borya, channel) = two_friends(&home).await;
    borya.create_stories().await.unwrap();
    let photos = photos(&table, 2);
    put(&borya, &photos[0], None).await;
    let (mut stories, mut is_counted) = (None, false);
    let stories = hear(&mut link, |update| {
        match update {
            Update::Album(Some(album)) if album.photos.len() == 1 => stories = Some(album.channel),
            Update::Unread(unread) => is_counted |= unread.values().any(|it| it.messages == 1),
            _ => {}
        }
        stories.filter(|_| is_counted)
    });
    let stories = stories.await;
    order(&link, Command::Look(Some(stories)));
    assert_eq!(unread(&mut link).await, 0);
    assert_eq!(notice(&mut program).await.about, Subject::Photos);
    put(&borya, &photos[1], None).await;
    album(&mut link, |album| album.photos.len() == 2).await;
    borya.send(channel, "ну как", None).await.unwrap();
    // The photo would have been counted as well.
    assert_eq!(unread(&mut link).await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn window_knows_where_photos_are() {
    let (home, table) = (Home::new(), Home::new());
    let (_program, mut link, borya, _) = two_friends(&home).await;
    borya.create_stories().await.unwrap();
    put(&borya, &photos(&table, 1)[0], None).await;
    let (mut photo, mut files) = (None, HashMap::new());
    let here = hear(&mut link, |update| {
        match update {
            Update::Files(news) => files.extend(news),
            Update::Album(Some(album)) => {
                let known = album.photos.iter().map(|photo| photo.file.hash);
                let mut known = known.filter(|file| files.contains_key(file));
                assert_eq!(known.clone().count(), album.photos.len());
                photo = known.next();
            }
            _ => {}
        }
        photo.filter(|photo| files[photo] == Delivery::Here)
    });
    let hash = here.await;
    // Once, on a busy computer, nobody had it yet: a friend may still be
    // looking through the photos or calling again.
    let commands = link.commands.clone();
    let ask = || assert!(commands.send(Command::AskKeepers(hash)).is_ok());
    ask();
    let by = hear(&mut link, |update| match update {
        Update::Keepers { file, by } if file == hash && by.is_empty() => {
            ask();
            None
        }
        Update::Keepers { file, by } => (file == hash).then_some(by),
        _ => None,
    });
    assert_eq!(by.await, [borya.user()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn event_is_saved_into_a_folder() {
    let home = Home::new();
    let (_program, mut link) = with_stories(&home).await;
    order(&link, Command::Examine(photos(&home, 3)));
    let shots = shots(&mut link).await;
    let mut batch = chosen(&shots[..2], Where::New(0));
    batch.extend(chosen(&shots[2..], Where::Nowhere));
    add(&link, vec![card("Море: август?")], batch);
    let album = album(&mut link, |album| album.photos.len() == 3).await;
    let folder = home.downloads();
    std::fs::create_dir_all(&folder).unwrap();
    for name in ["Море_ август_", "Море_ август_ (2)"] {
        let story = Some(album.stories[0].id);
        let folder = folder.clone();
        order(&link, Command::SaveStory { story, folder });
        let saved = hear(&mut link, |update| match update {
            Update::StorySaved {
                folder,
                saved,
                absent,
            } => Some((folder, saved, absent)),
            _ => None,
        });
        assert_eq!(saved.await, (name.to_string(), 2, 0));
        let files = std::fs::read_dir(home.downloads().join(name)).unwrap();
        assert_eq!(files.count(), 2);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn window_settles_where_the_album_lives() {
    let home = Home::new();
    let (_program, mut link) = with_stories(&home).await;
    order(&link, Command::Examine(photos(&home, 1)));
    let shots = shots(&mut link).await;
    add(&link, vec![], chosen(&shots, Where::Nowhere));
    added(&mut link).await;
    let mut space = async |command| {
        order(&link, command);
        hear(&mut link, |update| match update {
            Update::Space(space) => Some(space),
            _ => None,
        })
        .await
    };
    let mut first = space(Command::AskSpace).await;
    while first.album.taken == 0 {
        // Nobody has looked at the files yet.
        tokio::time::sleep(Duration::from_millis(20)).await;
        first = space(Command::AskSpace).await;
    }
    assert!(first.washes && first.album.originals);
    assert_eq!(first.taken, 0, "there is nothing in the chat");
    let small = space(Command::KeepOriginals(false)).await;
    assert!(!small.album.originals && small.washes);
    assert!(!space(Command::Wash(false)).await.washes);
}
