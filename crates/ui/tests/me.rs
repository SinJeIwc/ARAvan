//! The tab where a person chooses how friends see them.

mod common;

use aravan_protocol::Look;
use aravan_ui::link::{Command, Group, Update};
use aravan_ui::look;
use aravan_ui::motion::Motion;
use common::{Desk, group, open_group, tab};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{ElementId, InputEvent as _, ScrollDelta, ScrollEvent, TestAppContext, point, px};

/// The whole tab fits into a window of this size.
fn open_tab(cx: &mut TestAppContext) -> Desk<'_> {
    let mut desk = open_group(cx);
    desk.resize(1200., 1600.);
    desk.click("myself");
    desk.click_label("Как меня видят");
    desk.settle();
    assert_eq!(desk.is_chosen(nth("tab", tab::ME)), Some(true));
    desk
}

fn nth(kind: &'static str, number: usize) -> ElementId {
    (kind, number).into()
}

/// What the program was told to tell the friends.
fn worn(desk: &mut Desk) -> Vec<Look> {
    let orders = desk.orders().into_iter();
    let looks = orders.filter_map(|order| match order {
        Command::Wear(look) => Some(look),
        _ => None,
    });
    looks.collect()
}

/// It is told a little later, when the person has made up their mind.
fn told(desk: &mut Desk) -> Look {
    desk.settle();
    let worn = worn(desk);
    let [look] = &worn[..] else {
        panic!("once and not {worn:?}");
    };
    desk.hear(Update::Group(wearing(look.clone())));
    look.clone()
}

fn wearing(look: Look) -> Group {
    let mut group = group();
    group.people[0].look = Some(look);
    group
}

#[gpui_kit::test]
fn every_choice_is_seen_at_once(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    type Read = fn(&Look) -> u16;
    let settings: [(_, _, Read); 2] = [
        ("frame", 8, |look| look.frame),
        ("entrance", 6, |look| look.entrance),
    ];
    for (kind, count, read) in settings {
        assert_eq!(desk.is_chosen(nth(kind, 0)), Some(true), "{kind}");
        for number in (1..count).chain([0]) {
            desk.click(nth(kind, number));
            assert_eq!(desk.is_chosen(nth(kind, number)), Some(true));
            assert_eq!(usize::from(read(&told(&mut desk))), number, "{kind}");
        }
        assert!(desk.see(nth(kind, count)).is_none(), "{kind}");
    }
    let mut seen = vec![];
    for number in 0..8 {
        assert_eq!(desk.is_chosen(nth("pair", number)), Some(false));
        desk.click(nth("pair", number));
        assert_eq!(desk.is_chosen(nth("pair", number)), Some(true));
        seen.push(told(&mut desk).colours);
    }
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), 8);
    desk.click("shines");
    assert!(told(&mut desk).shines);
    assert!(desk.see("status").is_none());
    desk.click("status-field");
    desk.write("ем плов");
    assert_eq!(desk.label("status").as_deref(), Some("ем плов"));
    let look = told(&mut desk);
    assert_eq!(look.status, "ем плов");
    assert!(look.shines, "the rest stays");
}

#[gpui_kit::test]
fn own_colour_is_chosen_by_hand(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    desk.click(nth("pair", 0));
    let before = told(&mut desk).colours;
    desk.click(nth("own-colour", 0));
    desk.settle();
    // The colours themselves have no names.
    let tab = desk.at(|window, _| window.find_by_label("Палитра").bounds());
    desk.click_at(tab.bottom_left() + point(px(12.), px(24.)), 1);
    let after = told(&mut desk).colours;
    assert_ne!(after[0], before[0]);
    assert_eq!(after[1], before[1]);
    assert_eq!(desk.is_chosen(nth("pair", 0)), Some(false));
}

#[gpui_kit::test]
fn look_is_sent_once_and_not_while_it_changes(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    for number in 1..4 {
        desk.click(nth("frame", number));
        desk.wait(1500);
        assert_eq!(worn(&mut desk), [], "{number}");
    }
    desk.wait(600);
    let sent = worn(&mut desk);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].frame, 3);
    desk.wait(5000);
    assert_eq!(worn(&mut desk), []);
}

