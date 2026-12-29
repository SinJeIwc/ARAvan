//! The first screen.

mod common;

use aravan_ui::link::{Command, Others, Update};
use common::{Desk, group, open};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{ScrollDelta, TestAppContext, VisualTestContext, point, px};

fn outside(cx: &mut TestAppContext) -> Desk<'_> {
    let mut desk = open(cx);
    desk.hear(Update::Outside {
        trouble: None,
        has_group: false,
    });
    desk
}

/// Goes to the form and fills it in, the first field having the focus.
fn fill_create(desk: &mut Desk) {
    desk.click("create");
    desk.write("Наши");
    desk.press("tab");
    desk.write("Аня");
}

#[gpui_kit::test]
fn group_is_created_with_the_entered_names(cx: &mut TestAppContext) {
    let mut desk = outside(cx);
    fill_create(&mut desk);
    desk.click("go");
    let orders = desk.orders();
    assert!(matches!(orders[0], Command::Autostart(true)));
    let Command::Create { group, name } = &orders[1] else {
        panic!("not a group");
    };
    assert_eq!((group.as_str(), name.as_str()), ("Наши", "Аня"));
    desk.click("go");
    assert!(desk.orders().is_empty(), "one group is enough");
}

#[gpui_kit::test]
fn autostart_can_be_refused(cx: &mut TestAppContext) {
    let mut desk = outside(cx);
    fill_create(&mut desk);
    desk.click("autostart");
    desk.click("go");
    assert!(matches!(desk.orders()[0], Command::Autostart(false)));
}

#[gpui_kit::test]
fn empty_name_cannot_be_sent(cx: &mut TestAppContext) {
    let mut desk = outside(cx);
    desk.click("create");
    desk.write("Наши");
    assert_eq!(desk.see("go").unwrap().disabled(), Some(true));
    desk.press("tab");
    desk.write("   ");
    desk.press("enter");
    assert!(desk.orders().is_empty());
}

#[gpui_kit::test]
fn enter_key_sends_the_form(cx: &mut TestAppContext) {
    let mut desk = outside(cx);
    desk.click("join");
    desk.write("aravan://join/abc");
    desk.press("enter");
    assert!(desk.orders().is_empty(), "the name is still empty");
    desk.write("Аня");
    desk.press("enter");
    let Command::Join { link, name } = &desk.orders()[1] else {
        panic!("not a link");
    };
    assert_eq!((link.as_str(), name.as_str()), ("aravan://join/abc", "Аня"));
}

#[gpui_kit::test]
fn error_is_shown_and_the_text_stays(cx: &mut TestAppContext) {
    let mut desk = outside(cx);
    desk.click("join");
    desk.write("aravan://join/abc");
    desk.press("tab");
    desk.write("Аня");
    desk.press("enter");
    desk.orders();
    desk.hear(Update::Busy);
    desk.hear(Update::Outside {
        trouble: Some("Никто не отвечает".into()),
        has_group: false,
    });
    assert_eq!(desk.label("trouble").unwrap(), "Никто не отвечает");
    assert_eq!(desk.see("link").unwrap().value(), Some("aravan://join/abc"));
    desk.click("go");
    assert_eq!(desk.orders().len(), 2, "one more try");
    assert!(desk.see("trouble").is_none());
}

#[gpui_kit::test]
fn words_are_erased_only_when_the_person_is_sure(cx: &mut TestAppContext) {
    let mut desk = outside(cx);
    let words = shown_words(&mut desk);
    desk.click("written");
    assert!(desk.see("words").is_none());
    desk.click("again");
    assert_eq!(desk.label("words").unwrap(), words);
    assert_eq!(erased(&mut desk), None, "nobody has said it for sure");
    desk.click("written");
    desk.click("erase");
    assert_eq!(erased(&mut desk), Some(true));
    assert_eq!(desk.label("channel-name").unwrap(), "общий");
}

#[gpui_kit::test]
fn words_can_wait_for_paper(cx: &mut TestAppContext) {
    let mut desk = outside(cx);
    shown_words(&mut desk);
    desk.click("later");
    assert_eq!(erased(&mut desk), Some(false));
    assert!(desk.see("words").is_none());
    assert_eq!(desk.label("channel-name").unwrap(), "общий");
}

#[gpui_kit::test]
fn small_window_scrolls_to_what_does_not_fit(cx: &mut TestAppContext) {
    let mut desk = outside(cx);
    desk.resize(720., 480.);
    shown_words(&mut desk);
    let top = desk.see("words").unwrap().bounds().top();
    assert!(top > px(0.), "the first words are cut off");
    desk.at(|window, cx| {
        let down = ScrollDelta::Pixels(point(px(0.), px(-5000.)));
        window.scroll("middle", down, cx);
    });
    let last = desk.see("later").unwrap().bounds().bottom();
    assert!(last < px(480.), "the last button is at {last:?}");
}

