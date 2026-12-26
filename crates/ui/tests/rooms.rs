//! Voice rooms: who is there, how to get in and what is heard.

mod common;

use aravan_ui::link::{Command, Update, Voice};
use common::{
    BORYA, Desk, FIRE, GAMES, ME, VASYA, channel_id, id, open_rooms, seat, user, voice, with_rooms,
};
use gpui_kit::{ElementId, TestAppContext};

fn row(room: u8) -> ElementId {
    id("room", [room; 32])
}

fn sits(who: u8) -> ElementId {
    id("seat", user(who).0)
}

fn top(desk: &mut Desk, what: ElementId) -> f32 {
    f32::from(desk.see(what).expect("not drawn").bounds().top())
}

/// Who is to be heard, as the window has asked.
fn hushed(desk: &mut Desk) -> Vec<(bool, bool)> {
    let orders = desk.orders().into_iter();
    let hush = orders.filter_map(|order| match order {
        Command::Hush { muted, deaf } => Some((muted, deaf)),
        _ => None,
    });
    hush.collect()
}

#[gpui_kit::test]
fn rooms_stand_apart_from_channels(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    assert!(desk.sees_label("Комнаты"));
    assert_eq!(desk.label(row(FIRE)).as_deref(), Some("Костёр, никого"));
    let last_channel = top(&mut desk, id("channel", channel_id(2).0.0));
    let (fire, games) = (top(&mut desk, row(FIRE)), top(&mut desk, row(GAMES)));
    let friend = top(&mut desk, id("friend", user(BORYA).0));
    assert!(last_channel < fire && fire < games && games < friend);
}

#[gpui_kit::test]
fn faces_are_seen_under_the_room(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    assert!(desk.see(sits(BORYA)).is_none());
    let mut second = seat(FIRE, BORYA);
    second.device = common::device(77);
    let seats = vec![seat(FIRE, BORYA), second, seat(FIRE, VASYA)];
    desk.hear(Update::Voice(voice(seats)));
    let label = desk.label(row(FIRE));
    assert_eq!(label.as_deref(), Some("Костёр, 2 человека"));
    let (name, next) = (top(&mut desk, row(FIRE)), top(&mut desk, row(GAMES)));
    for who in [BORYA, VASYA] {
        let face = top(&mut desk, sits(who));
        assert!(name < face && face < next, "{name} {face} {next}");
    }
    desk.hear(Update::Voice(voice(vec![seat(GAMES, BORYA)])));
    assert!(top(&mut desk, sits(BORYA)) > top(&mut desk, row(GAMES)));
    assert!(desk.see(sits(VASYA)).is_none());
}

#[gpui_kit::test]
fn friend_in_a_room_is_said_to_be_there(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    let borya = id("friend", user(BORYA).0);
    assert_eq!(desk.label(borya.clone()).as_deref(), Some("Боря, в сети"));
    desk.hear(Update::Voice(voice(vec![seat(FIRE, BORYA)])));
    assert_eq!(desk.label(borya).as_deref(), Some("Боря, в голосе"));
    let vasya = desk.label(id("friend", user(VASYA).0));
    assert_eq!(vasya.as_deref(), Some("Вася, в сети"));
}

#[gpui_kit::test]
fn microphone_and_ears_are_next_to_the_name(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    let hear = |desk: &mut Desk, (muted, deaf)| {
        let voice = voice(vec![]);
        let voice = Voice {
            muted,
            deaf,
            ..voice
        };
        desk.hear(Update::Voice(voice));
    };
    // What the person has and presses, and what comes out of it.
    for (now, button, then) in [
        ((false, false), "microphone", (true, false)),
        ((true, false), "microphone", (false, false)),
        ((false, false), "ears", (false, true)),
        ((true, false), "ears", (true, true)),
        // The microphone is as it was before the ears.
        ((true, true), "ears", (true, false)),
        ((false, true), "ears", (false, false)),
        // Whoever wants to speak wants to hear the answer.
        ((false, true), "microphone", (false, false)),
        ((true, true), "microphone", (false, false)),
    ] {
        hear(&mut desk, now);
        desk.orders();
        desk.click(button);
        assert_eq!(hushed(&mut desk), [then], "{now:?} {button}");
    }
    hear(&mut desk, (false, false));
    let label = desk.label("microphone");
    assert_eq!(label.as_deref(), Some("Выключить микрофон"));
    assert_eq!(desk.label("ears").as_deref(), Some("Выключить звук"));
    hear(&mut desk, (false, true));
    let label = desk.label("microphone");
    assert_eq!(label.as_deref(), Some("Включить микрофон"));
    assert_eq!(desk.label("ears").as_deref(), Some("Включить звук"));
}

#[gpui_kit::test]
fn new_room_gets_a_name(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    desk.click("new-room");
    desk.settle();
    desk.write(" Кухня ");
    desk.click("create-room");
    let orders = desk.orders();
    let names = orders.iter().filter_map(|order| match order {
        Command::AddRoom(name) => Some(name.as_str()),
        _ => None,
    });
    assert_eq!(names.collect::<Vec<_>>(), ["Кухня"]);
}

#[gpui_kit::test]
fn group_without_rooms_can_have_the_first_one(cx: &mut TestAppContext) {
    let mut desk = common::open_group(cx);
    let place = desk.see("new-room").expect("not drawn").bounds();
    assert!(f32::from(place.size.width) > 150., "it is easy to find");
    let mut group = with_rooms();
    group.rooms.truncate(1);
    desk.hear(Update::Group(group));
    let place = desk.see("new-room").expect("not drawn").bounds();
    assert!(f32::from(place.size.width) < 60.);
}

#[gpui_kit::test]
fn second_click_comes_in(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    let entered = |desk: &mut Desk| {
        let orders = desk.orders().into_iter();
        let rooms = orders.filter_map(|order| match order {
            Command::Enter(room) => Some(room),
            _ => None,
        });
        rooms.collect::<Vec<_>>()
    };
    desk.click(row(FIRE));
    assert!(
        entered(&mut desk).is_empty(),
        "nobody has asked to be heard"
    );
    desk.double_click(row(FIRE));
    assert_eq!(entered(&mut desk), [channel_id(FIRE)]);
    desk.hear(Update::Voice(voice(vec![seat(FIRE, ME)])));
    desk.double_click(row(FIRE));
    assert!(entered(&mut desk).is_empty(), "already there");
}
