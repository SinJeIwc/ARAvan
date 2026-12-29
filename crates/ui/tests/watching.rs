//! Watching the screen of a friend.

mod common;

use std::sync::Arc;
use std::time::Duration;

use aravan_ui::link::{Command, Film, Seat, Shows, Update};
use common::{
    BORYA, Desk, FIRE, GAMES, ME, VASYA, channel_id, device, id, open_rooms, said, seat, voice,
};
use gpui_kit::{ElementId, RenderImage, TestAppContext};
use tokio::sync::watch;

type Projector = watch::Sender<Option<Arc<RenderImage>>>;

fn showing(who: u8, sound: bool) -> Seat {
    Seat {
        shows: Some(Shows { sound }),
        ..seat(FIRE, who)
    }
}

/// The person sits by the fire, and Borya shows a screen there.
fn open_show<'a>(cx: &'a mut TestAppContext) -> Desk<'a> {
    let mut desk = open_rooms(cx);
    desk.resize(1300., 900.);
    let seats = vec![seat(FIRE, ME), showing(BORYA, true), seat(FIRE, VASYA)];
    desk.hear(Update::Voice(voice(seats)));
    desk.page(1, vec![said(BORYA, 0, "Привет")], true);
    desk.settle();
    desk.orders();
    desk
}

fn watch_button(who: u8) -> ElementId {
    id("watch", device(who).0)
}

fn picture() -> Option<Arc<RenderImage>> {
    Film::picture(32, 18, vec![200; 32 * 18 * 4])
}

/// The program answers with a film.
fn begin(desk: &mut Desk, who: u8) -> Projector {
    let (projector, pictures) = watch::channel(None);
    let of = device(who);
    desk.hear(Update::Film(Film { of, pictures }));
    projector.send(picture()).unwrap();
    desk.settle();
    projector
}

fn watched(desk: &mut Desk) -> Projector {
    desk.click(watch_button(BORYA));
    desk.orders();
    begin(desk, BORYA)
}

fn width(desk: &mut Desk) -> f32 {
    let stage = desk.see("stage").expect("there is no screen");
    f32::from(stage.bounds().size.width)
}

fn is_large(desk: &mut Desk) -> bool {
    width(desk) > 500.
}

/// Which channel counts as read, if the window has said anything about it.
fn looks(orders: &[Command]) -> Option<bool> {
    let mut looks = orders.iter().filter_map(|order| match order {
        Command::Look(channel) => Some(channel.is_some()),
        _ => None,
    });
    looks.next_back()
}

fn stops(orders: &[Command]) -> bool {
    let stop = |order: &Command| matches!(order, Command::Watch(None));
    orders.iter().any(stop)
}

#[gpui_kit::test]
fn friend_shows_and_we_watch(cx: &mut TestAppContext) {
    let mut desk = open_show(cx);
    assert!(desk.see(watch_button(VASYA)).is_none());
    let label = desk.label(watch_button(BORYA));
    assert_eq!(label.as_deref(), Some("Смотреть"));
    desk.click(watch_button(BORYA));
    let orders = desk.orders();
    let [Command::Watch(Some(of))] = orders[..] else {
        panic!("{}", orders.len());
    };
    assert_eq!(of, device(BORYA));

    let (projector, pictures) = watch::channel(None);
    desk.hear(Update::Film(Film { of, pictures }));
    assert!(is_large(&mut desk));
    assert!(desk.see("coming").is_some(), "the first picture takes time");
    projector.send(picture()).unwrap();
    desk.settle();
    assert!(desk.see("coming").is_none());
    assert_eq!(
        desk.label("stage").as_deref(),
        Some("Боря показывает экран")
    );
    assert!(desk.see("chat").is_none());
    assert_eq!(looks(&desk.all_orders()), Some(false), "nobody reads it");
    assert!(desk.see(watch_button(BORYA)).is_none(), "we watch already");
}

#[gpui_kit::test]
fn channel_brings_the_talk_back(cx: &mut TestAppContext) {
    let mut desk = open_show(cx);
    let projector = watched(&mut desk);
    desk.all_orders();
    // Even the one that is open.
    desk.click(id("channel", channel_id(1).0.0));
    desk.settle();
    assert!(desk.see("chat").is_some());
    assert!(!is_large(&mut desk));
    let orders = desk.all_orders();
    assert_eq!(looks(&orders), Some(true));
    assert!(!stops(&orders) && !projector.is_closed(), "it goes on");
    desk.write("вижу");
    assert_eq!(desk.field(), "вижу", "one can write at once");
}

#[gpui_kit::test]
fn small_screen_grows_again(cx: &mut TestAppContext) {
    let mut desk = open_show(cx);
    let _projector = watched(&mut desk);
    for (width, height) in [(1300., 900.), (900., 560.), (1300., 480.)] {
        desk.resize(width, height);
        desk.settle();
        assert!(is_large(&mut desk), "{width}");
        desk.click("shrink");
        desk.settle();
        assert!(!is_large(&mut desk), "{width}");
        assert!(desk.see("chat").is_some());
        assert!(desk.see("leave").is_some());
        desk.click_label("Развернуть экран");
        desk.settle();
    }
}

