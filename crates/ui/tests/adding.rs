//! What goes where when photos are added to the album.

mod common;

use std::path::PathBuf;

use aravan_protocol::{Right, StoryCard, Taken};
use aravan_ui::link::{
    Adding, Album, Chosen, Command, Delivery, File, Message, Shot, Update, Where,
};
use common::album::{
    AUGUST, HOUR, album, august, open_all, open_with, photo, story, story_id, taken, with_rights,
};
use common::{BORYA, Desk, ME, id, notices, open_group, said};
use gpui_kit::TestAppContext;

const DAY: i64 = 24 * HOUR;
const SEA: u8 = 1;
const DACHA: u8 = 2;

/// The sea from the third to the ninth of August and a day at the dacha in
/// September.
fn summer() -> Album {
    let photos = vec![
        taken(AUGUST, 10 * HOUR, photo(1, ME, SEA)),
        taken(AUGUST + 6, 10 * HOUR, photo(2, ME, SEA)),
        taken(AUGUST + 40, 10 * HOUR, photo(3, ME, DACHA)),
    ];
    album(vec![story(SEA, "Море"), story(DACHA, "Дача")], photos)
}

fn shot(id: u64, taken: Taken) -> Shot {
    Shot {
        id,
        name: format!("IMG_{id}.jpg"),
        trouble: None,
        taken,
        seconds: None,
        plays: false,
        preview: None,
        pixels: Some((4000, 3000)),
    }
}

fn at(day: i32, seconds: i64) -> Taken {
    Taken::Moment(i64::from(day) * DAY + seconds)
}

/// Everybody has seen the dialog with these photos in it.
fn sort(desk: &mut Desk, shots: Vec<Shot>) {
    desk.hear(Update::Shots { shots, left: 0 });
    desk.settle();
}

/// All photos, and the dialog over them.
fn begin(cx: &mut TestAppContext, shots: Vec<Shot>) -> Desk<'_> {
    let mut desk = open_with(cx, summer());
    open_all(&mut desk);
    desk.click("add-photos");
    desk.settle();
    assert!(desk.see("drop-photos").is_some());
    desk.orders();
    sort(&mut desk, shots);
    desk
}

/// Presses the button and tells what the program has been asked for.
fn add(desk: &mut Desk) -> (Vec<StoryCard>, Vec<Chosen>, bool) {
    desk.click("done");
    desk.settle();
    let asked = desk.orders().into_iter().find_map(|order| match order {
        Command::AddShots {
            stories,
            shots,
            wash,
        } => Some((stories, shots, wash)),
        Command::ForgetShots => panic!("there will be nothing to add"),
        _ => None,
    });
    asked.expect("nothing is added")
}

fn places(shots: &[Chosen]) -> Vec<(u64, Where)> {
    let mut places: Vec<_> = shots.iter().map(|it| (it.shot, it.to)).collect();
    places.sort_by_key(|(shot, _)| *shot);
    places
}

fn target(desk: &mut Desk, pile: usize) -> String {
    desk.label(("pile-to", pile)).expect("no such pile")
}

/// Sends the whole pile, or what is chosen, there.
fn send(desk: &mut Desk, button: impl Into<gpui_kit::ElementId>, there: &str) {
    desk.click(button);
    desk.settle();
    desk.click_label(there);
    desk.settle();
}

#[gpui_kit::test]
fn batch_is_sorted_before_it_is_added(cx: &mut TestAppContext) {
    let shots = vec![
        shot(1, at(AUGUST + 2, 9 * HOUR)),
        shot(2, at(AUGUST + 20, 9 * HOUR)),
        shot(3, at(AUGUST + 21, 9 * HOUR)),
        shot(4, Taken::Unknown),
    ];
    let mut desk = begin(cx, shots);
    assert!(desk.see("drop-photos").is_none(), "the photos are there");
    assert_eq!(target(&mut desk, 0), "Море");
    assert_eq!(target(&mut desk, 1), "Новое событие");
    assert_eq!(target(&mut desk, 2), "Без события");
    assert!(desk.see("no-date").is_some(), "somebody will ask why");
    assert_eq!(desk.label("done").as_deref(), Some("Добавить 4 снимка"));

    // The name of a new event is ready, but it can be another one.
    desk.click(("pile-name", 1usize));
    desk.write("Байдарки");
    let (stories, shots, wash) = add(&mut desk);
    let card = StoryCard {
        name: "Байдарки".into(),
        ..StoryCard::default()
    };
    assert_eq!(stories, [card]);
    let sea = Where::Story(story_id(SEA));
    assert_eq!(
        places(&shots),
        [
            (1, sea),
            (2, Where::New(0)),
            (3, Where::New(0)),
            (4, Where::Nowhere)
        ]
    );
    assert_eq!(shots[0].taken, at(AUGUST + 2, 9 * HOUR));
    assert!(wash, "nobody has to think of the place themselves");
    assert!(desk.see("done").is_none(), "the dialog is closed");
}

