//! What is seen when a friend enters a voice room.

mod common;

use aravan_protocol::Look;
use aravan_ui::link::{Seat, Update};
use aravan_ui::look;
use aravan_ui::motion::Motion;
use common::{BORYA, Desk, FIRE, ME, VASYA, id, open_rooms, seat, voice, with_rooms};
use gpui_kit::TestAppContext;

const SALUTE: u16 = 2;

/// Everybody has chosen a salute, and only Vasya sits by the fire.
fn open(cx: &mut TestAppContext) -> Desk<'_> {
    let mut desk = open_rooms(cx);
    let mut group = with_rooms();
    for person in &mut group.people {
        person.look = Some(Look {
            entrance: SALUTE,
            ..Look::default()
        });
    }
    desk.hear(Update::Group(group));
    sit(&mut desk, vec![seat(FIRE, VASYA)]);
    desk.click(id("room", [FIRE; 32]));
    assert!(desk.see(id("tile", [VASYA; 32])).is_some());
    desk
}

fn sit(desk: &mut Desk, seats: Vec<Seat>) {
    assert!(desk.updates.send(Update::Voice(voice(seats))).is_ok());
    desk.wait(0);
}

/// The tile has come by then, so whatever still moves is the salute.
fn is_lit_up(desk: &mut Desk) -> bool {
    desk.wait(1200);
    let lit = desk.wait(200) > 0;
    desk.wait(2000);
    assert_eq!(desk.wait(1000), 0, "nobody asks for frames afterwards");
    lit
}

#[gpui_kit::test]
fn friend_comes_with_a_salute(cx: &mut TestAppContext) {
    let mut desk = open(cx);
    sit(&mut desk, vec![seat(FIRE, VASYA), seat(FIRE, BORYA)]);
    assert!(is_lit_up(&mut desk));
}

#[gpui_kit::test]
fn those_who_are_there_already_are_quiet(cx: &mut TestAppContext) {
    let mut desk = open(cx);
    assert!(!is_lit_up(&mut desk));
    // Whoever has chosen nothing comes quietly too.
    desk.hear(Update::Group(with_rooms()));
    sit(&mut desk, vec![seat(FIRE, VASYA), seat(FIRE, ME)]);
    assert!(!is_lit_up(&mut desk));
}

#[gpui_kit::test]
fn lost_line_is_not_celebrated(cx: &mut TestAppContext) {
    let mut desk = open(cx);
    let (alone, both) = (
        vec![seat(FIRE, VASYA)],
        vec![seat(FIRE, VASYA), seat(FIRE, BORYA)],
    );
    sit(&mut desk, both.clone());
    assert!(is_lit_up(&mut desk));
    sit(&mut desk, alone.clone());
    desk.wait(5000);
    sit(&mut desk, both.clone());
    assert!(!is_lit_up(&mut desk), "they were here a moment ago");
    sit(&mut desk, alone);
    for _ in 0..20 {
        desk.settle();
    }
    sit(&mut desk, both);
    assert!(is_lit_up(&mut desk));
}

#[gpui_kit::test]
fn calm_window_is_not_lit_up(cx: &mut TestAppContext) {
    for motion in [Motion::Calm, Motion::Still] {
        let mut desk = open(cx);
        desk.at(|_, cx| look::change(cx, |taste| taste.motion = motion));
        sit(&mut desk, vec![seat(FIRE, VASYA), seat(FIRE, BORYA)]);
        assert!(!is_lit_up(&mut desk));
    }
}
