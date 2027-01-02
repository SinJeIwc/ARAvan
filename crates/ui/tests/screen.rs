//! Showing one's own screen and watching that of a friend.

mod common;

use aravan_ui::link::{
    Command, Exhibit, Quality, Shows, Sound, SoundChange, TalkKey, Update, Viewer,
};
use common::{BORYA, Desk, FIRE, ME, VASYA, device, id, open_rooms, seat, user, voice};
use gpui_kit::TestAppContext;

fn exhibits() -> Update {
    let exhibit = |is_window, title: &str, app: Option<&str>| Exhibit {
        is_window,
        title: title.into(),
        app: app.map(Into::into),
        pixels: (2560, 1440),
    };
    Update::Screens(vec![
        exhibit(false, "Экран 1", None),
        exhibit(true, "Ночная смена", Some("Batken")),
    ])
}

/// The person sits in a room with two friends.
fn open_fire<'a>(cx: &'a mut TestAppContext) -> Desk<'a> {
    let mut desk = open_rooms(cx);
    desk.resize(1300., 900.);
    sit(&mut desk, None);
    desk.orders();
    desk
}

fn sit(desk: &mut Desk, who_shows: Option<u8>) {
    let seats = [ME, BORYA, VASYA].map(|who| {
        let mut seat = seat(FIRE, who);
        seat.shows = (who_shows == Some(who)).then_some(Shows { sound: true });
        seat
    });
    desk.hear(Update::Voice(voice(seats.into())));
}

/// Which one, whether it is sharp, how many lines and whether with sound.
fn shown(desk: &mut Desk) -> Option<(Option<usize>, bool, u32, bool)> {
    let orders = desk.orders().into_iter();
    let mut shown = orders.filter_map(|order| match order {
        Command::ShowScreen {
            which,
            sharp,
            lines,
            sound,
            ..
        } => Some((which, sharp, lines, sound)),
        _ => None,
    });
    shown.next_back()
}

/// How many pictures a second are asked for, and how many are remembered.
fn fps(desk: &mut Desk) -> (Option<u32>, Option<u32>) {
    let (mut asked, mut kept) = (None, None);
    for order in desk.orders() {
        match order {
            Command::ShowScreen { fps, .. } => asked = Some(fps),
            Command::Sound(SoundChange::Fps(fps)) => kept = Some(fps),
            _ => {}
        }
    }
    (asked, kept)
}

fn remembered(fps: u32) -> Update {
    let chosen = Sound {
        echo: true,
        noise: true,
        gain: true,
        music: false,
        hold_to_talk: false,
        volume: 100,
        threshold: 0,
        microphone: None,
        speakers: None,
        fps,
    };
    let key = TalkKey::Unset;
    Update::Sound { chosen, key }
}

fn ask(desk: &mut Desk) {
    assert_eq!(desk.label("screen").as_deref(), Some("Показать экран"));
    desk.click("screen");
    desk.settle();
    // The cameras stand in the same list, so both are asked for at once.
    let orders = desk.orders();
    assert!(orders.iter().any(|order| matches!(order, Command::Screens)));
    assert!(orders.iter().any(|order| matches!(order, Command::Cameras)));
}

#[gpui_kit::test]
fn screen_is_chosen_and_shown(cx: &mut TestAppContext) {
    let mut desk = open_fire(cx);
    ask(&mut desk);
    desk.hear(exhibits());
    assert_eq!(desk.is_chosen(("exhibit", 0_usize)), Some(true));
    let label = desk.label(("exhibit", 1_usize));
    assert_eq!(label.as_deref(), Some("Ночная смена, Batken, 2560 × 1440"));
    desk.click(("exhibit", 1_usize));
    assert_eq!(desk.is_chosen(("exhibit", 1_usize)), Some(true));
    desk.click_label("Чётко");
    desk.click_label("1080p");
    desk.click("show");
    desk.settle();
    assert_eq!(shown(&mut desk), Some((Some(1), true, 1080, true)));
    assert!(desk.see("show").is_none(), "there is nothing more to ask");
}

#[gpui_kit::test]
fn system_asks_itself(cx: &mut TestAppContext) {
    let mut desk = open_fire(cx);
    ask(&mut desk);
    desk.hear(Update::Screens(vec![]));
    assert!(desk.see("system-asks").is_some());
    desk.click("show");
    assert_eq!(shown(&mut desk), Some((None, false, 1440, true)));
}