#[gpui_kit::test]
fn closed_window_sends_the_look(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    desk.click(nth("frame", 5));
    assert_eq!(worn(&mut desk), []);
    desk.at(|window, _| window.remove_window());
    let sent = worn(&mut desk);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].frame, 5);
}

#[gpui_kit::test]
fn nothing_is_sent_if_nothing_changed(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    desk.click("shines");
    desk.click("shines");
    desk.click("status-field");
    desk.write("  ");
    desk.wait(3000);
    assert_eq!(worn(&mut desk), []);
    desk.at(|window, _| window.remove_window());
    assert_eq!(worn(&mut desk), []);
}

#[gpui_kit::test]
fn news_do_not_undo_what_is_being_chosen(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    let chosen = |desk: &mut Desk| (0..8).find(|n| desk.is_chosen(nth("frame", *n)) == Some(true));
    desk.click(nth("frame", 2));
    desk.hear(Update::Group(group()));
    assert_eq!(chosen(&mut desk), Some(2), "it is not sent yet");
    desk.wait(2100);
    let look = worn(&mut desk).remove(0);
    desk.hear(Update::Group(group()));
    assert_eq!(chosen(&mut desk), Some(2), "it has not come back yet");
    desk.hear(Update::Group(wearing(look.clone())));
    assert_eq!(chosen(&mut desk), Some(2));
    // On another computer of the same person.
    let other = Look {
        frame: 6,
        status: "сплю".into(),
        ..look
    };
    desk.hear(Update::Group(wearing(other)));
    assert_eq!(chosen(&mut desk), Some(6));
    let field = desk.see("status-field").expect("no field");
    assert_eq!(field.value(), Some("сплю"));
    assert_eq!(worn(&mut desk), []);
}

#[gpui_kit::test]
fn status_is_forty_signs_long(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    desk.click("status-field");
    desk.write(&"ж".repeat(39));
    for letter in ["ы", "ъ", "э"] {
        desk.write(letter);
    }
    let whole = "ж".repeat(39) + "ы";
    assert_eq!(desk.label("status"), Some(whole.clone()));
    assert_eq!(told(&mut desk).status, whole);
    // The same with everything at once.
    desk.press("ctrl-a");
    desk.write(&"😀".repeat(70));
    assert_eq!(told(&mut desk).status, "😀".repeat(40));
}

#[gpui_kit::test]
fn entrance_can_be_tried(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    desk.wait(1000);
    assert_eq!(desk.wait(500), 0, "it does not play by itself");
    for _ in 0..2 {
        desk.click(nth("entrance", 2));
        desk.wait(500);
        assert!(desk.wait(500) > 0);
        desk.wait(2500);
        assert_eq!(desk.wait(500), 0, "it ends");
    }
    let about = desk.label("about-entrance");
    desk.at(|_, cx| look::change(cx, |taste| taste.motion = Motion::Calm));
    desk.click(nth("entrance", 3));
    desk.wait(100);
    assert_eq!(desk.wait(500), 0);
    assert_ne!(desk.label("about-entrance"), about, "it says why");
}

#[gpui_kit::test]
fn small_window_goes_up_to_the_card(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    desk.resize(1200., 700.);
    let top = |desk: &mut Desk| desk.see("card").map(|card| f32::from(card.bounds().top()));
    let before = top(&mut desk).expect("the card is not there");
    let wheel = |desk: &mut Desk| {
        desk.at(|window, cx| {
            let position = window.find("me-tab").bounds().center();
            let delta = ScrollDelta::Pixels(point(px(0.), px(-900.)));
            let wheel = ScrollEvent {
                position,
                delta,
                ..Default::default()
            };
            window.dispatch_event(wheel.to_platform_input(), cx);
        });
    };
    let scroll = |desk: &mut Desk| {
        desk.click(nth("tab", tab::ME));
        wheel(desk);
        desk.settle();
    };
    scroll(&mut desk);
    assert!(top(&mut desk).is_none_or(|top| top < before - 100.));
    desk.click(nth("entrance", 1));
    desk.wait(600);
    assert_eq!(top(&mut desk), Some(before));

    // Right after that one may go down to the next one.
    desk.click(nth("tab", tab::ME));
    desk.settle();
    scroll(&mut desk);
    desk.click(nth("entrance", 2));
    desk.wait(400);
    wheel(&mut desk);
    desk.wait(100);
    assert!(top(&mut desk).is_none_or(|top| top < before - 100.));
}

