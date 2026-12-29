//! One event of the shared album, and how it is made and changed.

mod common;

use aravan_protocol::{EventId, StoryCard};
use aravan_ui::link::{Album, Command, Photo, Story, Update};
use common::album::{
    AUGUST, HOUR, album, august, four, frame, open_all, open_with, photo, story, story_id, taken,
    with_rights,
};
use common::{Desk, ME, notices, open_group, user};
use gpui_kit::TestAppContext;

const SEA: u8 = 1;
const HOUSE: u8 = 2;

fn open_event(cx: &mut TestAppContext, album: Album, n: u8) -> Desk<'_> {
    let mut desk = open_with(cx, album);
    desk.hear(Update::ShowStory(story_id(n)));
    desk.settle();
    desk.orders();
    desk
}

/// What stands over the photos.
fn titles(desk: &mut Desk) -> Vec<String> {
    let mut titles = vec![];
    while let Some(title) = desk.label(("day", titles.len())) {
        titles.push(title);
    }
    titles
}

#[derive(Debug, PartialEq)]
enum Change {
    Made(StoryCard),
    Changed(EventId, StoryCard),
    Deleted(EventId),
}

fn changes(desk: &mut Desk) -> Vec<Change> {
    let orders = desk.orders().into_iter();
    let changes = orders.filter_map(|order| match order {
        Command::AddStory(card) => Some(Change::Made(card)),
        Command::ChangeStory { story, card } => Some(Change::Changed(story, card)),
        Command::DeleteStory(story) => Some(Change::Deleted(story)),
        _ => None,
    });
    changes.collect()
}

#[gpui_kit::test]
fn event_is_divided_by_days(cx: &mut TestAppContext) {
    let mut album = four();
    album
        .photos
        .push(taken(AUGUST + 6, 15 * HOUR, photo(5, ME, SEA)));
    let mut desk = open_event(cx, album, SEA);
    assert_eq!(desk.label("event").as_deref(), Some("Море"));
    // Unlike all photos together, it goes from the beginning to the end.
    let days = [
        august("3 августа, понедельник, 2 снимка"),
        august("9 августа, воскресенье, 1 снимок"),
        "Без даты, 1 снимок".into(),
    ];
    assert_eq!(titles(&mut desk), days);
    assert!(desk.see(frame(4)).is_none(), "it is of another event");
    assert_eq!(
        desk.label("event-days").as_deref(),
        Some(&*august("3–9 августа"))
    );
    assert_eq!(desk.label("event-count").as_deref(), Some("4 снимка"));

    // The viewer stays inside the event.
    desk.click(frame(1));
    desk.settle();
    assert_eq!(desk.label("viewer-where").as_deref(), Some("1 из 4"));
}

#[gpui_kit::test]
fn undated_are_at_the_end(cx: &mut TestAppContext) {
    let mut desk = open_event(cx, four(), SEA);
    let titles = titles(&mut desk);
    assert_eq!(titles.last().unwrap(), "Без даты, 1 снимок");
    let place = |desk: &mut Desk, n| desk.see(frame(n)).unwrap().bounds().top();
    assert!(place(&mut desk, 2) < place(&mut desk, 3));
    // People wonder why there is no date.
    desk.click("where-dates");
    desk.settle();
    assert!(desk.sees_label("Откуда берётся дата"));
}

#[gpui_kit::test]
fn event_shows_who_was_there(cx: &mut TestAppContext) {
    let mut desk = open_event(cx, four(), SEA);
    assert_eq!(desk.label("event-who").as_deref(), Some("Аня, Боря"));
    desk.hear(Update::ShowStory(story_id(HOUSE)));
    assert_eq!(desk.label("event-who").as_deref(), Some("Боря"));
}

#[gpui_kit::test]
fn event_opens_from_all_photos_and_goes_back(cx: &mut TestAppContext) {
    let mut album = four();
    album.photos.push(Photo {
        story: None,
        ..taken(AUGUST + 2, 11 * HOUR, photo(5, ME, SEA))
    });
    let mut desk = open_with(cx, album);
    open_all(&mut desk);
    assert_eq!(
        titles(&mut desk)[0],
        august("5 августа, среда, Дача, Без события")
    );
    desk.click(("to-story", 0usize));
    desk.settle();
    assert_eq!(desk.label("event").as_deref(), Some("Дача"));
    desk.click("event-back");
    desk.settle();
    assert!(desk.see("event").is_none());

    // Those that belong nowhere are looked at in the same way.
    desk.click(("to-story", 1usize));
    desk.settle();
    assert_eq!(desk.label("event").as_deref(), Some("Без события"));
    assert_eq!(titles(&mut desk), [august("5 августа, среда, 1 снимок")]);
    assert!(
        desk.see("event-change").is_none(),
        "there is nothing to call"
    );
}

