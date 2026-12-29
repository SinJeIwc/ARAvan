//! The shared album: how it begins and where it stands in the window.

mod common;

use std::collections::HashMap;

use aravan_protocol::{ChannelId, Right, Rights, Taken};
use aravan_ui::link::{Album, Command, Delivery, Photo, PhotoChange, Shape, Standing, Update};
use common::album::{
    ALBUM, AUGUST, HOUR, album, august, four, frame, open_all, open_with, photo, photo_id, story,
    story_id, taken, with_rights,
};
use common::{BORYA, Desk, ME, VASYA, channel_id, group, id, open_group, tab, unread, user};
use gpui_kit::TestAppContext;

const TALK: usize = 0;
const SPECIAL: usize = 2;

fn seaside() -> Album {
    album(vec![story(1, "Море")], vec![photo(1, BORYA, 1)])
}

fn makes_stories(desk: &mut Desk) -> usize {
    let orders = desk.orders().into_iter();
    let made = orders.filter(|order| matches!(order, Command::MakeStories));
    made.count()
}

/// The last thing that is said to be read.
fn reads(desk: &mut Desk) -> Option<Option<ChannelId>> {
    let orders = desk.orders().into_iter().rev();
    let mut looks = orders.filter_map(|order| match order {
        Command::Look(channel) => Some(channel),
        _ => None,
    });
    looks.next()
}

#[gpui_kit::test]
fn special_is_offered_beside_a_channel(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.resize(1200., 900.);
    for presses_enter in [false, true] {
        desk.click("new-channel");
        desk.settle();
        desk.write("Кино");
        desk.click(("kind", SPECIAL));
        desk.settle();
        assert_eq!(desk.label("sign").as_deref(), Some("Истории"));
        assert_eq!(desk.label("scenery").as_deref(), Some("Барханы"));
        assert!(desk.see("name-field").is_none(), "it has a name");
        assert!(desk.see(("icon", 0usize)).is_none());

        desk.click(("kind", TALK));
        desk.settle();
        assert_eq!(desk.label("sign").as_deref(), Some("Кино"), "it is kept");
        assert_eq!(desk.label("scenery").as_deref(), Some("Море"));

        desk.click(("kind", SPECIAL));
        desk.settle();
        match presses_enter {
            true => desk.press("enter"),
            false => desk.click("done"),
        }
        desk.settle();
        assert_eq!(makes_stories(&mut desk), 1);
        assert!(desk.see("board").is_none());
    }
}

#[gpui_kit::test]
fn second_stories_are_not_offered(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, album(vec![], vec![]));
    desk.click("new-channel");
    desk.settle();
    desk.click(("kind", SPECIAL));
    desk.settle();
    let done = desk.see("done").unwrap();
    assert_eq!(
        done.label().map(ToString::to_string).as_deref(),
        Some("Уже есть")
    );
    assert_eq!(done.disabled(), Some(true));
    desk.press("enter");
    desk.settle();
    assert_eq!(makes_stories(&mut desk), 0);
}

#[gpui_kit::test]
fn stories_stand_above_the_channels(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    assert!(desk.see("stories").is_none());
    desk.hear(Update::Album(Some(seaside().into())));
    let top = |desk: &mut Desk, id: gpui_kit::ElementId| desk.see(id).unwrap().bounds().top();
    let row = top(&mut desk, "stories".into());
    assert!(row < top(&mut desk, id("channel", [1; 32])));

    let count = id("unread", [ALBUM; 32]);
    assert!(desk.see(count.clone()).is_none());
    desk.hear(Update::Unread(HashMap::from([(
        channel_id(ALBUM),
        unread(3),
    )])));
    assert_eq!(desk.label(count).as_deref(), Some("3"));

    desk.orders();
    desk.click("stories");
    desk.settle();
    assert!(desk.see("album").is_some());
    assert!(desk.see("chat").is_none());
    assert!(desk.see("mark").is_none(), "no channel is open");
    assert_eq!(reads(&mut desk), Some(Some(channel_id(ALBUM))));

    // The program shows it as well, such as after a click on a notice.
    desk.click(id("channel", [1; 32]));
    desk.settle();
    assert!(desk.see("album").is_none());
    desk.hear(Update::Show(channel_id(ALBUM)));
    assert!(desk.see("album").is_some());
}