/// Otherwise everything of these ten years would be offered to the sea.
#[gpui_kit::test]
fn one_wrong_clock_does_not_stretch_an_event(cx: &mut TestAppContext) {
    let mut album = summer();
    let lost = taken(AUGUST - 4_000, 9 * HOUR, photo(90, ME, SEA));
    album.photos.push(lost);
    let mut desk = open_with(cx, album);
    open_all(&mut desk);
    desk.click("add-photos");
    desk.settle();
    let shots = vec![
        shot(1, at(AUGUST - 1_000, 9 * HOUR)),
        shot(2, at(AUGUST + 2, 9 * HOUR)),
    ];
    sort(&mut desk, shots);
    let mut targets = [0, 1].map(|pile| target(&mut desk, pile));
    targets.sort();
    assert_eq!(targets, ["Море", "Новое событие"]);
}

#[gpui_kit::test]
fn new_event_is_called_by_its_days(cx: &mut TestAppContext) {
    let shots = vec![
        shot(1, at(AUGUST + 20, 0)),
        shot(2, at(AUGUST + 21, 0)),
        shot(3, at(AUGUST + 25, 0)),
    ];
    let mut desk = begin(cx, shots);
    let (stories, ..) = add(&mut desk);
    let names: Vec<_> = stories.into_iter().map(|card| card.name).collect();
    assert_eq!(names, ["23–24 августа 2026", "28 августа 2026"]);
}

#[gpui_kit::test]
fn person_changes_where_a_pile_goes(cx: &mut TestAppContext) {
    let shots = vec![
        shot(1, at(AUGUST + 2, 0)),
        shot(2, at(AUGUST + 20, 0)),
        shot(3, Taken::Unknown),
    ];
    let mut desk = begin(cx, shots);
    // The new event is not needed, it was the dacha.
    send(&mut desk, ("pile-to", 1usize), &august("Дача, 12 сентября"));
    assert_eq!(target(&mut desk, 1), "Дача");
    // And one of the others is worth an event.
    send(&mut desk, ("pile-to", 0usize), "Новое событие");
    assert!(desk.see(("pile-name", 0usize)).is_some());
    // Something more has come: what the person has decided stays.
    sort(&mut desk, vec![shot(4, at(AUGUST + 3, 0))]);
    let (stories, shots, _) = add(&mut desk);
    assert_eq!(stories.len(), 1);
    assert_eq!(
        places(&shots),
        [
            (1, Where::New(0)),
            (2, Where::Story(story_id(DACHA))),
            (3, Where::Nowhere),
            (4, Where::Story(story_id(SEA)))
        ]
    );
}

#[gpui_kit::test]
fn chosen_photos_go_apart_from_the_rest(cx: &mut TestAppContext) {
    let day = AUGUST + 2;
    let shots = (1..5).map(|n| shot(n, at(day, n as i64 * HOUR)));
    let mut desk = begin(cx, shots.collect());
    assert!(desk.see("chosen").is_none());
    desk.click(("shot", 1usize));
    desk.click(("shot", 2usize));
    desk.click(("shot", 4usize));
    assert_eq!(desk.is_chosen(("shot", 1usize)), Some(true));
    assert_eq!(desk.is_chosen(("shot", 3usize)), Some(false));
    // Pressed once more, it is not chosen.
    desk.click(("shot", 4usize));
    assert_eq!(desk.label("chosen").as_deref(), Some("Выбрано: 2"));
    send(&mut desk, "chosen-to", "Без события");
    assert!(desk.see("chosen").is_none(), "that is done");
    desk.click(("shot", 3usize));
    desk.click("chosen-out");
    desk.settle();
    assert!(desk.see(("shot", 3usize)).is_none());
    let (_, shots, _) = add(&mut desk);
    let sea = Where::Story(story_id(SEA));
    assert_eq!(
        places(&shots),
        [(1, Where::Nowhere), (2, Where::Nowhere), (4, sea)]
    );
}

#[gpui_kit::test]
fn photo_is_carried_to_another_pile(cx: &mut TestAppContext) {
    let shots = vec![
        shot(1, at(AUGUST + 2, 0)),
        shot(2, at(AUGUST + 2, HOUR)),
        shot(3, Taken::Unknown),
    ];
    let mut desk = begin(cx, shots);
    desk.carry(("shot", 2usize), ("pile", 1usize));
    desk.settle();
    let (_, shots, _) = add(&mut desk);
    let sea = Where::Story(story_id(SEA));
    assert_eq!(
        places(&shots),
        [(1, sea), (2, Where::Nowhere), (3, Where::Nowhere)]
    );
}

