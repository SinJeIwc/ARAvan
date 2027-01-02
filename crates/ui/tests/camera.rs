//! Showing one's own face to the friends in the room. A camera stands in the
//! same list as the screens, because to everybody watching it is the same
//! thing: somebody is showing pictures.

mod common;

use aravan_ui::link::{Command, Exhibit, Update};
use common::{BORYA, Desk, FIRE, ME, VASYA, open_rooms, seat, voice};
use gpui_kit::TestAppContext;

fn screens() -> Update {
    Update::Screens(vec![Exhibit {
        is_window: false,
        title: "Экран 1".into(),
        app: None,
        pixels: (2560, 1440),
    }])
}

fn cameras(names: &[&str]) -> Update {
    let one = |name: &&str| Exhibit {
        is_window: false,
        title: (*name).into(),
        app: None,
        // A camera says nothing about its size until it is open.
        pixels: (0, 0),
    };
    Update::Cameras(names.iter().map(one).collect())
}

/// The person sits in a room with two friends and opens the dialog.
fn asking<'a>(cx: &'a mut TestAppContext) -> Desk<'a> {
    let mut desk = open_rooms(cx);
    desk.resize(1300., 900.);
    let seats = [ME, BORYA, VASYA].map(|who| seat(FIRE, who));
    desk.hear(Update::Voice(voice(seats.into())));
    desk.orders();
    desk.click("screen");
    desk.settle();
    desk
}

fn shown(desk: &mut Desk) -> (Option<usize>, Option<usize>) {
    let (mut camera, mut screen) = (None, None);
    for order in desk.orders() {
        match order {
            Command::ShowCamera { which, .. } => camera = Some(which),
            Command::ShowScreen { which, .. } => screen = which,
            _ => {}
        }
    }
    (camera, screen)
}

#[gpui_kit::test]
fn both_are_asked_for_at_once(cx: &mut TestAppContext) {
    let mut desk = asking(cx);
    let orders = desk.orders();
    assert!(orders.iter().any(|o| matches!(o, Command::Screens)));
    assert!(orders.iter().any(|o| matches!(o, Command::Cameras)));
}

#[gpui_kit::test]
fn the_cameras_stand_below_the_screens_and_one_can_be_shown(cx: &mut TestAppContext) {
    let mut desk = asking(cx);
    desk.hear(screens());
    desk.hear(cameras(&["Камера ноутбука"]));
    desk.settle();
    assert_eq!(
        desk.label(("exhibit", 1usize)).as_deref(),
        Some("Камера ноутбука, камера"),
        "the camera stands under the screen"
    );
    desk.click(("exhibit", 1usize));
    desk.click("show");
    desk.settle();
    assert_eq!(
        shown(&mut desk),
        (Some(0), None),
        "the camera, not a screen"
    );
}

/// Pressing "show" without choosing anything shows a screen. A camera in that
/// place would put a face into the room of anybody who pressed the button the
/// way they always do.
#[gpui_kit::test]
fn a_press_without_choosing_never_shows_a_face(cx: &mut TestAppContext) {
    let mut desk = asking(cx);
    desk.hear(screens());
    desk.hear(cameras(&["Камера ноутбука"]));
    desk.settle();
    desk.click("show");
    desk.settle();
    assert_eq!(shown(&mut desk), (None, Some(0)), "a screen went out");
}

/// The numbers in the list and the numbers the program keeps are counted
/// apart, so a camera under the screens has to stay the camera it looks like.
#[gpui_kit::test]
fn a_camera_below_the_screens_is_still_that_camera(cx: &mut TestAppContext) {
    let mut desk = asking(cx);
    desk.hear(screens());
    desk.hear(cameras(&["Камера ноутбука", "Logitech"]));
    desk.click(("exhibit", 2usize));
    desk.click("show");
    desk.settle();
    assert_eq!(shown(&mut desk), (Some(1), None), "the second camera");
}

/// A computer with no camera, or one the system hid from us, must still be
/// able to show a screen.
#[gpui_kit::test]
fn with_no_camera_the_screens_are_there_as_before(cx: &mut TestAppContext) {
    let mut desk = asking(cx);
    desk.hear(screens());
    desk.hear(cameras(&[]));
    desk.click("show");
    desk.settle();
    assert_eq!(shown(&mut desk), (None, Some(0)));
}

/// The answer about the cameras may be slow, and waiting for it would keep
/// the person from showing anything at all.
#[gpui_kit::test]
fn the_screens_do_not_wait_for_the_cameras(cx: &mut TestAppContext) {
    let mut desk = asking(cx);
    desk.hear(screens());
    desk.click("show");
    desk.settle();
    assert_eq!(shown(&mut desk), (None, Some(0)));
}

/// A system that hands out the screen itself sends no list of screens at all
/// -- the portal in Wayland does exactly that. The only rows in sight are
/// then the cameras, and a press must still mean a screen: otherwise the one
/// place where there is nothing to choose from is the one place where the
/// button shows a face.
#[gpui_kit::test]
fn with_no_screens_at_all_a_press_still_means_a_screen(cx: &mut TestAppContext) {
    let mut desk = asking(cx);
    desk.hear(Update::Screens(vec![]));
    desk.hear(cameras(&["Камера ноутбука"]));
    desk.settle();
    assert_eq!(
        desk.is_chosen(("exhibit", 0usize)),
        Some(false),
        "the camera is not chosen by standing alone"
    );
    desk.click("show");
    desk.settle();
    assert_eq!(shown(&mut desk), (None, None), "the system is asked");
}