#[gpui_kit::test]
fn tab_works_from_the_keyboard(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    let mut stops = vec![];
    for _ in 0..40 {
        desk.press("tab");
        let focused = desk.at(|window, _| {
            let elements = window.elements();
            let focused = elements
                .iter()
                .filter(|element| element.focused() == Some(true));
            let focused = focused.max_by_key(|element| element.path().len());
            focused.map(|element| format!("{:?}", element.path()))
        });
        stops.extend(focused);
    }
    for stop in ["frame", "pair", "shines", "status-field", "entrance"] {
        assert!(
            stops.iter().any(|path| path.contains(stop)),
            "{stop}: {stops:#?}"
        );
    }
    desk.click(nth("frame", 1));
    desk.press("right");
    assert_eq!(desk.is_chosen(nth("frame", 2)), Some(true));
}

fn named(desk: &mut Desk) -> Vec<String> {
    let orders = desk.orders().into_iter();
    let names = orders.filter_map(|order| match order {
        Command::SetName(name) => Some(name),
        _ => None,
    });
    names.collect()
}

fn called(name: &str) -> Group {
    let mut group = group();
    group.people[0].name = name.into();
    group
}

/// Every letter would stay in the history for ever otherwise.
#[gpui_kit::test]
fn name_is_changed_once(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    let written = |desk: &mut Desk| {
        let field = desk.see("own-name").unwrap();
        field.value().unwrap().to_string()
    };
    assert_eq!(written(&mut desk), "Аня");
    desk.click("own-name");
    desk.press("end");
    desk.write(" Ива  ");
    desk.settle();
    assert_eq!(named(&mut desk), [""; 0], "not while it is being written");
    desk.press("enter");
    assert_eq!(named(&mut desk), ["Аня Ива"]);
    desk.hear(Update::Group(called("Аня Ива")));
    desk.click("status-field");
    assert_eq!(named(&mut desk), [""; 0], "it is the same");
    assert_eq!(written(&mut desk), "Аня Ива");

    // Whoever turns to something else has finished.
    desk.click("own-name");
    desk.press("end");
    desk.write("нка");
    desk.click("status-field");
    assert_eq!(named(&mut desk), ["Аня Иванка"]);
    desk.hear(Update::Group(called("Аня Иванка")));

    // A person cannot be without a name.
    desk.click("own-name");
    desk.press("ctrl-a");
    desk.press("backspace");
    desk.press("enter");
    assert_eq!(named(&mut desk), [""; 0]);
    desk.click("status-field");
    assert_eq!(written(&mut desk), "Аня Иванка");
}

#[gpui_kit::test]
fn name_from_another_computer_is_shown(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    desk.hear(Update::Group(called("Анна")));
    assert_eq!(desk.see("own-name").unwrap().value().unwrap(), "Анна");
    // But whoever is writing knows better.
    desk.click("own-name");
    desk.press("end");
    desk.write("!");
    desk.hear(Update::Group(called("Аня")));
    assert_eq!(desk.see("own-name").unwrap().value().unwrap(), "Анна!");
}

#[gpui_kit::test]
fn closed_settings_send_the_name(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    desk.click("own-name");
    desk.press("end");
    desk.write("!");
    desk.click("settings");
    desk.settle();
    assert_eq!(named(&mut desk), ["Аня!"]);
}