#[gpui_kit::test]
fn screen_that_is_over_gives_the_talk_back(cx: &mut TestAppContext) {
    let mut desk = open_show(cx);
    let projector = watched(&mut desk);
    drop(projector);
    desk.settle();
    assert!(desk.see("stage").is_none());
    assert!(desk.see("chat").is_some());
    assert!(desk.see(watch_button(BORYA)).is_some(), "maybe once more");

    let projector = watched(&mut desk);
    desk.all_orders();
    desk.click("stop-watching");
    desk.settle();
    assert!(desk.see("stage").is_none());
    assert!(stops(&desk.all_orders()) && projector.is_closed());
}

#[gpui_kit::test]
fn escape_leaves_the_whole_monitor(cx: &mut TestAppContext) {
    let mut desk = open_show(cx);
    let projector = watched(&mut desk);
    let is_whole = |desk: &mut Desk| {
        let full = desk.at(|window, _| window.is_fullscreen());
        assert_eq!(full, desk.see("room").is_none());
        full
    };
    desk.click("whole");
    desk.settle();
    assert!(is_whole(&mut desk));
    desk.press("escape");
    desk.settle();
    assert!(!is_whole(&mut desk) && is_large(&mut desk));

    desk.double_click("film");
    desk.settle();
    assert!(is_whole(&mut desk));
    desk.double_click("film");
    desk.settle();
    assert!(!is_whole(&mut desk));

    // The person does not stay before a window without edges.
    desk.click("whole");
    desk.settle();
    drop(projector);
    desk.settle();
    assert!(!is_whole(&mut desk));
    assert!(desk.see("chat").is_some());
}

#[gpui_kit::test]
fn line_hides_when_the_mouse_rests(cx: &mut TestAppContext) {
    let mut desk = open_show(cx);
    let _projector = watched(&mut desk);
    desk.wait(5000);
    assert!(desk.see("whole").is_some(), "it has a place of its own");
    desk.click("whole");
    desk.settle();
    desk.point(400., 400.);
    assert!(desk.see("shrink").is_some());
    desk.wait(2500);
    assert!(desk.see("shrink").is_none());
    // Windows tells about a mouse that rests, too.
    desk.point(400., 400.);
    assert!(desk.see("shrink").is_none());
    desk.point(400., 420.);
    assert!(desk.see("shrink").is_some());
    desk.hover("shrink");
    desk.wait(2500);
    assert!(desk.see("shrink").is_some(), "the mouse is on it");
}

#[gpui_kit::test]
fn nobody_watches_after_leaving_the_room(cx: &mut TestAppContext) {
    let friends = || vec![showing(BORYA, true), seat(FIRE, VASYA)];
    let left = friends();
    let mut moved = friends();
    moved.push(seat(GAMES, ME));
    let stopped = vec![seat(FIRE, BORYA), seat(FIRE, ME)];
    let mut desk = open_show(cx);
    for seats in [left, moved, stopped] {
        let mut together = friends();
        together.push(seat(FIRE, ME));
        desk.hear(Update::Voice(voice(together)));
        desk.settle();
        let projector = watched(&mut desk);
        desk.all_orders();
        desk.hear(Update::Voice(voice(seats)));
        desk.settle();
        assert!(desk.see("stage").is_none());
        assert!(stops(&desk.all_orders()) && projector.is_closed());
    }
}

#[gpui_kit::test]
fn screen_is_for_those_who_are_in_the_room(cx: &mut TestAppContext) {
    let mut desk = open_show(cx);
    desk.hear(Update::Voice(voice(vec![showing(BORYA, false)])));
    desk.settle();
    assert!(desk.see(watch_button(BORYA)).is_none());
    let tile = desk.label(id("tile", device(BORYA).0));
    assert_eq!(tile.as_deref(), Some("Боря, показывает экран"));
    // The answer comes when we have left already.
    let (projector, pictures) = watch::channel(None);
    let of = device(BORYA);
    desk.hear(Update::Film(Film { of, pictures }));
    desk.settle();
    assert!(desk.see("stage").is_none());
    assert!(stops(&desk.all_orders()) && projector.is_closed());
}

#[gpui_kit::test]
fn second_show_takes_the_place_of_the_first(cx: &mut TestAppContext) {
    let mut desk = open_show(cx);
    let seats = vec![seat(FIRE, ME), showing(BORYA, true), showing(VASYA, false)];
    desk.hear(Update::Voice(voice(seats)));
    let first = watched(&mut desk);
    assert!(desk.sees_label("Громкость экрана"));
    desk.click("shrink");
    desk.settle();
    desk.click(watch_button(VASYA));
    let second = begin(&mut desk, VASYA);
    assert!(first.is_closed() && !second.is_closed());
    assert!(is_large(&mut desk));
    assert_eq!(
        desk.label("stage").as_deref(),
        Some("Вася показывает экран")
    );
    assert!(!desk.sees_label("Громкость экрана"), "there is no sound");
    assert!(!stops(&desk.all_orders()), "the program knows it itself");
}

