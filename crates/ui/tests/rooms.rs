//! Voice rooms: who is there, how to get in and what is heard.

mod common;

use aravan_protocol::{ChannelId, UserId};
use aravan_ui::link::{Command, Update, Voice};
use aravan_ui::look;
use aravan_ui::motion::Motion;
use common::{
    BORYA, Desk, FIRE, GAMES, ME, VASYA, channel_id, device, id, open_rooms, seat, user, voice,
    with_rooms,
};
use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{ElementId, Modifiers, TestAppContext, VisualTestContext, point, px};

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
    second.device = device(77);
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
    desk.click("done");
    let orders = desk.orders();
    let names = orders.iter().filter_map(|order| match order {
        Command::AddChannel {
            name,
            for_voice: true,
            ..
        } => Some(name.as_str()),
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

fn tile(who: u8) -> ElementId {
    id("tile", device(who).0)
}

fn entered(desk: &mut Desk) -> Vec<ChannelId> {
    let orders = desk.orders().into_iter();
    let rooms = orders.filter_map(|order| match order {
        Command::Enter(room) => Some(room),
        _ => None,
    });
    rooms.collect()
}

#[gpui_kit::test]
fn person_enters_and_leaves_by_the_button(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    assert!(desk.see("room").is_none(), "nobody has opened any");
    desk.click(row(FIRE));
    desk.settle();
    assert_eq!(desk.label("room").as_deref(), Some("Костёр, никого"));
    assert_eq!(desk.label("enter").as_deref(), Some("Зайти"));
    desk.click("enter");
    assert_eq!(entered(&mut desk), [channel_id(FIRE)]);
    // A headset may take seconds to wake up.
    assert_eq!(desk.label("enter").as_deref(), Some("Захожу…"));
    desk.click("enter");
    assert!(entered(&mut desk).is_empty(), "once is enough");

    desk.hear(Update::Voice(voice(vec![seat(FIRE, ME)])));
    assert!(desk.see("enter").is_none());
    assert_eq!(desk.label(tile(ME)).as_deref(), Some("Аня"));
    desk.click("leave");
    let left = |order: &Command| matches!(order, Command::Leave);
    assert!(desk.orders().iter().any(left));
    desk.hear(Update::Voice(voice(vec![])));
    assert_eq!(desk.label("enter").as_deref(), Some("Зайти"));
}

#[gpui_kit::test]
fn second_click_does_not_bring_them_back(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    desk.hear(Update::Voice(voice(vec![seat(FIRE, ME)])));
    desk.settle();
    let way_out = desk.see("leave").expect("not drawn").bounds().center();
    desk.click_at(way_out, 1);
    let left = |order: &Command| matches!(order, Command::Leave);
    assert!(desk.orders().iter().any(left));
    desk.hear(Update::Voice(voice(vec![])));
    assert!(desk.see("enter").is_some(), "in the same place");
    desk.click_at(way_out, 2);
    assert!(entered(&mut desk).is_empty());
    desk.click_at(way_out, 1);
    assert_eq!(entered(&mut desk), [channel_id(FIRE)]);
}

#[gpui_kit::test]
fn on_the_way_to_another_room(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    let mut borya = seat(GAMES, BORYA);
    desk.hear(Update::Voice(voice(vec![seat(FIRE, ME), borya.clone()])));
    desk.click(row(GAMES));
    desk.click("enter");
    assert_eq!(entered(&mut desk), [channel_id(GAMES)]);
    borya.muted = true;
    desk.hear(Update::Voice(voice(vec![seat(FIRE, ME), borya.clone()])));
    assert_eq!(desk.label("enter").as_deref(), Some("Захожу…"));
    desk.click("enter");
    assert!(entered(&mut desk).is_empty(), "once is enough");

    // They have thought better of it.
    desk.click("close-room");
    desk.click("leave");
    desk.hear(Update::Voice(voice(vec![borya])));
    desk.click(row(GAMES));
    assert_eq!(desk.label("enter").as_deref(), Some("Зайти"));
}

#[gpui_kit::test]
fn whoever_could_not_come_in_can_try_again(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    desk.click(row(FIRE));
    desk.settle();
    desk.click("enter");
    desk.orders();
    desk.hear(Update::Failed {
        draft: None,
        text: "Микрофон занят".into(),
    });
    assert_eq!(desk.label("enter").as_deref(), Some("Зайти"));
    desk.click("enter");
    assert_eq!(entered(&mut desk), [channel_id(FIRE)]);
}

#[gpui_kit::test]
fn room_with_friends_is_open_from_the_start(cx: &mut TestAppContext) {
    let mut desk = common::open_group(cx);
    desk.hear(Update::Group(with_rooms()));
    let seats = vec![seat(GAMES, BORYA), seat(GAMES, VASYA)];
    desk.hear(Update::Voice(voice(seats)));
    let label = desk.label("room");
    assert_eq!(label.as_deref(), Some("Рейд, 2 человека"));
    desk.click("close-room");
    assert!(desk.see("room").is_none());
    desk.hear(Update::Voice(voice(vec![seat(GAMES, BORYA)])));
    assert!(desk.see("room").is_none(), "the person has closed it");
}

#[gpui_kit::test]
fn own_room_comes_to_the_front(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    desk.click(row(FIRE));
    desk.hear(Update::Voice(voice(vec![seat(GAMES, ME)])));
    assert_eq!(desk.label("room").as_deref(), Some("Рейд, 1 человек"));
    assert!(desk.see("close-room").is_none(), "it cannot be lost");
    // A look into another one, and back.
    desk.click(row(FIRE));
    assert_eq!(desk.label("room").as_deref(), Some("Костёр, никого"));
    assert_eq!(desk.label("enter").as_deref(), Some("Перейти сюда"));
    desk.click("close-room");
    assert_eq!(desk.label("room").as_deref(), Some("Рейд, 1 человек"));
}

#[gpui_kit::test]
fn way_out_is_always_in_sight(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    let crowd: Vec<_> = (1..=10).map(|who| seat(FIRE, who)).collect();
    for (width, height, text) in [
        (1180., 480., 15),
        (1180., 480., 18),
        (1180., 760., 15),
        (720., 480., 18),
        (1000., 700., 15),
    ] {
        desk.at(|_, cx| look::change(cx, |taste| taste.text = text));
        desk.resize(width, height);
        desk.hear(Update::Voice(voice(crowd.clone())));
        let way_out = desk.see("leave").expect("not drawn").bounds();
        let size = format!("{width}x{height} {text}");
        assert!(f32::from(way_out.bottom()) <= height, "{size}");
        assert!(f32::from(way_out.right()) <= width, "{size}");
        assert!(f32::from(way_out.size.height) > 40., "{size}");
        // Whatever does not fit can be scrolled to, but it is never squashed.
        let first = desk.see(tile(1)).expect("not drawn").bounds();
        let second = desk.see(tile(2)).expect("not drawn").bounds();
        assert!(f32::from(first.size.height) >= 38., "{size}: {first:?}");
        assert!(!first.intersects(&second), "{size}");
    }
}

#[gpui_kit::test]
fn two_computers_of_one_friend_are_two_tiles(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    let mut laptop = seat(FIRE, BORYA);
    laptop.device = device(77);
    (laptop.muted, laptop.deaf) = (true, true);
    desk.click(row(FIRE));
    desk.hear(Update::Voice(voice(vec![seat(FIRE, BORYA), laptop])));
    assert_eq!(desk.label(tile(BORYA)).as_deref(), Some("Боря"));
    let laptop = desk.label(tile(77));
    assert_eq!(laptop.as_deref(), Some("Боря, ничего не слышит"));
    let mut quiet = seat(FIRE, BORYA);
    quiet.muted = true;
    desk.hear(Update::Voice(voice(vec![quiet])));
    let label = desk.label(tile(BORYA));
    assert_eq!(label.as_deref(), Some("Боря, микрофон выключен"));
    desk.settle();
    assert!(desk.see(tile(77)).is_none());
}

/// Around a face there may be a frame, and it is larger than the face.
#[gpui_kit::test]
fn frame_leaves_place_for_the_name(cx: &mut TestAppContext) {
    const FRAME: f32 = 1.62;
    let mut desk = open_rooms(cx);
    let mut seen = 0;
    for people in 1..=8 {
        let seats = [ME].into_iter().chain(20..19 + people);
        desk.hear(Update::Voice(voice(
            seats.map(|who| seat(FIRE, who)).collect(),
        )));
        // The last one is narrow, so the room is a strip there.
        for (width, height) in [(1180., 500.), (1180., 760.), (1300., 1000.), (860., 640.)] {
            desk.resize(width, height);
            desk.settle();
            let Some(face) = desk.see(id("face", device(ME).0)) else {
                continue;
            };
            seen += 1;
            let name = desk.see(id("name", device(ME).0)).unwrap().bounds();
            let face = face.bounds();
            let around = (FRAME - 1.) / 2. * f32::from(face.size.width);
            let place = f32::from(name.top() - face.bottom());
            assert!(place >= around - 1., "{people} {height}: {place} {around}");
            let above = f32::from(face.top() - desk.see(tile(ME)).unwrap().bounds().top());
            assert!(above >= around - 1., "{people} {height}: {above} {around}");
        }
    }
    assert!(seen > 15, "{seen}");
}

#[gpui_kit::test]
fn tile_grows_and_shrinks(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    desk.resize(1400., 900.);
    desk.click(row(FIRE));
    let two = [seat(FIRE, ME), seat(FIRE, BORYA)];
    desk.hear(Update::Voice(voice(two.to_vec())));
    let height = |desk: &mut Desk, who| {
        let tile = desk.see(tile(who))?;
        Some(f32::from(tile.bounds().size.height))
    };
    let whole = height(&mut desk, BORYA).unwrap();
    let vasya = [two.to_vec(), vec![seat(FIRE, VASYA)]].concat();
    assert!(desk.updates.send(Update::Voice(voice(vasya))).is_ok());
    desk.wait(60);
    let halfway = height(&mut desk, VASYA).unwrap();
    desk.settle();
    let third = height(&mut desk, VASYA).unwrap();
    assert!(
        halfway < third && third < whole,
        "{halfway} {third} {whole}"
    );
    assert_eq!(desk.wait(500), 0, "and nothing is drawn afterwards");

    let without = Update::Voice(voice(two.to_vec()));
    assert!(desk.updates.send(without).is_ok());
    desk.wait(60);
    let halfway = height(&mut desk, VASYA).unwrap();
    assert!(halfway < third, "{halfway}");
    desk.settle();
    assert!(desk.see(tile(VASYA)).is_none());
    assert_eq!(height(&mut desk, BORYA), Some(whole));
    assert_eq!(desk.label("room").as_deref(), Some("Костёр, 2 человека"));
}

#[gpui_kit::test]
fn deleted_room_closes(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    desk.click(row(GAMES));
    assert!(desk.see("room").is_some());
    let mut group = with_rooms();
    group.rooms.pop();
    desk.hear(Update::Group(group));
    assert!(desk.see("room").is_none());
}

#[gpui_kit::test]
fn whoever_speaks_is_in_a_ring(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    desk.hear(Update::Voice(voice(vec![
        seat(FIRE, ME),
        seat(FIRE, BORYA),
    ])));
    let ring = |who| id("ring", device(who).0);
    assert!(desk.see(ring(BORYA)).is_none());
    let speaks = |loud| Update::Loud(vec![(device(ME), 0.), (device(BORYA), loud)]);
    for motion in [Motion::All, Motion::Calm, Motion::Still] {
        desk.at(|_, cx| look::change(cx, |taste| taste.motion = motion));
        desk.hear(speaks(0.8));
        assert!(desk.see(ring(BORYA)).is_some(), "{motion:?}");
        assert!(desk.see(ring(ME)).is_none(), "{motion:?}");
        desk.hear(speaks(0.));
        desk.settle();
        assert!(desk.see(ring(BORYA)).is_none(), "{motion:?}");
    }
    desk.hear(speaks(0.8));
    desk.hear(Update::Voice(voice(vec![seat(GAMES, BORYA)])));
    desk.click(row(GAMES));
    assert!(
        desk.see(ring(BORYA)).is_none(),
        "we do not hear them any more"
    );
}

// ---------- a narrow window ----------

#[gpui_kit::test]
fn room_lies_over_the_talk_in_a_narrow_window(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    desk.hear(Update::Voice(voice(vec![seat(FIRE, BORYA)])));
    desk.click(row(FIRE));
    desk.resize(1180., 760.);
    let see = |desk: &mut Desk, what: &'static str| desk.see(what).expect("not drawn").bounds();
    let (room, chat) = (see(&mut desk, "room"), see(&mut desk, "chat"));
    assert!(room.left() > chat.right(), "beside it");
    assert!((f32::from(room.size.width) - 250.).abs() < 1.);

    desk.resize(860., 760.);
    let (room, chat) = (see(&mut desk, "room"), see(&mut desk, "chat"));
    assert!(room.bottom() < chat.top(), "over it");
    assert!((f32::from(room.size.height) - 96.).abs() < 1.);
    assert!((room.left() - chat.left()).abs() < px(1.));
    assert!((room.right() - chat.right()).abs() < px(1.));
    assert!(desk.see("enter").is_some());

    desk.click("close-room");
    let without = see(&mut desk, "chat");
    assert!(without.top() < chat.top());
}

#[gpui_kit::test]
fn panel_and_room_share_the_window(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    desk.click(row(FIRE));
    for (width, over) in [(1500., false), (1180., true), (1010., true), (860., true)] {
        desk.resize(width, 760.);
        let chat = desk.see("chat").expect("not drawn").bounds();
        desk.press("secondary-f");
        desk.settle();
        let panel = desk.see("panel").expect("not drawn").bounds();
        let room = desk.see("room").expect("not drawn").bounds();
        assert!(!panel.intersects(&room), "{width}: {panel:?} {room:?}");
        let now = desk.see("chat").expect("not drawn").bounds();
        assert_eq!(now == chat, over, "{width}");
        assert!(now.size.width > px(390.), "{width}: {now:?}");
        desk.press("escape");
        desk.settle();
    }
}

// ---------- how loud friends are ----------

fn volumes(desk: &mut Desk) -> Vec<(UserId, f32)> {
    let orders = desk.orders().into_iter();
    let volumes = orders.filter_map(|order| match order {
        Command::Volume { friend, volume } => Some((friend, volume)),
        _ => None,
    });
    volumes.collect()
}

#[gpui_kit::test]
fn friend_can_be_made_quieter(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    desk.resize(1300., 900.);
    desk.hear(Update::Volumes([(user(VASYA), 0.5)].into()));
    let seats = vec![seat(FIRE, ME), seat(FIRE, BORYA), seat(FIRE, VASYA)];
    desk.hear(Update::Voice(voice(seats)));
    let button = |who| id("volume", device(who).0);
    assert!(desk.see(button(ME)).is_none(), "nobody hears themselves");

    let label = desk.label(button(VASYA));
    assert_eq!(label.as_deref(), Some("Громкость: 50 %"));
    desk.click(button(BORYA));
    desk.settle();
    let slider = desk.at(|window, _| window.find_by_label("Громкость").bounds());
    let quiet = slider.origin + point(slider.size.width * 0.25, slider.size.height * 0.5);
    VisualTestContext::from_window(desk.window, desk.cx)
        .simulate_click(quiet, Modifiers::default());
    desk.settle();
    let sent = volumes(&mut desk);
    let (friend, volume) = *sent.last().expect("nobody has told the program");
    assert_eq!(friend, user(BORYA));
    assert!((0.4..=0.6).contains(&volume), "{volume}");
    assert!((volume * 20.).fract().abs() < 0.001, "{volume}");
}

#[gpui_kit::test]
fn number_of_friends_does_not_push_the_name_away(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    desk.resize(1180., 760.);
    desk.click(row(FIRE));
    let wide = |desk: &mut Desk| {
        let name = desk.see("room-name").expect("no name");
        f32::from(name.bounds().size.width)
    };
    let alone = wide(&mut desk);
    let seats = [BORYA, VASYA].map(|who| seat(FIRE, who));
    desk.hear(Update::Voice(voice(seats.into())));
    assert_eq!(wide(&mut desk), alone);
}

/// There is nobody to play a sound to until the person sits down.
#[gpui_kit::test]
fn the_soundboard_comes_with_the_room(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    desk.hear(Update::Voice(voice(vec![])));
    assert!(desk.see("soundboard").is_none(), "nowhere to play it");
    desk.hear(Update::Voice(voice(vec![seat(FIRE, ME)])));
    assert!(desk.see("soundboard").is_some(), "now there is a room");
}

/// The folder belongs to the person, so it is looked at again on every
/// opening rather than remembered from the first one.
#[gpui_kit::test]
fn opening_the_soundboard_asks_what_is_in_the_folder(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    desk.hear(Update::Voice(voice(vec![seat(FIRE, ME)])));
    desk.orders();
    desk.click("soundboard");
    let asked = desk.orders();
    let asked = asked.iter().filter(|o| matches!(o, Command::AskSounds));
    assert_eq!(asked.count(), 1);
}

#[gpui_kit::test]
fn an_empty_folder_says_where_the_sounds_go(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    desk.hear(Update::Voice(voice(vec![seat(FIRE, ME)])));
    desk.click("soundboard");
    desk.hear(Update::Sounds(vec![]));
    assert!(desk.sees_label("Саундпад"));
    assert!(
        desk.see(("sound", 0usize)).is_none(),
        "there is nothing to press"
    );
}

#[gpui_kit::test]
fn a_press_plays_the_sound_that_was_pressed(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    desk.hear(Update::Voice(voice(vec![seat(FIRE, ME)])));
    desk.click("soundboard");
    desk.hear(Update::Sounds(vec!["рог".into(), "барабан".into()]));
    desk.orders();
    desk.click(("sound", 1usize));
    let played = desk.orders().into_iter().find_map(|order| match order {
        Command::PlaySound(name) => Some(name),
        _ => None,
    });
    assert_eq!(played.as_deref(), Some("барабан"));
}
