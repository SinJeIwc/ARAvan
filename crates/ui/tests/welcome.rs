//! The first screen.

mod common;

use aravan_ui::link::{Command, Question, Update};
use common::{Desk, group, open};
use gpui_kit::{TestAppContext, VisualTestContext};

fn outside(cx: &mut TestAppContext) -> Desk<'_> {
    let mut desk = open(cx);
    desk.hear(Update::Outside { trouble: None });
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
    });
    assert_eq!(desk.label("trouble").unwrap(), "Никто не отвечает");
    assert_eq!(desk.see("link").unwrap().value(), Some("aravan://join/abc"));
    desk.click("go");
    assert_eq!(desk.orders().len(), 2, "one more try");
    assert!(desk.see("trouble").is_none());
}

#[gpui_kit::test]
fn phrase_is_shown_after_creating(cx: &mut TestAppContext) {
    let mut desk = outside(cx);
    fill_create(&mut desk);
    desk.click("go");
    desk.orders();
    desk.hear(Update::Group(group()));
    let orders = desk.orders();
    let asked = |order: &Command| matches!(order, Command::Ask(Question::Phrase));
    assert!(orders.iter().any(asked));
    assert_eq!(desk.see("written").unwrap().disabled(), Some(true));
    let words: Vec<_> = (1..=24).map(|n| format!("слово{n}")).collect();
    let words = words.join(" ");
    desk.hear(Update::Secret(Question::Phrase, words.clone()));
    assert_eq!(desk.label("words").unwrap(), words);
    desk.click("written");
    assert!(desk.see("words").is_none());
    assert_eq!(desk.label("channel-name").unwrap(), "общий");
}

#[gpui_kit::test]
fn returning_takes_the_words_and_does_not_show_them(cx: &mut TestAppContext) {
    let mut desk = outside(cx);
    desk.click("recover");
    desk.write("один два три");
    desk.press("enter");
    desk.write("aravan://device/abc");
    desk.press("enter");
    let Command::Recover { phrase, link } = &desk.orders()[1] else {
        panic!("not a recovery");
    };
    assert_eq!(phrase, "один два три");
    assert_eq!(link, "aravan://device/abc");
    desk.hear(Update::Group(group()));
    assert_eq!(desk.label("channel-name").unwrap(), "общий");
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