#[gpui_kit::test]
fn panel_lies_beside_the_screen_or_over_it(cx: &mut TestAppContext) {
    let mut desk = open_show(cx);
    let _projector = watched(&mut desk);
    for (width, beside) in [(1600., true), (1050., false)] {
        desk.resize(width, 800.);
        desk.settle();
        let alone = desk.see("stage").unwrap().bounds();
        desk.press("secondary-f");
        desk.settle();
        let stage = desk.see("stage").unwrap().bounds();
        let panel = desk.see("panel").unwrap().bounds();
        assert_eq!(stage.right() <= panel.left(), beside);
        assert!(panel.right() <= alone.right() + gpui_kit::px(1.));
        desk.click("close-search");
        desk.settle();
        assert_eq!(desk.see("stage").unwrap().bounds(), alone);
    }
}

#[gpui_kit::test]
fn settings_shrink_the_screen_of_a_friend(cx: &mut TestAppContext) {
    let mut desk = open_show(cx);
    let projector = watched(&mut desk);
    for way in ["settings", "sound"] {
        assert!(is_large(&mut desk));
        desk.click(way);
        desk.settle();
        let sheet = desk.see("options").expect("not drawn").bounds();
        let stage = desk.see("stage").expect("it is small now").bounds();
        assert!(!sheet.intersects(&stage), "{way}: {sheet:?} {stage:?}");
        assert!(!projector.is_closed());
        // Whoever makes it large again wants to see it.
        desk.click("grow");
        desk.settle();
        assert!(desk.see("options").is_none(), "{way}");
    }
}

#[gpui_kit::test]
fn button_does_not_cover_the_face(cx: &mut TestAppContext) {
    let mut desk = open_show(cx);
    let mut tiles = 0;
    // The last one is narrow, so the room is a strip there.
    let sizes = (480..=1000).step_by(40).map(|height| (1300, height));
    for (width, height) in sizes.chain([(860, 640)]) {
        desk.resize(width as f32, height as f32);
        // Low tiles are rows, and there everything stands side by side.
        let Some(face) = desk.see(id("face", device(BORYA).0)) else {
            continue;
        };
        tiles += 1;
        let (face, button) = (
            face.bounds(),
            desk.see(watch_button(BORYA)).unwrap().bounds(),
        );
        let middle = face.center();
        let near = gpui_kit::point(
            middle.x.clamp(button.left(), button.right()),
            middle.y.clamp(button.top(), button.bottom()),
        );
        let away = (near - middle).magnitude() as f32 - f32::from(face.size.width) / 2.;
        assert!(away > -1., "{width}x{height}: {away}");
    }
    assert!(tiles > 5);
}

#[gpui_kit::test]
fn button_leaves_place_for_the_name(cx: &mut TestAppContext) {
    let mut desk = open_show(cx);
    let friends = (10..16).map(|who| seat(FIRE, who));
    let seats = [seat(FIRE, ME), showing(BORYA, true), seat(FIRE, VASYA)];
    desk.hear(Update::Voice(voice(
        seats.into_iter().chain(friends).collect(),
    )));
    desk.resize(860., 640.);
    desk.settle();
    let mut width = |who: u8| {
        let tile = desk.see(id("tile", device(who).0)).unwrap();
        f32::from(tile.bounds().size.width)
    };
    let (with, without) = (width(BORYA), width(VASYA));
    let button = desk.see(watch_button(BORYA)).unwrap().bounds();
    assert!(
        with >= without + f32::from(button.size.width),
        "{with} {without}"
    );
}

/// What the window has said about its monitor since the last time.
fn monitors(desk: &mut Desk) -> Vec<Option<u32>> {
    let orders = desk.all_orders().into_iter();
    let told = orders.filter_map(|order| match order {
        Command::Monitor(fps) => Some(fps),
        _ => None,
    });
    told.collect()
}

/// A friend does not have to send more than can be seen.
#[gpui_kit::test]
fn window_tells_how_quick_its_monitor_is(cx: &mut TestAppContext) {
    let mut desk = common::open(cx);
    assert_eq!(monitors(&mut desk), [Some(60)]);
    let id = desk.at(|window, cx| window.display(cx).unwrap().id());
    // A monitor with 143.98 pictures, then one that nobody knows.
    for (interval, fps) in [(Some(6_945), Some(144)), (None, None)] {
        let interval = interval.map(Duration::from_micros);
        desk.cx
            .simulate_display_refresh_interval_change(id, interval);
        assert_eq!(monitors(&mut desk), [fps]);
    }
    // It is where it was.
    desk.resize(900., 600.);
    assert_eq!(monitors(&mut desk), []);
}
