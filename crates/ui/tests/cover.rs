//! The dialog where a friend chooses what lies on top of an event.

mod common;

use aravan_protocol::{BlobHash, Cover, EventId, Right};
use aravan_ui::link::{Album, Command, NewCover, Photo, Story, Update};
use common::album::{
    AUGUST, HOUR, album, four, open_with, photo, photo_id, story, story_id, taken, with_rights,
};
use common::{BORYA, Desk, ME};
use gpui_kit::TestAppContext;
use image::{ImageFormat, Rgba, RgbaImage};

const SEA: u8 = 1;
const RED: Rgba<u8> = Rgba([220, 30, 30, 255]);
const GREEN: Rgba<u8> = Rgba([30, 200, 30, 255]);

fn png(width: u32, height: u32, colour: Rgba<u8>) -> Vec<u8> {
    let mut file = std::io::Cursor::new(vec![]);
    let picture = RgbaImage::from_pixel(width, height, colour);
    picture.write_to(&mut file, ImageFormat::Png).unwrap();
    file.into_inner()
}

/// The core has read the file.
fn seen(desk: &mut Desk, picture: BlobHash, bytes: Vec<u8>) {
    let bytes = Some(bytes.into());
    desk.hear(Update::Seen { picture, bytes });
    desk.settle();
}

fn small(n: u8) -> BlobHash {
    BlobHash([n; 32])
}

/// The page of the event, and this person may change everything there.
fn open_event(cx: &mut TestAppContext, album: Album) -> Desk<'_> {
    let mut desk = open_with(cx, album);
    desk.hear(with_rights(&[Right::MakeStories]));
    desk.hear(Update::ShowStory(story_id(SEA)));
    desk.settle();
    desk
}

/// The small copies of all photos are red.
fn open_cover(cx: &mut TestAppContext, album: Album) -> Desk<'_> {
    let mut desk = open_event(cx, album);
    desk.click("event-cover");
    desk.settle();
    for n in 1..=4 {
        seen(&mut desk, small(n), png(80, 60, RED));
    }
    desk.orders();
    desk
}

fn chosen(desk: &mut Desk) -> Vec<usize> {
    let is_chosen = |n: &usize| desk.is_chosen(("cover-photo", *n)) == Some(true);
    (0..8).filter(is_chosen).collect()
}

fn covers(desk: &mut Desk) -> Vec<(EventId, Option<NewCover>)> {
    let orders = desk.orders().into_iter();
    let covers = orders.filter_map(|order| match order {
        Command::SetCover { story, cover } => Some((story, cover)),
        _ => None,
    });
    covers.collect()
}

fn set(desk: &mut Desk) -> (Option<EventId>, RgbaImage) {
    desk.click("done");
    desk.settle();
    assert!(desk.see("crop").is_none());
    let covers = covers(desk);
    let [(story, Some(cover))] = &covers[..] else {
        panic!("{} covers", covers.len());
    };
    assert_eq!(*story, story_id(SEA));
    let picture = image::load_from_memory(&cover.picture).unwrap();
    (cover.photo, picture.into_rgba8())
}

fn with_cover(cover: Cover) -> Album {
    let mut album = four();
    album.stories[0].cover = Some(cover);
    album
}

#[gpui_kit::test]
fn photo_of_the_event_becomes_its_cover(cx: &mut TestAppContext) {
    let mut desk = open_cover(cx, four());
    // It is above the others anyway.
    assert_eq!(chosen(&mut desk), [0]);
    desk.click(("cover-photo", 1usize));
    desk.settle();
    assert_eq!(chosen(&mut desk), [1]);
    let whole = photo(2, BORYA, SEA).file.hash;
    let orders = desk.orders();
    let sees = |order: &Command| matches!(order, Command::See(file) if *file == whole);
    let fetches = |order: &Command| matches!(order, Command::Fetch(file) if *file == whole);
    assert!(orders.iter().any(sees) && orders.iter().any(fetches));

    seen(&mut desk, whole, png(1600, 1200, GREEN));
    let (photo, picture) = set(&mut desk);
    assert_eq!(photo, Some(photo_id(2)));
    assert_eq!(picture.dimensions(), (640, 454));
    assert_eq!(picture.get_pixel(320, 200), &GREEN);
}