#[gpui_kit::test]
fn stories_give_way_to_a_channel(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, seaside());
    desk.click("stories");
    desk.settle();

    // The settings lie over them, and they are there again after that.
    desk.open_tab(tab::ME);
    assert!(desk.see("album").is_none());
    assert_eq!(reads(&mut desk), Some(None));
    desk.click("close-options");
    desk.settle();
    assert!(desk.see("album").is_some());

    // It is the channel that was open before.
    desk.click(id("channel", [1; 32]));
    desk.settle();
    assert!(desk.see("album").is_none());
    assert_eq!(reads(&mut desk), Some(Some(channel_id(1))));
    desk.write("привет");
    assert_eq!(desk.field(), "привет");

    // An admin deletes them while they are before the eyes.
    desk.click("stories");
    desk.settle();
    desk.hear(Update::Album(None));
    assert!(desk.see("album").is_none());
    assert!(desk.see("stories").is_none());
    desk.write(", друзья");
    assert_eq!(desk.field(), "привет, друзья");
}

#[gpui_kit::test]
fn empty_stories_invite_to_begin(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, album(vec![], vec![]));
    desk.click("stories");
    desk.settle();
    assert!(desk.see("album-empty").is_some());
    assert!(desk.see("add-photos").is_some());
    assert!(desk.see("new-story").is_some());

    // Whoever may not make events still adds photos.
    let mut group = group();
    group.can = Rights::of(&[Right::Invite]);
    desk.hear(Update::Group(group.clone()));
    assert!(desk.see("add-photos").is_some());
    assert!(desk.see("new-story").is_none());
    group.standing = Standing::Suspended;
    desk.hear(Update::Group(group));
    assert!(desk.see("add-photos").is_none());

    desk.hear(Update::Album(Some(seaside().into())));
    assert!(desk.see("album-empty").is_none());
}

// ---------- the wall and the viewer ----------

/// The album without some of its photos.
fn without(gone: &[u8]) -> Album {
    let mut album = four();
    album
        .photos
        .retain(|photo| !gone.iter().any(|n| photo.id == photo_id(*n)));
    album
}

fn viewed(desk: &mut Desk) -> String {
    desk.label("viewer").expect("nothing is viewed")
}

#[gpui_kit::test]
fn album_opens_a_photo_and_goes_on(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, four());
    open_all(&mut desk);
    desk.orders();
    desk.click(frame(1));
    desk.settle();
    assert_eq!(viewed(&mut desk), "Картинка «IMG_1.jpg»");
    // From the last day to the first one, and those without a day at the end.
    assert_eq!(desk.label("viewer-where").unwrap(), "2 из 4");
    assert_eq!(
        desk.label("viewer-when").unwrap(),
        august("3 августа, 10:00, «Море»")
    );
    let whole = photo(1, ME, 1).file.hash;
    let orders = desk.orders();
    let asks = |order: &Command| matches!(order, Command::See(file) if *file == whole);
    assert!(orders.iter().any(asks), "the photo itself is wanted");
    // Until then it is small, and on a small disk it does not come by itself.
    let fetches = |order: &Command| matches!(order, Command::Fetch(file) if *file == whole);
    assert!(orders.iter().any(fetches));

    let mut seen = vec![];
    while desk.see("viewer-next").is_some() {
        desk.press("right");
        desk.settle();
        seen.push(viewed(&mut desk));
    }
    assert_eq!(seen, ["Картинка «IMG_2.jpg»", "Картинка «IMG_3.jpg»"]);
    assert_eq!(desk.label("viewer-when").unwrap(), "без даты, «Море»");
    desk.press("escape");
    desk.settle();
    assert!(desk.see("viewer").is_none());
    assert!(desk.see("album").is_some(), "they stay where they were");
}

#[gpui_kit::test]
fn foreign_photo_is_not_offered_to_delete(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, four());
    open_all(&mut desk);
    desk.click(frame(1));
    for (rights, foreign) in [
        (&[][..], [false, false]),
        (&[Right::MakeStories], [true, false]),
        (&[Right::Clean], [false, true]),
    ] {
        desk.hear(with_rights(rights));
        let offered = |desk: &mut Desk| {
            ["viewer-change", "viewer-delete"].map(|button| desk.see(button).is_some())
        };
        assert_eq!(viewed(&mut desk), "Картинка «IMG_1.jpg»");
        assert_eq!(offered(&mut desk), [true, true], "it is ours");
        desk.press("right");
        desk.settle();
        assert_eq!(offered(&mut desk), foreign, "{rights:?}");
        desk.press("left");
        desk.settle();
    }
}

