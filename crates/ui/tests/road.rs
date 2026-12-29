//! Walking from event to event.

mod common;

use std::collections::HashMap;

use aravan_protocol::StoryCard;
use aravan_ui::link::{Album, Story, Update};
use aravan_ui::look;
use aravan_ui::motion::Motion;
use aravan_ui::scene::{Hour, Place};
use common::album::{AUGUST, HOUR, album, open_with, photo, story, story_id, taken};
use common::{BORYA, Desk, ME, open_group};
use gpui_kit::TestAppContext;

const TRIP: u8 = 1;
const SEA: u8 = 2;
const RINK: u8 = 3;

fn at(place: Place, hour: Hour, story: Story) -> Story {
    let card = StoryCard {
        place: place.number(),
        hour: hour.number(),
        ..story.card
    };
    Story { card, ..story }
}

/// A trip in June, the sea in August and a rink in November, where nobody has
/// taken anything. They were made in quite another order.
fn way() -> Album {
    let rink = Story {
        card: StoryCard {
            day: Some(AUGUST + 90),
            ..story(RINK, "Каток").card
        },
        ..story(RINK, "Каток")
    };
    let stories = vec![
        at(Place::Peaks, Hour::Night, rink),
        at(Place::Sea, Hour::Day, story(SEA, "Море")),
        at(Place::Forest, Hour::Morning, story(TRIP, "Поход")),
    ];
    let photos = vec![
        taken(AUGUST, 10 * HOUR, photo(1, ME, SEA)),
        taken(AUGUST + 4, 12 * HOUR, photo(2, BORYA, SEA)),
        taken(AUGUST - 44, 9 * HOUR, photo(3, BORYA, TRIP)),
    ];
    album(stories, photos)
}

fn set_off(cx: &mut TestAppContext) -> Desk<'_> {
    let mut desk = open_with(cx, way());
    desk.click("stories");
    desk.settle();
    desk
}

/// The event in the middle.
fn here(desk: &mut Desk) -> String {
    let stops = (0..3usize).filter(|n| desk.is_chosen(("stop", *n)) == Some(true));
    let stops: Vec<_> = stops.collect();
    assert_eq!(stops.len(), 1, "{stops:?}");
    let label = desk.label(("stop", stops[0])).unwrap();
    label.split(',').next().unwrap().to_string()
}

fn outside(desk: &mut Desk) -> (Place, Hour) {
    desk.at(|_, cx| look::outside(cx))
}

#[gpui_kit::test]
fn road_opens_at_the_last_event(cx: &mut TestAppContext) {
    let mut desk = set_off(cx);
    assert_eq!(here(&mut desk), "Каток");
    // The one before it is to the left of it.
    let place = |desk: &mut Desk, n: usize| desk.see(("stop", n)).unwrap().bounds().center().x;
    assert!(place(&mut desk, 1) < place(&mut desk, 2));
    let road = desk.see("road").unwrap().bounds().center().x;
    let middle = place(&mut desk, 2);
    assert!((middle - road).abs() < gpui_kit::px(1.), "{middle} {road}");
    assert!(desk.see("road-on").is_none(), "there is nothing further");
    assert!(desk.see("road-back").is_some());
}

#[gpui_kit::test]
fn event_without_photos_has_a_place_on_the_road(cx: &mut TestAppContext) {
    let mut desk = set_off(cx);
    let label = desk.label(("stop", 2usize)).unwrap();
    assert!(label.starts_with("Каток, 1 ноября"), "{label}");
    assert!(label.ends_with("Снимков пока нет"), "{label}");
    desk.click(("stop", 2usize));
    desk.settle();
    assert_eq!(desk.label("event").as_deref(), Some("Каток"));
}

#[gpui_kit::test]
fn landscape_goes_with_the_road(cx: &mut TestAppContext) {
    let mut desk = set_off(cx);
    assert_eq!(outside(&mut desk), (Place::Peaks, Hour::Night));
    desk.click("road-back");
    desk.settle();
    assert_eq!(here(&mut desk), "Море");
    assert_eq!(outside(&mut desk), (Place::Sea, Hour::Day));
    // The neighbour comes closer when it is pressed, and opens only then.
    desk.click(("stop", 0usize));
    desk.settle();
    assert_eq!(here(&mut desk), "Поход");
    assert!(desk.see("event").is_none());
    assert_eq!(outside(&mut desk), (Place::Forest, Hour::Morning));
    // Inside it everything stays as it was.
    desk.click(("stop", 0usize));
    desk.settle();
    assert_eq!(desk.label("event").as_deref(), Some("Поход"));
    assert_eq!(outside(&mut desk), (Place::Forest, Hour::Morning));

    // The place that the person has chosen for themselves is stronger.
    desk.at(|_, cx| look::change(cx, |taste| taste.place = Some(Place::Dunes)));
    desk.click("event-back");
    desk.settle();
    assert_eq!(here(&mut desk), "Поход");
    assert_eq!(outside(&mut desk).0, Place::Dunes);
}