/// The photo itself may be at somebody who is away.
#[gpui_kit::test]
fn small_copy_is_enough_until_the_photo_comes(cx: &mut TestAppContext) {
    let mut desk = open_event(cx, four());
    desk.click("event-cover");
    desk.settle();
    assert_eq!(desk.is_off("done"), Some(true));
    seen(&mut desk, small(1), png(80, 60, RED));
    assert_eq!(desk.is_off("done"), Some(false));
    // What was moved stays where it is when the photo comes.
    desk.click("turn");
    let whole = photo(1, ME, SEA).file.hash;
    seen(&mut desk, whole, png(1200, 900, GREEN));
    let (photo, picture) = set(&mut desk);
    assert_eq!(photo, Some(photo_id(1)));
    assert_eq!(picture.dimensions(), (640, 454));
    assert_eq!(picture.get_pixel(320, 200), &GREEN);
}

#[gpui_kit::test]
fn photo_that_comes_late_is_not_shown_instead_of_another(cx: &mut TestAppContext) {
    let mut desk = open_cover(cx, four());
    desk.click(("cover-photo", 1usize));
    desk.click(("cover-photo", 2usize));
    desk.settle();
    seen(
        &mut desk,
        photo(2, BORYA, SEA).file.hash,
        png(800, 600, GREEN),
    );
    let (photo, picture) = set(&mut desk);
    assert_eq!(photo, Some(photo_id(3)));
    assert_eq!(picture.get_pixel(20, 20), &RED);
}

#[gpui_kit::test]
fn any_picture_may_be_a_cover(cx: &mut TestAppContext) {
    let mut desk = open_cover(cx, album(vec![story(SEA, "Море")], vec![]));
    assert_eq!(desk.is_off("done"), Some(true));
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("афиша.png");
    std::fs::write(&file, png(300, 500, GREEN)).unwrap();
    desk.click("cover-file");
    desk.cx.simulate_path_prompt_response(|_| Some(vec![file]));
    desk.settle();
    assert_eq!(desk.is_chosen("cover-file"), Some(true));
    let (photo, picture) = set(&mut desk);
    assert_eq!(photo, None);
    assert_eq!(picture.width(), 300, "it is not made larger");
    assert_eq!(picture.get_pixel(20, 20), &GREEN);
}

#[gpui_kit::test]
fn cover_can_be_given_up(cx: &mut TestAppContext) {
    let cover = Cover {
        picture: small(90),
        photo: Some(photo_id(3)),
    };
    let mut desk = open_cover(cx, with_cover(cover));
    // It begins with what the cover was cut out of.
    assert_eq!(chosen(&mut desk), [2]);
    desk.click("usual-cover");
    desk.settle();
    assert!(desk.see("crop").is_none());
    assert!(covers(&mut desk) == [(story_id(SEA), None)]);

    desk.hear(Update::Album(Some(four().into())));
    desk.click("event-cover");
    desk.settle();
    assert!(desk.see("usual-cover").is_none());
}

/// Nobody else has the picture that it was cut out of.
#[gpui_kit::test]
fn cover_from_another_computer_can_be_cut_further(cx: &mut TestAppContext) {
    let cover = Cover {
        picture: small(90),
        photo: None,
    };
    let mut desk = open_cover(cx, with_cover(cover));
    assert_eq!(chosen(&mut desk), [0usize; 0]);
    assert_eq!(desk.is_chosen("cover-file"), Some(true));
    assert_eq!(desk.is_off("done"), Some(true));
    seen(&mut desk, small(90), png(640, 454, GREEN));
    let (photo, picture) = set(&mut desk);
    assert_eq!(photo, None);
    assert_eq!(picture.get_pixel(20, 20), &GREEN);
}