#[gpui_kit::test]
fn deleted_photo_gives_way_to_the_next(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, four());
    open_all(&mut desk);
    desk.click(frame(1));
    desk.settle();
    desk.click("viewer-delete");
    desk.settle();
    assert_eq!(desk.label("question").unwrap(), "Удалить этот снимок?");
    desk.orders();
    desk.click("ok");
    desk.settle();
    let orders = desk.orders();
    let deletes = |order: &Command| matches!(order, Command::DeletePhotos(photos) if *photos == [photo_id(1)]);
    assert!(orders.iter().any(deletes));

    desk.hear(Update::Album(Some(without(&[1]).into())));
    assert_eq!(viewed(&mut desk), "Картинка «IMG_2.jpg»");
    assert_eq!(desk.label("viewer-where").unwrap(), "2 из 3");
    // The keys are for the viewer again.
    desk.press("right");
    desk.settle();
    assert_eq!(viewed(&mut desk), "Картинка «IMG_3.jpg»");
    // The last one gives way to the one before it.
    desk.hear(Update::Album(Some(without(&[1, 3]).into())));
    assert_eq!(viewed(&mut desk), "Картинка «IMG_2.jpg»");
    desk.hear(Update::Album(Some(without(&[1, 2, 3, 4]).into())));
    assert!(desk.see("viewer").is_none());
    assert!(desk.see("album").is_some());
}

/// Two friends have the same photo from a common chat.
#[gpui_kit::test]
fn copy_of_a_friend_stays_when_ours_is_deleted(cx: &mut TestAppContext) {
    let copy = |n, author| (photo_id(n), user(author));
    // Whose it is, who else has added it, and what goes when we delete it.
    let cases = [
        (ME, vec![copy(2, BORYA), copy(3, ME)], vec![1, 3], true),
        (BORYA, vec![copy(2, ME)], vec![2], true),
        (ME, vec![copy(2, ME)], vec![1, 2], false),
    ];
    let mut desk = open_with(cx, album(vec![story(1, "Море")], vec![photo(1, ME, 1)]));
    desk.hear(with_rights(&[]));
    open_all(&mut desk);
    for (author, copies, gone, stays) in cases {
        let photos = vec![Photo {
            copies,
            ..photo(1, author, 1)
        }];
        let album = album(vec![story(1, "Море")], photos);
        desk.hear(Update::Album(Some(album.into())));
        desk.click(frame(1));
        desk.settle();
        desk.click("viewer-delete");
        desk.settle();
        let about = desk.label("question-about").unwrap();
        assert_eq!(about.contains("останется"), stays, "{about}");
        desk.orders();
        desk.click("ok");
        let deleted = desk.orders().into_iter().find_map(|order| match order {
            Command::DeletePhotos(photos) => Some(photos),
            _ => None,
        });
        assert_eq!(
            deleted.unwrap(),
            gone.into_iter().map(photo_id).collect::<Vec<_>>()
        );
        desk.press("escape");
        desk.settle();
    }
}

/// A friend cannot be made to agree with another date, so there is nothing to
/// change until the photo that is shown may be changed.
#[gpui_kit::test]
fn photo_is_changed_with_all_its_copies(cx: &mut TestAppContext) {
    let shared = |author, copy| Photo {
        copies: vec![(photo_id(2), user(copy)), (photo_id(3), user(ME))],
        ..photo(1, author, 1)
    };
    let one = |photo| album(vec![story(1, "Море")], vec![photo]);
    let mut desk = open_with(cx, one(shared(ME, BORYA)));
    desk.hear(with_rights(&[]));
    open_all(&mut desk);
    desk.click(frame(1));
    desk.settle();
    desk.click("viewer-change");
    desk.settle();
    desk.write("4 августа 2026, 18:20");
    desk.orders();
    desk.click("done");
    desk.settle();
    let changed = desk.orders().into_iter().find_map(|order| match order {
        Command::ChangePhotos(changes) => Some(changes),
        _ => None,
    });
    let changed: Vec<_> = changed.unwrap().iter().map(|change| change.photo).collect();
    assert_eq!(changed, [photo_id(1), photo_id(3)]);
    desk.hear(Update::Album(Some(one(shared(BORYA, BORYA)).into())));
    desk.settle();
    assert!(desk.see("viewer-change").is_none());
    assert!(desk.see("viewer-delete").is_some());
}

#[gpui_kit::test]
fn date_and_event_of_a_photo_can_be_changed(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, four());
    open_all(&mut desk);
    desk.click(frame(3));
    desk.settle();
    desk.click("viewer-change");
    desk.settle();
    let field = desk.see("taken").unwrap();
    assert_eq!(field.value().unwrap_or_default(), "", "nobody knows it");
    desk.write("33.08.2026");
    assert!(desk.see("wrong-date").is_some());
    assert_eq!(desk.see("done").unwrap().disabled(), Some(true));
    desk.press("secondary-a");
    desk.write("4 августа 2026, 18:20");
    assert!(desk.see("wrong-date").is_none());
    desk.click(("photo-story", 1usize));
    desk.orders();
    desk.click("done");
    desk.settle();
    let changes = desk.orders().into_iter().find_map(|order| match order {
        Command::ChangePhotos(changes) => Some(changes),
        _ => None,
    });
    let taken = Taken::Moment(i64::from(AUGUST + 1) * 24 * HOUR + 18 * HOUR + 1_200);
    let change = PhotoChange {
        photo: photo_id(3),
        story: Some(story_id(2)),
        taken,
    };
    assert_eq!(changes.unwrap(), [change]);
    desk.press("left");
    desk.settle();
    assert_eq!(viewed(&mut desk), "Картинка «IMG_2.jpg»", "it has the keys");
}