#[gpui_kit::test]
fn keys_go_along_the_road(cx: &mut TestAppContext) {
    let mut desk = set_off(cx);
    desk.press("left");
    desk.settle();
    assert_eq!(here(&mut desk), "Море");
    desk.press("home");
    desk.settle();
    assert_eq!(here(&mut desk), "Поход");
    desk.press("left");
    desk.settle();
    assert_eq!(here(&mut desk), "Поход", "it is the first one");
    desk.press("right");
    desk.press("enter");
    desk.settle();
    assert_eq!(desk.label("event").as_deref(), Some("Море"));
    desk.press("escape");
    desk.settle();
    assert_eq!(here(&mut desk), "Море");
    desk.press("end");
    desk.settle();
    assert_eq!(here(&mut desk), "Каток");
}

#[gpui_kit::test]
fn wheel_goes_one_event_at_a_time(cx: &mut TestAppContext) {
    let mut desk = set_off(cx);
    desk.wheel("road", 3.);
    desk.wheel("road", 3.);
    desk.settle();
    assert_eq!(
        here(&mut desk),
        "Море",
        "one turn of a wheel is many events"
    );
    desk.wheel("road", 3.);
    desk.settle();
    assert_eq!(here(&mut desk), "Поход");
    desk.wheel("road", -3.);
    desk.settle();
    assert_eq!(here(&mut desk), "Море");
}

#[gpui_kit::test]
fn road_is_pulled_by_hand(cx: &mut TestAppContext) {
    let mut desk = set_off(cx);
    let middle = desk.see(("stop", 2usize)).unwrap().bounds().center();
    desk.pull(middle, 60.);
    desk.settle();
    assert_eq!(here(&mut desk), "Каток", "it falls back");
    assert!(desk.see("event").is_none(), "that was not a click");
    desk.pull(middle, 300.);
    desk.settle();
    assert_eq!(here(&mut desk), "Море");
    desk.pull(middle, 900.);
    desk.settle();
    assert_eq!(here(&mut desk), "Поход");
}

#[gpui_kit::test]
fn scale_leads_to_any_event(cx: &mut TestAppContext) {
    let mut desk = set_off(cx);
    let label = desk.label(("mark", 0usize)).unwrap();
    assert!(label.starts_with("Поход, 20 июня"), "{label}");
    desk.click(("mark", 0usize));
    desk.settle();
    assert_eq!(here(&mut desk), "Поход");
    let place = |desk: &mut Desk, n: usize| desk.see(("mark", n)).unwrap().bounds().center().x;
    let [trip, sea, rink] = [0, 1, 2].map(|n| place(&mut desk, n));
    // 44 days and then 90.
    let share = (sea - trip) / (rink - trip);
    assert!((share - 44. / 134.).abs() < 0.02, "{share}");
}

#[gpui_kit::test]
fn calm_road_is_there_at_once(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.at(|_, cx| look::change(cx, |taste| taste.motion = Motion::Calm));
    desk.resize(1200., 900.);
    desk.hear(Update::Album(Some(way().into())));
    desk.click("stories");
    desk.settle();
    let places = |desk: &mut Desk| -> HashMap<usize, _> {
        let stops = (0..3).filter_map(|n| Some((n, desk.see(("stop", n))?.bounds())));
        stops.collect()
    };
    desk.press("left");
    let now = places(&mut desk);
    desk.settle();
    assert_eq!(now, places(&mut desk));
}

#[gpui_kit::test]
fn new_event_does_not_move_the_road(cx: &mut TestAppContext) {
    let mut desk = set_off(cx);
    desk.press("left");
    desk.settle();
    let mut more = way();
    more.stories.push(Story {
        card: StoryCard {
            day: Some(AUGUST - 200),
            ..story(9, "Зима").card
        },
        ..story(9, "Зима")
    });
    desk.hear(Update::Album(Some(more.into())));
    assert_eq!(desk.is_chosen(("stop", 2usize)), Some(true));
    assert!(desk.label(("stop", 2usize)).unwrap().starts_with("Море"));
    // Somebody has deleted the one that is before the eyes.
    let mut fewer = way();
    fewer.stories.retain(|story| story.id != story_id(SEA));
    desk.hear(Update::Album(Some(fewer.into())));
    assert!(desk.see("road").is_some());
}

#[gpui_kit::test]
fn all_photos_are_one_press_away(cx: &mut TestAppContext) {
    let mut desk = set_off(cx);
    desk.click(("stories-view", 1usize));
    desk.settle();
    assert!(desk.see("road").is_none());
    assert!(desk.see(("day", 0usize)).is_some());
    // The way back leads to where the person has come from.
    desk.click(("to-story", 0usize));
    desk.settle();
    assert_eq!(desk.label("event-back").as_deref(), Some("Ко всем снимкам"));
    desk.click("event-back");
    desk.settle();
    assert!(desk.see("road").is_none());
    desk.click(("stories-view", 0usize));
    desk.settle();
    assert_eq!(here(&mut desk), "Море", "it was the last one that was open");
    desk.click(("stop", 1usize));
    desk.settle();
    assert_eq!(desk.label("event-back").as_deref(), Some("К дороге"));
}