#[gpui_kit::test]
fn date_of_a_photo_is_said_by_hand(cx: &mut TestAppContext) {
    let shots = vec![shot(1, at(AUGUST + 2, 0)), shot(2, Taken::Unknown)];
    let mut desk = begin(cx, shots);
    desk.click(("shot", 2usize));
    desk.settle();
    desk.click("chosen-date");
    desk.write("33.08.2026");
    desk.click("chosen-dated");
    desk.settle();
    assert_eq!(target(&mut desk, 1), "Без события", "there is no such day");
    for _ in "33.08.2026".chars() {
        desk.press("backspace");
    }
    desk.write("5.08.2026 18:20");
    desk.press("enter");
    desk.settle();
    assert!(desk.see(("pile-to", 1usize)).is_none(), "it is at the sea");
    let (_, shots, _) = add(&mut desk);
    let dated = shots.iter().find(|it| it.shot == 2).unwrap();
    assert_eq!(dated.to, Where::Story(story_id(SEA)));
    assert_eq!(dated.taken, at(AUGUST + 2, 18 * HOUR + 20 * 60));
}

#[gpui_kit::test]
fn clock_of_the_camera_is_set_right(cx: &mut TestAppContext) {
    let shots = vec![
        shot(1, at(AUGUST + 8, 23 * HOUR)),
        shot(2, Taken::Unknown),
        shot(3, Taken::Day(AUGUST + 6)),
    ];
    let mut desk = begin(cx, shots);
    // The tenth is the day after the sea, the eleventh is not.
    assert_eq!(target(&mut desk, 1), "Новое событие");
    desk.click("shift");
    desk.settle();
    desk.click(("shift-less", 0usize));
    desk.click(("shift-less", 1usize));
    desk.click(("shift-less", 1usize));
    desk.click(("shift-more", 2usize));
    desk.settle();
    assert_eq!(
        target(&mut desk, 1),
        "Без события",
        "the rest is at the sea"
    );
    assert_eq!(
        desk.label("shift-told"),
        Some(august("Первый снимок теперь: 8 августа"))
    );
    let (_, shots, _) = add(&mut desk);
    let taken = |shot| shots.iter().find(|it| it.shot == shot).unwrap().taken;
    assert_eq!(taken(1), at(AUGUST + 7, 21 * HOUR + 60));
    assert_eq!(taken(2), Taken::Unknown);
    assert_eq!(taken(3), Taken::Day(AUGUST + 5));
}

#[gpui_kit::test]
fn inside_an_event_everything_goes_into_it(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, summer());
    open_all(&mut desk);
    desk.hear(Update::ShowStory(story_id(DACHA)));
    desk.settle();
    assert_eq!(desk.label("event").as_deref(), Some("Дача"));
    desk.click("add-photos");
    desk.settle();
    let shots = vec![
        shot(1, at(AUGUST + 2, 0)),
        shot(2, Taken::Unknown),
        shot(3, at(AUGUST + 300, 0)),
    ];
    sort(&mut desk, shots);
    assert_eq!(target(&mut desk, 0), "Дача");
    assert!(desk.see(("pile-to", 1usize)).is_none());
    let (stories, shots, _) = add(&mut desk);
    assert!(stories.is_empty());
    let there = Where::Story(story_id(DACHA));
    assert_eq!(places(&shots), [(1, there), (2, there), (3, there)]);
}

#[gpui_kit::test]
fn not_a_photo_is_said_and_left_out(cx: &mut TestAppContext) {
    let why = "«заметки.txt» — не снимок и не видео";
    let lost = Shot {
        trouble: Some(why.into()),
        ..shot(2, Taken::Unknown)
    };
    let mut desk = begin(cx, vec![lost.clone()]);
    assert!(desk.sees_label(why));
    assert_eq!(desk.is_off("done"), Some(true), "there is nothing to add");
    assert!(desk.see("drop-photos").is_some());
    sort(&mut desk, vec![shot(3, at(AUGUST, 0))]);
    assert!(desk.sees_label(why));
    let (_, shots, _) = add(&mut desk);
    assert_eq!(places(&shots), [(3, Where::Story(story_id(SEA)))]);
}

#[gpui_kit::test]
fn nothing_is_added_until_all_are_looked_at(cx: &mut TestAppContext) {
    let mut desk = begin(cx, vec![]);
    let shots = vec![shot(1, at(AUGUST, 0))];
    desk.hear(Update::Shots { shots, left: 12 });
    assert_eq!(desk.is_off("done"), Some(true));
    assert_eq!(desk.label("done").as_deref(), Some("Смотрю ещё 12 файлов"));
    desk.press("enter");
    desk.settle();
    assert!(desk.see("done").is_some());
    // Closing the dialog is changing one's mind.
    desk.orders();
    desk.click("cancel");
    desk.settle();
    let orders = desk.orders();
    let forgets = |order: &Command| matches!(order, Command::ForgetShots);
    assert!(orders.iter().any(forgets));
    let shots = vec![shot(2, at(AUGUST, 0))];
    desk.hear(Update::Shots { shots, left: 0 });
    assert!(desk.see("done").is_none(), "nobody asks for it any more");
}