/// The words come before the group does.
fn shown_words(desk: &mut Desk) -> String {
    let words: Vec<_> = (1..=24).map(|n| format!("слово{n}")).collect();
    let words = words.join(" ");
    desk.hear(Update::Words(words.clone()));
    desk.hear(Update::Group(group()));
    assert_eq!(desk.label("words").unwrap(), words);
    words
}

/// What the person has said about the words, if anything.
fn erased(desk: &mut Desk) -> Option<bool> {
    let orders = desk.orders().into_iter();
    let mut said = orders.filter_map(|order| match order {
        Command::WordsSeen { written } => Some(written),
        _ => None,
    });
    said.next()
}

#[gpui_kit::test]
fn returning_takes_the_words_and_does_not_show_them(cx: &mut TestAppContext) {
    let mut desk = outside(cx);
    // The usual size: the button has to be there without looking for it.
    desk.resize(1180., 760.);
    desk.click("recover");
    desk.write("один два три");
    desk.press("enter");
    desk.write("aravan://device/abc");
    desk.click(KEPT);
    let bottom = desk.see("go").unwrap().bounds().bottom();
    assert!(bottom < gpui_kit::px(740.), "{bottom:?}");
    desk.click("go");
    let Command::Recover { phrase, link, .. } = &desk.orders()[1] else {
        panic!("not a recovery");
    };
    assert_eq!(phrase, "один два три");
    assert_eq!(link, "aravan://device/abc");
    desk.hear(Update::Group(group()));
    assert_eq!(desk.label("channel-name").unwrap(), "общий");
}

/// What has become of the old computer.
const KEPT: (&str, usize) = ("others", 0);
const GONE: (&str, usize) = ("others", 1);

/// A thief keeps the computer if nobody asks, and a wrong guess cuts off one
/// that is in use.
#[gpui_kit::test]
fn coming_back_asks_about_the_old_one(cx: &mut TestAppContext) {
    let mut desk = outside(cx);
    desk.resize(1180., 760.);
    desk.click("recover");
    desk.write("один два три");
    desk.press("enter");
    desk.write("aravan://device/abc");
    desk.press("enter");
    assert!(desk.orders().is_empty(), "there is no answer yet");
    assert_eq!(desk.see("go").unwrap().disabled(), Some(true));
    for answer in [KEPT, GONE] {
        assert_eq!(desk.is_chosen(answer), Some(false));
    }
    for (answer, expected) in [(GONE, Others::Gone), (KEPT, Others::Kept)] {
        desk.click(answer);
        assert_eq!(desk.is_chosen(answer), Some(true));
        desk.click("go");
        let orders = desk.orders();
        let [_, Command::Recover { others, .. }] = &orders[..] else {
            panic!("not a recovery");
        };
        assert!(*others == expected);
        // It has not worked, and nothing has to be written again.
        desk.hear(Update::Outside {
            trouble: Some("Никто не отвечает.".into()),
            has_group: false,
        });
        assert_eq!(desk.is_chosen(answer), Some(true));
    }
}

#[gpui_kit::test]
fn window_has_a_name_and_speaks_russian(cx: &mut TestAppContext) {
    let mut desk = open(cx);
    let title = VisualTestContext::from_window(desk.window, desk.cx).window_title();
    assert_eq!(title.as_deref(), Some("ARAvan"));
    assert_eq!(&*gpui_kit::component::locale(), "ru");
    // Elsewhere the system draws this button itself.
    if cfg!(windows) {
        assert!(desk.sees_label("Закрыть"));
    }
}

#[gpui_kit::test]
fn reason_is_shown_when_nothing_works(cx: &mut TestAppContext) {
    let mut desk = open(cx);
    desk.hear(Update::Broken("ARAvan здесь уже запущен.".into()));
    assert_eq!(desk.label("broken").unwrap(), "ARAvan здесь уже запущен.");
}

/// The letters are painted one by one, which a screen reader cannot see.
#[gpui_kit::test]
fn badge_is_read_as_a_name(cx: &mut TestAppContext) {
    let mut desk = outside(cx);
    assert_eq!(desk.label("badge").unwrap(), "ARAvan");
    desk.hear(Update::Group(group()));
    assert_eq!(desk.label("badge").unwrap(), "ARAvan");
}

/// The core takes 128 bytes, and it is better to know that at once.
#[gpui_kit::test]
fn name_cannot_become_too_long(cx: &mut TestAppContext) {
    let mut desk = outside(cx);
    let long = "ы".repeat(64);
    desk.click("create");
    desk.write(&long);
    desk.write("ы");
    desk.press("tab");
    desk.write(&long);
    desk.write("ы");
    desk.click("go");
    let orders = desk.orders();
    let Some(Command::Create { group, name }) = orders.last() else {
        panic!("not a group");
    };
    assert!(*group == long && *name == long);
}