#[gpui_kit::test]
fn quality_is_remembered(cx: &mut TestAppContext) {
    let mut desk = open_fire(cx);
    ask(&mut desk);
    desk.hear(exhibits());
    desk.click_label("Чётко");
    desk.click_label("720p");
    desk.click_label("Со звуком компьютера");
    desk.click("show");
    desk.settle();
    assert_eq!(shown(&mut desk), Some((Some(0), true, 720, false)));
    ask(&mut desk);
    desk.hear(exhibits());
    desk.click("show");
    assert_eq!(shown(&mut desk), Some((Some(0), true, 720, false)));
}

#[gpui_kit::test]
fn pictures_come_as_often_as_chosen(cx: &mut TestAppContext) {
    let mut desk = open_fire(cx);
    desk.hear(remembered(60));
    ask(&mut desk);
    desk.hear(exhibits());
    desk.click("show");
    desk.settle();
    assert_eq!(fps(&mut desk), (Some(60), None), "there is nothing new");

    ask(&mut desk);
    desk.hear(exhibits());
    desk.click_label("120 кадров");
    desk.click("show");
    desk.settle();
    assert_eq!(fps(&mut desk), (Some(120), Some(120)));
    // The program may not have answered yet.
    ask(&mut desk);
    desk.hear(exhibits());
    desk.click("show");
    desk.settle();
    assert_eq!(fps(&mut desk), (Some(120), None));

    // Somebody has changed it in the settings.
    desk.hear(remembered(30));
    ask(&mut desk);
    desk.hear(exhibits());
    desk.click("show");
    desk.settle();
    assert_eq!(fps(&mut desk), (Some(30), None));
}

/// Letters that stay sharp need fewer pictures than any of these.
#[gpui_kit::test]
fn sharp_picture_has_nothing_to_choose(cx: &mut TestAppContext) {
    let mut desk = open_fire(cx);
    ask(&mut desk);
    desk.hear(exhibits());
    assert!(desk.sees_label("120 кадров"));
    desk.click_label("Чётко");
    desk.settle();
    assert!(!desk.sees_label("120 кадров"));
    desk.click_label("Плавно");
    desk.settle();
    assert!(desk.sees_label("120 кадров"));
}

#[gpui_kit::test]
fn list_that_comes_late_is_shown(cx: &mut TestAppContext) {
    let mut desk = open_fire(cx);
    ask(&mut desk);
    assert!(desk.see("looking").is_some());
    desk.click("show");
    assert!(shown(&mut desk).is_none(), "nobody knows yet what");
    desk.hear(exhibits());
    assert!(desk.see("looking").is_none());
    assert!(desk.see(("exhibit", 1_usize)).is_some());

    // What was open the last time may be closed by now.
    desk.press("escape");
    desk.settle();
    ask(&mut desk);
    assert!(desk.see("looking").is_some());
    assert!(desk.see(("exhibit", 1_usize)).is_none());
}

#[gpui_kit::test]
fn show_is_stopped_by_the_same_button(cx: &mut TestAppContext) {
    let mut desk = open_fire(cx);
    for width in [1300., 900.] {
        desk.resize(width, 700.);
        sit(&mut desk, Some(ME));
        let label = desk.label("screen");
        assert_eq!(label.as_deref(), Some("Больше не показывать экран"));
        desk.click("screen");
        assert!(matches!(desk.orders()[..], [Command::StopScreen]));
        sit(&mut desk, None);
        assert_eq!(desk.label("screen").as_deref(), Some("Показать экран"));
    }
    desk.hear(Update::Voice(voice(vec![seat(FIRE, BORYA)])));
    assert!(
        desk.see("screen").is_none(),
        "nobody is there to show it to"
    );
}

#[gpui_kit::test]
fn viewers_are_counted_and_named(cx: &mut TestAppContext) {
    let mut desk = open_fire(cx);
    assert!(desk.see("viewers").is_none());
    sit(&mut desk, Some(ME));
    let label = desk.label("viewers");
    assert_eq!(label.as_deref(), Some("Экран пока никто не смотрит"));
    let quality = Quality {
        width: 1920,
        height: 1080,
        fps: 60,
    };
    let viewer = |who, picture| Viewer {
        user: user(who),
        picture,
    };
    let viewers = vec![viewer(BORYA, Some(quality)), viewer(VASYA, None)];
    desk.hear(Update::Viewers(viewers));
    assert_eq!(desk.label("viewers").as_deref(), Some("Тебя смотрят: 2"));
    let badge = desk.see("viewers").expect("not drawn");
    let about = badge.description();
    let expected = "Боря: 1920 × 1080, 60 кадров в секунду\nВася: сейчас увидит";
    assert_eq!(about, Some(expected));

    sit(&mut desk, None);
    assert!(desk.see("viewers").is_none());
    assert!(desk.see(id("tile", device(ME).0)).is_some());
}