#[gpui_kit::test]
fn who_makes_no_events_still_adds(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, summer());
    desk.hear(with_rights(&[Right::Invite]));
    desk.click("stories");
    desk.settle();
    desk.click("add-photos");
    desk.settle();
    sort(&mut desk, vec![shot(1, at(AUGUST + 100, 0))]);
    assert_eq!(target(&mut desk, 0), "Без события");
    desk.click(("pile-to", 0usize));
    desk.settle();
    assert!(!desk.sees_label("Новое событие"));
}

#[gpui_kit::test]
fn files_are_dropped_on_the_stories(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, summer());
    desk.click("stories");
    desk.settle();
    desk.orders();
    desk.drop_files("album", &["IMG_1.jpg"]);
    desk.settle();
    let orders = desk.orders();
    let files = orders.iter().find_map(|order| match order {
        Command::Examine(files) => Some(files.clone()),
        _ => None,
    });
    assert_eq!(files, Some(vec![PathBuf::from("IMG_1.jpg")]));
    assert!(desk.see("cancel").is_some(), "the dialog is open");
}

#[gpui_kit::test]
fn batch_on_its_way_is_seen(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, summer());
    desk.click("stories");
    desk.settle();
    assert!(desk.see("on-the-way").is_none());
    let mut adding = Adding {
        all: 48,
        done: 11,
        ..Adding::default()
    };
    desk.hear(Update::Adding(adding.clone()));
    assert_eq!(
        desk.label("on-the-way").as_deref(),
        Some("Добавляю: 11 из 48")
    );
    let before = notices(&mut desk);
    adding.done = 48;
    desk.hear(Update::Adding(adding.clone()));
    desk.settle();
    assert!(desk.see("on-the-way").is_none());
    assert_eq!(
        notices(&mut desk),
        before,
        "they are before the eyes anyway"
    );
    // What has not come is said.
    (adding.done, adding.failed) = (40, 8);
    adding.troubles = vec!["Мало места на диске.".into()];
    desk.hear(Update::Adding(adding));
    assert_eq!(notices(&mut desk), before + 1);
}

#[gpui_kit::test]
fn picture_of_the_chat_goes_to_the_stories(cx: &mut TestAppContext) {
    let offers = |desk: &mut Desk| desk.sees_label("Добавить в «Истории»");
    let mut desk = open_group(cx);
    let picture = |n: u8| photo(n, BORYA, SEA).file;
    let (cat, dog) = (picture(1), picture(2));
    let message = Message {
        files: vec![cat.clone(), dog.clone()],
        ..said(BORYA, 0, "смотрите")
    };
    let tile = |file: &File| id("picture", file.hash.0);
    let (here, absent) = (Delivery::Here, Delivery::Absent);
    desk.hear(Update::Files(vec![(cat.hash, absent), (dog.hash, here)]));
    let answer = said(BORYA, 1, "красота");
    desk.page(1, vec![message, answer.clone()], true);
    desk.settle();
    desk.right_click(tile(&dog));
    desk.settle();
    assert!(!offers(&mut desk), "there are no stories yet");
    desk.press("escape");
    desk.settle();

    desk.hear(Update::Album(Some(summer().into())));
    desk.right_click(tile(&cat));
    desk.settle();
    assert!(!offers(&mut desk), "it has not come");
    desk.press("escape");
    desk.settle();
    desk.right_click(id("message", answer.id.0));
    desk.settle();
    assert!(desk.sees_label("Скопировать"));
    assert!(!offers(&mut desk), "there is no picture in it");
    desk.press("escape");
    desk.settle();

    desk.right_click(tile(&dog));
    desk.settle();
    desk.orders();
    desk.click_label("Добавить в «Истории»");
    desk.settle();
    let orders = desk.orders();
    let asked = orders.iter().find_map(|order| match order {
        Command::ExamineFile { file, name } => Some((*file, name.clone())),
        _ => None,
    });
    assert_eq!(asked, Some((dog.hash, dog.name)));
    assert!(desk.see("cancel").is_some(), "the dialog is open");
    let shots = vec![shot(1, at(AUGUST + 2, 9 * HOUR))];
    desk.hear(Update::Shots { shots, left: 0 });
    assert_eq!(target(&mut desk, 0), "Море");
    let (_, shots, _) = add(&mut desk);
    assert_eq!(places(&shots), [(1, Where::Story(story_id(SEA)))]);
}