fn film(n: u8) -> Photo {
    let mut film = taken(AUGUST, 11 * HOUR, photo(n, BORYA, 1));
    film.file.name = format!("MVI_{n}.mp4");
    film.file.picture = film.file.picture.map(|shape| Shape {
        plays: true,
        ..shape
    });
    film.seconds = Some(74);
    film
}

/// Films are large, so they come only to those who want them.
#[gpui_kit::test]
fn film_says_who_keeps_it(cx: &mut TestAppContext) {
    let film = film(5);
    let hash = film.file.hash;
    let mut desk = open_with(cx, album(vec![story(1, "Море")], vec![film]));
    desk.hear(Update::Files(vec![(hash, Delivery::Absent)]));
    open_all(&mut desk);
    let asked = |desk: &mut Desk| {
        let orders = desk.orders().into_iter();
        let asked = orders.filter(|order| matches!(order, Command::AskKeepers(it) if *it == hash));
        asked.count()
    };
    assert_eq!(asked(&mut desk), 1);
    assert_eq!(desk.label(id("length", photo_id(5).0)).unwrap(), "1:14");
    let only = id("only", photo_id(5).0);
    assert!(desk.see(only.clone()).is_none(), "nobody has answered yet");
    let kept = |desk: &mut Desk, by: &[u8]| {
        desk.hear(Update::Keepers {
            file: hash,
            by: by.iter().map(|n| user(*n)).collect(),
        });
    };
    kept(&mut desk, &[BORYA, VASYA]);
    assert!(desk.see(only.clone()).is_none(), "it will not be lost");
    kept(&mut desk, &[BORYA]);
    assert_eq!(desk.label(only.clone()).unwrap(), "хранит только Боря");
    assert_eq!(asked(&mut desk), 0, "once is enough");

    desk.click(frame(5));
    desk.settle();
    desk.orders();
    desk.click("viewer-keep");
    let keeps = |order: &Command| matches!(order, Command::Keep(it) if *it == hash);
    assert!(desk.orders().iter().any(keeps));
    desk.press("escape");
    desk.hear(Update::Files(vec![(hash, Delivery::Here)]));
    assert_eq!(asked(&mut desk), 1, "now we have it too");
    kept(&mut desk, &[BORYA]);
    assert!(desk.see(only.clone()).is_none());
    kept(&mut desk, &[]);
    assert_eq!(desk.label(only.clone()).unwrap(), "хранишь только ты");

    let mut alone = group();
    alone.people[1].online = false;
    for (people, times) in [(alone.clone(), 1), (alone, 0), (group(), 1)] {
        desk.hear(Update::Group(people));
        assert_eq!(asked(&mut desk), times, "somebody else may have it");
        assert!(desk.see(only.clone()).is_some(), "the sign does not blink");
    }
    kept(&mut desk, &[BORYA]);
    assert!(desk.see(only).is_none());
}

#[gpui_kit::test]
fn strays_are_offered_to_move(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, seaside());
    desk.click("stories");
    desk.settle();
    assert!(desk.see("strays").is_none(), "there is one album");
    // Two friends have made it without seeing each other.
    let strays = |strays| {
        let album = Album {
            strays,
            ..seaside()
        };
        Update::Album(Some(album.into()))
    };
    desk.hear(strays(12));
    let told = desk.label("strays").unwrap();
    assert!(told.contains("Твои 12 снимков"), "{told}");
    desk.orders();
    desk.click("gather");
    let gathers = |order: &Command| matches!(order, Command::GatherStrays);
    assert!(desk.orders().iter().any(gathers));
    desk.hear(strays(0));
    assert!(desk.see("strays").is_none(), "they are with the others");
}

#[gpui_kit::test]
fn full_disk_is_said_in_the_album(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, seaside());
    desk.click("stories");
    desk.settle();
    assert!(desk.see("tight").is_none());
    let album = Album {
        is_tight: true,
        ..seaside()
    };
    desk.hear(Update::Album(Some(album.into())));
    assert!(desk.label("tight").unwrap().contains("5 ГБ"));
    // It does not hide the photos.
    assert!(desk.see(("stop", 0usize)).is_some());
}
