//! What asks for a name or for a yes: a landscape above, a sign on it, and the
//! buttons that are always within reach.

mod common;

use aravan_protocol::{ChannelId, ChannelLook};
use aravan_ui::link::{Command, Update};
use aravan_ui::look;
use aravan_ui::motion::Motion;
use common::{Desk, FIRE, channel_id, id, open_rooms, tab, with_rooms};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{ElementId, TestAppContext, px};

const CHANGE: &str = "Изменить";
const DELETE: &str = "Удалить";
const SURE: &str = "Точно удалить?";
const CHANNEL: usize = 0;
const ROOM: usize = 1;

fn open_as(cx: &mut TestAppContext, admin: bool) -> Desk<'_> {
    let mut desk = open_rooms(cx);
    desk.resize(1200., 900.);
    let mut group = with_rooms();
    if admin {
        common::crown(&mut group);
    }
    desk.hear(Update::Group(group));
    desk.orders();
    desk
}

/// Both a channel and a room, and what they are called.
fn places() -> [(ElementId, ChannelId, &'static str); 2] {
    [
        (id("channel", [2; 32]), channel_id(2), "игры"),
        (id("room", [FIRE; 32]), channel_id(FIRE), "Костёр"),
    ]
}

fn change(desk: &mut Desk, row: ElementId) {
    desk.at(|window, cx| window.right_click(row, cx));
    desk.click_label(CHANGE);
    desk.settle();
}

/// Whether it is for voice, how it is called and what it looks like.
fn made(desk: &mut Desk) -> Vec<(bool, String, ChannelLook)> {
    let made = desk.orders().into_iter().filter_map(|order| match order {
        Command::AddChannel {
            name,
            for_voice,
            look,
        } => Some((for_voice, name, look)),
        _ => None,
    });
    made.collect()
}

fn changed(desk: &mut Desk) -> Vec<(ChannelId, String, ChannelLook)> {
    let orders = desk.orders().into_iter();
    let changed = orders.filter_map(|order| match order {
        Command::ChangeChannel {
            channel,
            name,
            look,
        } => Some((channel, name, look)),
        _ => None,
    });
    changed.collect()
}

fn deleted(desk: &mut Desk) -> Vec<ChannelId> {
    let orders = desk.orders().into_iter();
    let deleted = orders.filter_map(|order| match order {
        Command::DeleteChannel(channel) => Some(channel),
        _ => None,
    });
    deleted.collect()
}

fn sign(desk: &mut Desk) -> String {
    desk.label("sign").expect("there is no sign")
}

// ---------- something new ----------

#[gpui_kit::test]
fn new_place_is_a_channel_or_a_room(cx: &mut TestAppContext) {
    let mut desk = open_as(cx, false);
    for (button, other, for_voice) in [("new-channel", ROOM, false), ("new-room", CHANNEL, true)] {
        desk.click(button);
        desk.settle();
        desk.write(" Кино ");
        desk.click("done");
        desk.settle();
        let [(kind, name, _)] = &made(&mut desk)[..] else {
            panic!("one is made");
        };
        assert_eq!((*kind, name.as_str()), (for_voice, "Кино"));
        assert!(desk.see("board").is_none());

        desk.click(button);
        desk.settle();
        assert_eq!(desk.is_chosen(("kind", other)), Some(false));
        desk.write("Чай");
        desk.click(("kind", other));
        desk.click("done");
        desk.settle();
        let [(kind, name, _)] = &made(&mut desk)[..] else {
            panic!("one is made");
        };
        assert_eq!((*kind, name.as_str()), (!for_voice, "Чай"), "it is kept");
    }
}

const SEA: u8 = 4;
const STEPPE: u8 = 5;

/// The buttons are counted from nothing, and the numbers from one.
fn nth(kind: &'static str, number: u8) -> ElementId {
    (kind, usize::from(number) - 1).into()
}

fn chosen(desk: &mut Desk) -> ChannelLook {
    let mut chosen = |kind, last| {
        (1..=last)
            .find(|number| desk.is_chosen(nth(kind, *number)) == Some(true))
            .unwrap_or(0)
    };
    ChannelLook {
        icon: chosen("icon", 18),
        colour: chosen("tone", 8),
        place: chosen("place", 5),
    }
}

#[gpui_kit::test]
fn new_channel_gets_an_icon_a_colour_and_a_place(cx: &mut TestAppContext) {
    let mut desk = open_as(cx, false);
    desk.click("new-channel");
    desk.settle();
    desk.write("Поход");
    assert_eq!(desk.label("scenery").as_deref(), Some("Море"));
    assert_eq!(desk.label("tile").as_deref(), Some("разговор, голубой"));
    desk.click(nth("icon", 6));
    desk.click(nth("tone", 7));
    assert_eq!(desk.label("tile").as_deref(), Some("палатка, зелёный"));
    desk.click(nth("place", STEPPE));
    assert_eq!(desk.label("scenery").as_deref(), Some("Степь"));
    desk.click("done");
    desk.settle();
    let look = ChannelLook {
        icon: 6,
        colour: 7,
        place: STEPPE,
    };
    assert_eq!(made(&mut desk), [(false, "Поход".to_string(), look)]);
}

/// As in the mockup: two rows of icons, a row of colours and a row of places.
#[gpui_kit::test]
fn everything_has_its_row(cx: &mut TestAppContext) {
    let mut desk = open_as(cx, false);
    for text in look::TEXT {
        desk.at(|_, cx| look::change(cx, |taste| taste.text = text));
        desk.click("new-channel");
        desk.settle();
        let mut at = |kind, number| {
            let place = desk.see(nth(kind, number)).unwrap().bounds();
            (
                f32::from(place.left()),
                f32::from(place.top()),
                f32::from(place.right()),
            )
        };
        assert_eq!(at("icon", 1).1, at("icon", 9).1, "{text}");
        assert_eq!(at("icon", 1).0, at("icon", 10).0, "{text}");
        assert_eq!(at("icon", 10).1, at("icon", 18).1, "{text}");
        assert_eq!(at("tone", 1).1, at("tone", 8).1, "{text}");
        assert_eq!(at("place", 1).1, at("place", 5).1, "{text}");
        let edge = at("place", 5).2;
        let field = desk.see("name-field").unwrap().bounds();
        assert!(edge <= f32::from(field.right()) + 1., "{text}: {edge}");
        desk.press("escape");
        desk.settle();
    }
}

#[gpui_kit::test]
fn what_nobody_has_chosen_is_there_all_the_same(cx: &mut TestAppContext) {
    let mut desk = open_as(cx, false);
    desk.click("new-channel");
    desk.settle();
    desk.write("Кухня");
    assert_eq!(chosen(&mut desk).icon, 1);
    desk.click(("kind", ROOM));
    let seen = chosen(&mut desk);
    assert_eq!(seen.icon, 7, "a room has an icon of its own");
    desk.click("done");
    desk.settle();
    assert_eq!(made(&mut desk), [(true, "Кухня".to_string(), seen)]);

    // But one that has been chosen stays.
    desk.click("new-channel");
    desk.settle();
    desk.click(nth("icon", 10));
    desk.click(("kind", ROOM));
    assert_eq!(chosen(&mut desk).icon, 10);
}

#[gpui_kit::test]
fn new_channel_is_not_like_the_others(cx: &mut TestAppContext) {
    let mut desk = open_as(cx, false);
    let mut group = with_rooms();
    let like = |colour, place| ChannelLook {
        icon: 1,
        colour,
        place,
    };
    (group.channels[0].look, group.channels[1].look) = (like(5, SEA), like(6, STEPPE));
    (group.rooms[0].look, group.rooms[1].look) = (like(7, 1), like(1, 1));
    desk.hear(Update::Group(group));
    desk.click("new-channel");
    desk.settle();
    assert_eq!(chosen(&mut desk), like(8, 2));
}

#[gpui_kit::test]
fn nothing_changed_sends_nothing(cx: &mut TestAppContext) {
    let mut desk = open_as(cx, false);
    for (row, what, name) in places() {
        change(&mut desk, row.clone());
        desk.click("done");
        desk.settle();
        assert_eq!(changed(&mut desk), []);

        change(&mut desk, row);
        assert_eq!(chosen(&mut desk).colour, 0, "nobody has chosen it yet");
        desk.click(nth("tone", 3));
        desk.click("done");
        desk.settle();
        let look = ChannelLook {
            colour: 3,
            ..ChannelLook::default()
        };
        assert_eq!(changed(&mut desk), [(what, name.to_string(), look)]);
    }
}

/// A friend may have a newer program.
#[gpui_kit::test]
fn strange_number_is_drawn_as_usual_and_kept(cx: &mut TestAppContext) {
    let mut desk = open_as(cx, false);
    let strange = ChannelLook {
        icon: 200,
        colour: 99,
        place: 77,
    };
    let mut group = with_rooms();
    group.channels[1].look = strange;
    desk.hear(Update::Group(group));
    let [(row, what, _), _] = places();
    change(&mut desk, row);
    assert_eq!(desk.label("tile").as_deref(), Some("как обычно"));
    desk.write("Шахматы");
    desk.click("done");
    desk.settle();
    assert_eq!(changed(&mut desk), [(what, "Шахматы".to_string(), strange)]);
}

/// A dozen of channels is easier to look through with pictures.
#[gpui_kit::test]
fn icon_is_seen_wherever_the_name_is(cx: &mut TestAppContext) {
    let mut desk = open_as(cx, false);
    let mut group = with_rooms();
    let look = ChannelLook {
        icon: 14,
        colour: 2,
        place: 0,
    };
    group.channels[0].look = look;
    group.rooms[0].look = look;
    desk.hear(Update::Group(group));
    desk.click(id("room", [FIRE; 32]));
    desk.settle();
    for sign in ["header-sign", "room-sign"] {
        assert_eq!(desk.label(sign).as_deref(), Some("книга"), "{sign}");
    }
    for row in [id("channel-sign", [1; 32]), id("channel-sign", [FIRE; 32])] {
        assert_eq!(desk.label(row).as_deref(), Some("книга"));
    }
}

#[gpui_kit::test]
fn name_is_seen_on_the_sign_at_once(cx: &mut TestAppContext) {
    let mut desk = open_as(cx, false);
    desk.click("new-channel");
    assert_eq!(sign(&mut desk), "Новый канал");
    desk.click(("kind", ROOM));
    assert_eq!(sign(&mut desk), "Новая комната");
    desk.click("name-field");
    desk.write("Кухня");
    assert_eq!(sign(&mut desk), "Кухня");
}

#[gpui_kit::test]
fn nothing_is_made_without_a_name(cx: &mut TestAppContext) {
    let mut desk = open_as(cx, false);
    desk.click("new-channel");
    desk.settle();
    for name in ["", "  "] {
        desk.write(name);
        desk.click("done");
        desk.press("enter");
        desk.settle();
        assert_eq!(made(&mut desk), []);
        assert!(desk.see("board").is_some(), "it still waits for a name");
    }
}

// ---------- something that is there ----------

#[gpui_kit::test]
fn channel_is_changed_and_deleted_in_one_place(cx: &mut TestAppContext) {
    let mut desk = open_as(cx, true);

    for (row, what, name) in places() {
        change(&mut desk, row.clone());
        assert_eq!(sign(&mut desk), name);
        assert!(desk.see(("kind", CHANNEL)).is_none(), "it stays what it is");

        assert_eq!(desk.label("delete").as_deref(), Some(DELETE));
        assert!(desk.see("consequences").is_none());
        let place = desk.see("delete").unwrap().bounds();
        desk.click("delete");
        desk.settle();
        assert_eq!(deleted(&mut desk), [], "it asks first");
        assert_eq!(desk.label("delete").as_deref(), Some(SURE));
        assert!(desk.see("consequences").is_some());
        let now = desk.see("delete").unwrap().bounds();
        // The kit puts a dialog on whole pixels, so it may move by one.
        let moved = now.origin - place.origin;
        assert!(
            moved.x == px(0.) && moved.y.abs() <= px(1.),
            "it runs from the mouse: {moved:?}"
        );
        desk.click("delete");
        desk.settle();
        assert_eq!(deleted(&mut desk), [what]);
        assert!(desk.see("board").is_none());
    }
}

#[gpui_kit::test]
fn deletion_says_that_nothing_comes_back(cx: &mut TestAppContext) {
    let mut desk = open_as(cx, true);
    let [(row, ..), _] = places();
    change(&mut desk, row);
    desk.click("delete");
    let warning = desk.label("consequences").unwrap();
    assert!(warning.contains("у всех"), "{warning}");
    assert!(warning.contains("Вернуть её не получится"), "{warning}");
}

#[gpui_kit::test]
fn whoever_goes_away_has_changed_their_mind(cx: &mut TestAppContext) {
    let mut desk = open_as(cx, true);
    let [(row, ..), _] = places();
    change(&mut desk, row);
    desk.click("delete");
    assert_eq!(desk.label("delete").as_deref(), Some(SURE));
    desk.hover("name-field");
    assert_eq!(desk.label("delete").as_deref(), Some(DELETE));
    desk.click("delete");
    assert_eq!(deleted(&mut desk), []);
}

#[gpui_kit::test]
fn double_click_does_not_delete(cx: &mut TestAppContext) {
    let mut desk = open_as(cx, true);
    let [(row, ..), _] = places();
    change(&mut desk, row);
    desk.double_click("delete");
    desk.settle();
    assert_eq!(deleted(&mut desk), []);
    assert_eq!(desk.label("delete").as_deref(), Some(SURE));
}

#[gpui_kit::test]
fn only_an_admin_deletes(cx: &mut TestAppContext) {
    let mut desk = open_as(cx, false);
    for (row, ..) in places() {
        change(&mut desk, row);
        assert!(desk.see("done").is_some());
        assert!(desk.see("delete").is_none());
        desk.press("escape");
        desk.settle();
    }
}

// ---------- all of them ----------

type Opening = (&'static str, fn(&mut Desk));

/// How to open each of those that have the most in them.
fn openings() -> [Opening; 4] {
    [
        ("done", |desk| desk.click("new-channel")),
        ("delete", |desk| {
            let [(row, ..), _] = places();
            change(desk, row);
            desk.click("delete");
        }),
        ("swear", |desk| {
            desk.open_tab(tab::COMPUTERS);
            desk.reach("leave");
        }),
        ("copy", |desk| {
            desk.click("invite");
            desk.hear(Update::Secret(
                aravan_ui::link::Question::Invite,
                "aravan://".repeat(40),
            ));
        }),
    ]
}

#[gpui_kit::test]
fn buttons_are_within_reach_in_a_small_window(cx: &mut TestAppContext) {
    let mut desk = open_as(cx, true);
    for (button, open) in openings() {
        desk.resize(1200., 900.);
        open(&mut desk);
        for text in [15, *look::TEXT.end()] {
            desk.at(|_, cx| look::change(cx, |taste| taste.text = text));
            desk.resize(720., 480.);
            desk.settle();
            let board = desk.see("board").expect(button).bounds();
            let button = desk.see(button).expect(button);
            assert!(button.visible(), "{button:?} {text}");
            assert!(f32::from(button.bounds().bottom()) <= 480., "{text}");
            assert!(f32::from(board.top()) >= 0., "{text}");
        }
        desk.at(|_, cx| look::change(cx, |taste| taste.text = 15));
        desk.press("escape");
        desk.settle();
        assert!(desk.see("board").is_none(), "{button}");
        if desk.see("options").is_some() {
            desk.click("close-options");
        }
    }
}

#[gpui_kit::test]
fn still_board_asks_for_no_frames(cx: &mut TestAppContext) {
    let mut desk = open_as(cx, true);
    desk.at(|_, cx| look::change(cx, |taste| taste.motion = Motion::Still));
    for (button, open) in openings() {
        open(&mut desk);
        desk.settle();
        assert!(desk.see("board").is_some(), "{button}");
        assert_eq!(desk.wait(400), 0, "{button}");
        desk.press("escape");
        desk.settle();
        if desk.see("options").is_some() {
            desk.click("close-options");
        }
    }
}

#[gpui_kit::test]
fn board_is_closed_by_its_cross(cx: &mut TestAppContext) {
    let mut desk = open_as(cx, true);
    for (button, open) in openings() {
        open(&mut desk);
        desk.settle();
        desk.click("close-board");
        desk.settle();
        assert!(desk.see("board").is_none(), "{button}");
        if desk.see("options").is_some() {
            desk.click("close-options");
        }
    }
}