#[gpui_kit::test]
fn button_to_change_is_only_for_those_who_may(cx: &mut TestAppContext) {
    let mut desk = open_event(cx, four(), SEA);
    assert!(desk.see("event-change").is_some());
    desk.hear(with_rights(&[]));
    assert!(desk.see("event-change").is_none(), "a friend has made it");
    let own = Story {
        author: user(ME),
        ..story(SEA, "Море")
    };
    let own = album(vec![own], four().photos);
    desk.hear(Update::Album(Some(own.into())));
    assert!(desk.see("event-change").is_some());
}

#[gpui_kit::test]
fn deleting_an_event_says_that_photos_stay(cx: &mut TestAppContext) {
    let mut desk = open_event(cx, four(), SEA);
    desk.click("event-change");
    desk.settle();
    assert!(desk.see("consequences").is_none());
    desk.click("delete");
    desk.settle();
    let words = desk.label("consequences").unwrap();
    assert!(words.contains("«Без события»"), "{words}");
    assert!(changes(&mut desk).is_empty(), "it asks first");
    desk.click("delete");
    desk.settle();
    assert_eq!(changes(&mut desk), [Change::Deleted(story_id(SEA))]);

    // There is nothing to look at any more.
    let left = album(vec![story(HOUSE, "Дача")], four().photos);
    desk.hear(Update::Album(Some(left.into())));
    assert!(desk.see("event").is_none());
    assert!(desk.see("album").is_some());
}

#[gpui_kit::test]
fn new_event_has_a_name_a_day_and_a_place(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, four());
    open_all(&mut desk);
    desk.click("new-story");
    desk.settle();
    assert_eq!(desk.label("sign").as_deref(), Some("Новое событие"));
    desk.press("enter");
    desk.settle();
    assert!(desk.see("board").is_some(), "it has to be called somehow");

    desk.write("Каток");
    desk.click("story-day");
    desk.write("когда-то зимой");
    desk.settle();
    assert!(desk.see("wrong-date").is_some());
    desk.press("enter");
    desk.settle();
    assert!(changes(&mut desk).is_empty());
    desk.press("secondary-a");
    desk.write("5 августа 2026");
    desk.click(("place", 1usize));
    desk.click(("story-hour", 3usize));
    desk.settle();
    assert_eq!(desk.label("scenery").as_deref(), Some("Горы"));
    desk.click("done");
    desk.settle();
    let card = StoryCard {
        name: "Каток".into(),
        day: Some(AUGUST + 2),
        place: 2,
        hour: 4,
    };
    assert_eq!(changes(&mut desk), [Change::Made(card)]);
    assert!(desk.see("board").is_none());
}

#[gpui_kit::test]
fn event_keeps_what_was_not_touched(cx: &mut TestAppContext) {
    let mut desk = open_event(cx, four(), SEA);
    desk.click("event-change");
    desk.settle();
    desk.click("done");
    desk.settle();
    assert!(changes(&mut desk).is_empty(), "nothing has changed");

    desk.click("event-change");
    desk.settle();
    desk.write("Азов");
    desk.press("enter");
    desk.settle();
    // Nobody has chosen a place for it yet, and nobody has said the day.
    let card = StoryCard {
        name: "Азов".into(),
        ..StoryCard::default()
    };
    assert_eq!(changes(&mut desk), [Change::Changed(story_id(SEA), card)]);
}

#[gpui_kit::test]
fn event_can_be_opened_by_the_program(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.resize(1200., 900.);
    desk.hear(Update::Album(Some(four().into())));
    desk.write("привет");
    desk.hear(Update::ShowStory(story_id(HOUSE)));
    desk.settle();
    assert_eq!(desk.label("event").as_deref(), Some("Дача"));
    // Another one that is not known here is not worth leaving it.
    desk.hear(Update::ShowStory(EventId([9; 32])));
    assert_eq!(desk.label("event").as_deref(), Some("Дача"));
}

#[gpui_kit::test]
fn saved_event_is_told_about(cx: &mut TestAppContext) {
    let mut desk = open_event(cx, four(), SEA);
    assert!(desk.see("event-save").is_some());
    desk.hear(Update::StorySaved {
        folder: "Море".into(),
        saved: 2,
        absent: 1,
    });
    assert_eq!(notices(&mut desk), 1);
}
