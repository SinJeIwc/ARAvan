//! Who is writing right now.

mod common;

use aravan_ui::link::{Command, Update};
use common::{BORYA, Desk, ME, channel_id, group, id, open_group, person, said, user};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestQueryExt as _;

const VASYA: u8 = 3;

fn types(who: &[(u8, u8)]) -> Update {
    let who = who
        .iter()
        .map(|(channel, n)| (channel_id(*channel), user(*n)));
    Update::Typing(who.collect())
}

#[gpui_kit::test]
fn typing_friends_are_named(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let mut friends = group();
    friends.people.push(person(VASYA, "Вася"));
    desk.hear(Update::Group(friends));
    assert!(desk.see("typing").is_none());
    // Somebody may write from two computers at once.
    desk.hear(types(&[(1, BORYA), (1, BORYA), (1, ME), (2, VASYA)]));
    assert_eq!(desk.label("typing").unwrap(), "Боря печатает");
    desk.hear(types(&[(1, VASYA), (1, BORYA)]));
    assert_eq!(desk.label("typing").unwrap(), "Вася и Боря печатают");
    desk.click(id("channel", [2; 32]));
    desk.page(2, vec![], true);
    assert!(desk.see("typing").is_none());
    desk.hear(types(&[(2, VASYA)]));
    assert_eq!(desk.label("typing").unwrap(), "Вася печатает");
    desk.hear(types(&[]));
    assert!(desk.see("typing").is_none());
}

#[gpui_kit::test]
fn line_of_typing_moves_nothing(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let messages: Vec<_> = (0..30).map(|n| said(BORYA, n, "слово")).collect();
    let last = id("message", messages[29].id.0);
    desk.page(1, messages, true);
    let places = |desk: &mut Desk| {
        let field = desk.at(|window, _| window.find_by_label("Сообщение").bounds());
        (field, desk.see(last.clone()).expect("not drawn").bounds())
    };
    let before = places(&mut desk);
    desk.hear(types(&[(1, VASYA)]));
    assert!(desk.see("typing").is_some());
    assert_eq!(places(&mut desk), before);
}

/// In which channels the friends have been told that we type.
fn told(desk: &mut Desk) -> Vec<u8> {
    let orders = desk.all_orders().into_iter();
    let told = orders.filter_map(|order| match order {
        Command::Typing(channel) => Some(channel.0.0[0]),
        _ => None,
    });
    told.collect()
}

#[gpui_kit::test]
fn we_say_that_we_type_but_not_too_often(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.page(1, vec![said(ME, 0, "опечатка")], true);
    assert!(told(&mut desk).is_empty());
    desk.write("п");
    assert_eq!(told(&mut desk), [1]);
    desk.write("ри");
    assert!(told(&mut desk).is_empty());
    desk.wait(3100);
    assert!(told(&mut desk).is_empty(), "only thinks what to write");
    desk.write("в");
    assert_eq!(told(&mut desk), [1]);

    // Friends stop waiting when the message comes, and here is another one.
    desk.press("enter");
    desk.write("и");
    assert_eq!(told(&mut desk), [1]);
    desk.click(id("channel", [2; 32]));
    desk.write("о");
    assert_eq!(told(&mut desk), [2]);
    desk.wait(3100);
    desk.press("backspace");
    assert!(told(&mut desk).is_empty(), "nothing is left");

    desk.click(id("channel", [1; 32]));
    desk.page(1, vec![said(ME, 0, "опечатка")], true);
    desk.press("backspace");
    desk.wait(3100);
    desk.press("up");
    desk.write("!");
    assert_eq!(desk.field(), "опечатка!");
    assert!(told(&mut desk).is_empty(), "it is only being corrected");
}
