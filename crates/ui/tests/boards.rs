//! What asks for a name or for a yes: a landscape above, a sign on it, and the
//! buttons that are always within reach.

mod common;

use aravan_protocol::ChannelId;
use aravan_ui::link::{Command, Update};
use aravan_ui::look;
use aravan_ui::motion::Motion;
use common::{Desk, FIRE, channel_id, id, open_rooms, tab, with_rooms};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{ElementId, TestAppContext};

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

fn made(desk: &mut Desk) -> Vec<(&'static str, String)> {
    let made = desk.orders().into_iter().filter_map(|order| match order {
        Command::AddChannel(name) => Some(("channel", name)),
        Command::AddRoom(name) => Some(("room", name)),
        _ => None,
    });
    made.collect()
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
    for (button, other, [kind, turned]) in [
        ("new-channel", ROOM, ["channel", "room"]),
        ("new-room", CHANNEL, ["room", "channel"]),
    ] {
        desk.click(button);
        desk.settle();
        desk.write(" Кино ");
        desk.click("done");
        desk.settle();
        assert_eq!(made(&mut desk), [(kind, "Кино".to_string())]);
        assert!(desk.see("board").is_none());

        desk.click(button);
        desk.settle();
        assert_eq!(desk.is_chosen(("place", other)), Some(false));
        desk.write("Чай");
        desk.click(("place", other));
        desk.click("done");
        desk.settle();
        let made = made(&mut desk);
        assert_eq!(made, [(turned, "Чай".to_string())], "the name is kept");
    }
}

#[gpui_kit::test]
fn name_is_seen_on_the_sign_at_once(cx: &mut TestAppContext) {
    let mut desk = open_as(cx, false);
    desk.click("new-channel");
    assert_eq!(sign(&mut desk), "Новый канал");
    desk.click(("place", ROOM));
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
        assert!(
            desk.see(("place", CHANNEL)).is_none(),
            "it stays what it is"
        );

        assert_eq!(desk.label("delete").as_deref(), Some(DELETE));
        assert!(desk.see("consequences").is_none());
        let place = desk.see("delete").unwrap().bounds();
        desk.click("delete");
        desk.settle();
        assert_eq!(deleted(&mut desk), [], "it asks first");
        assert_eq!(desk.label("delete").as_deref(), Some(SURE));
        assert!(desk.see("consequences").is_some());
        let now = desk.see("delete").unwrap().bounds();
        assert_eq!(now.origin, place.origin, "it does not run from the mouse");
        desk.click("delete");
        desk.settle();
        assert_eq!(deleted(&mut desk), [what]);
        assert!(desk.see("board").is_none());
    }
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
            desk.open_tab(tab::SAFETY);
            desk.click("leave");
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