#[gpui_kit::test]
fn opened_photo_can_be_put_on_the_cover(cx: &mut TestAppContext) {
    let mut album = four();
    album.photos.push(Photo {
        story: None,
        ..taken(AUGUST + 3, HOUR, photo(5, ME, SEA))
    });
    let mut desk = open_event(cx, album);
    desk.click(common::album::frame(3));
    desk.settle();
    desk.click("viewer-cover");
    desk.settle();
    assert_eq!(chosen(&mut desk), [2]);
    seen(&mut desk, small(3), png(80, 60, RED));
    assert_eq!(set(&mut desk).0, Some(photo_id(3)));
    assert!(desk.see("viewer").is_some());

    // One of no event has nothing to be a cover of.
    desk.press("escape");
    desk.settle();
    desk.click("event-back");
    common::album::open_all(&mut desk);
    desk.click(common::album::frame(5));
    desk.settle();
    assert!(desk.see("viewer").is_some());
    assert!(desk.see("viewer-cover").is_none());
}

#[gpui_kit::test]
fn cover_of_a_foreign_event_cannot_be_changed(cx: &mut TestAppContext) {
    let mut desk = open_event(cx, four());
    assert!(desk.see("event-cover").is_some());
    desk.hear(with_rights(&[]));
    assert!(desk.see("event-cover").is_none());
    desk.click(common::album::frame(1));
    desk.settle();
    assert!(desk.see("viewer-cover").is_none(), "the photo is ours");

    let ours = Story {
        author: common::user(ME),
        ..story(SEA, "Море")
    };
    let photos = four().photos;
    desk.hear(Update::Album(Some(album(vec![ours], photos).into())));
    desk.settle();
    assert!(desk.see("viewer-cover").is_some());
}

/// A holiday may have a thousand photos.
#[gpui_kit::test]
fn only_photos_before_the_eyes_are_asked_for(cx: &mut TestAppContext) {
    let photos = (1..=190).map(|n| taken(AUGUST, i64::from(n), photo(n, ME, SEA)));
    let mut desk = open_event(cx, album(vec![story(SEA, "Море")], photos.collect()));
    desk.orders();
    desk.click("event-cover");
    desk.settle();
    // The usual cover is the one in the middle, and the strip begins there.
    assert_eq!(desk.is_chosen(("cover-photo", 95usize)), Some(true));
    assert!(desk.see(("cover-photo", 0usize)).is_none());
    let drawn = |desk: &mut Desk| {
        let is_drawn = |n: &usize| desk.see(("cover-photo", *n)).is_some();
        (0..190).filter(is_drawn).count()
    };
    assert!((4..8).contains(&drawn(&mut desk)));
    let orders = desk.orders().into_iter();
    let asked = orders.filter(|order| matches!(order, Command::See(_)));
    assert!(asked.count() < 10);

    desk.wheel("cover-photos", 1_000.);
    desk.settle();
    assert!(desk.see(("cover-photo", 0usize)).is_some());
    assert!((4..8).contains(&drawn(&mut desk)));
}

/// Whoever opens the road should not see the usual pile first.
#[gpui_kit::test]
fn road_wants_the_cover_first(cx: &mut TestAppContext) {
    let cover = Cover {
        picture: small(90),
        photo: Some(photo_id(4)),
    };
    let mut album = four();
    album.stories[1].cover = Some(cover);
    let mut desk = open_with(cx, album);
    desk.click("stories");
    desk.settle();
    let orders = desk.orders().into_iter();
    let asked = orders.filter_map(|order| match order {
        Command::See(picture) => Some(picture),
        _ => None,
    });
    let asked: Vec<_> = asked.collect();
    assert_eq!(asked[0], small(90));
    assert!(!asked.contains(&small(4)), "it is on the cover already");
}
