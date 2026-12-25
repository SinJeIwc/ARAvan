//! Calling a friend by name, and channels that must not disturb.

mod common;

use std::collections::HashMap;

use aravan_ui::link::{Command, Group, Message, Unread, Update};
use common::{BORYA, Desk, ME, channel_id, group, id, open, person, said};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{ElementId, TestAppContext};

fn many() -> Group {
    let mut group = group();
    group.people = vec![
        person(1, "Аня"),
        person(2, "Боря"),
        person(3, "Борис Б"),
        person(4, "Вася"),
    ];
    group.people[2].online = false;
    group
}

fn open_many(cx: &mut TestAppContext) -> Desk<'_> {
    let mut desk = open(cx);
    desk.hear(Update::Group(many()));
    desk.page(1, vec![], true);
    desk.orders();
    desk
}

fn sent(desk: &mut Desk) -> Vec<String> {
    let orders = desk.orders().into_iter();
    let sent = orders.filter_map(|order| match order {
        Command::Send { text, .. } => Some(text),
        _ => None,
    });
    sent.collect()
}

/// The names over the field, and which one is chosen.
fn offered(desk: &mut Desk) -> (Vec<String>, Option<usize>) {
    let nth = |at: usize| -> ElementId { ("called", at).into() };
    let names: Vec<_> = (0..).map_while(|at| desk.label(nth(at))).collect();
    let chosen = (0..names.len()).find(|at| desk.is_chosen(nth(*at)) == Some(true));
    (names, chosen)
}

#[gpui_kit::test]
fn friend_is_called_from_the_keyboard(cx: &mut TestAppContext) {
    let mut desk = open_many(cx);
    desk.write("привет, @");
    // Not the person themselves, and those who are here come first.
    let all = ["Боря", "Вася", "Борис Б"].map(String::from);
    assert_eq!(offered(&mut desk), (all.into(), Some(0)));
    desk.write("бор");
    let two = ["Боря", "Борис Б"].map(String::from);
    assert_eq!(offered(&mut desk), (two.into(), Some(0)));
    desk.press("down");
    assert_eq!(offered(&mut desk).1, Some(1));
    desk.press("down");
    assert_eq!(offered(&mut desk).1, Some(0), "round and round");
    desk.press("up");
    desk.press("enter");
    assert_eq!(desk.field(), "привет, @Борис Б ");
    assert!(sent(&mut desk).is_empty());
    assert!(offered(&mut desk).0.is_empty());
    desk.write("и @ва");
    desk.press("tab");
    assert_eq!(desk.field(), "привет, @Борис Б и @Вася ");
    desk.press("enter");
    assert_eq!(sent(&mut desk), ["привет, @Борис Б и @Вася"]);

    desk.write("@б");
    desk.click(("called", 0_usize));
    assert_eq!(desk.field(), "@Боря ");
}

#[gpui_kit::test]
fn enter_sends_when_nobody_is_offered(cx: &mut TestAppContext) {
    let mut desk = open_many(cx);
    desk.write("@никто");
    assert!(offered(&mut desk).0.is_empty());
    desk.press("enter");
    desk.write("@бо");
    desk.press("escape");
    assert!(offered(&mut desk).0.is_empty());
    desk.press("enter");
    assert_eq!(sent(&mut desk), ["@никто", "@бо"]);
    desk.write("@бо");
    assert_eq!(offered(&mut desk).0.len(), 2, "it was only about that one");
}

#[gpui_kit::test]
fn whole_name_needs_no_help(cx: &mut TestAppContext) {
    let mut desk = open(cx);
    let mut friends = many();
    friends.people[2].name = "Боря Б".into();
    desk.hear(Update::Group(friends));
    let own = said(ME, 0, "зову @Бо");
    desk.page(1, vec![own], true);
    desk.orders();
    desk.write("@бо");
    desk.press("enter");
    assert_eq!(desk.field(), "@Боря ");
    assert!(
        offered(&mut desk).0.is_empty(),
        "there is one more like that"
    );
    desk.press("enter");
    assert_eq!(sent(&mut desk), ["@Боря"]);

    // An old message that ends like a name is only being corrected.
    desk.press("up");
    assert_eq!(desk.field(), "зову @Бо");
    assert!(offered(&mut desk).0.is_empty());
    desk.write("р");
    assert_eq!(offered(&mut desk).0.len(), 2);
}

#[gpui_kit::test]
fn mail_address_calls_nobody(cx: &mut TestAppContext) {
    let mut desk = open_many(cx);
    desk.write("pochta@бо");
    assert!(offered(&mut desk).0.is_empty());
}

#[gpui_kit::test]
fn message_to_me_stands_out(cx: &mut TestAppContext) {
    let mut desk = open_many(cx);
    let text = "https://a.b/@Аня и @Аня, зайди";
    let at = text.rfind("@Аня").unwrap();
    let called = Message {
        // The first one is inside a link, and something else may be wrong.
        names: vec![12..12 + "@Аня".len(), at..at + "@Аня".len(), 3..900],
        to_me: true,
        ..said(BORYA, 0, text)
    };
    let usual = said(BORYA, 10, "просто так");
    desk.page(1, vec![called.clone(), usual.clone()], true);
    assert!(desk.see(id("to-me", called.id.0)).is_some());
    assert!(desk.see(id("to-me", usual.id.0)).is_none());
    let row = desk.label(id("message", called.id.0)).unwrap();
    assert_eq!(row, format!("Боря: {text}"));
}

fn mute(muted: bool) -> Update {
    let mut group = many();
    group.channels[1].muted = muted;
    Update::Group(group)
}

fn muting(desk: &mut Desk) -> Option<bool> {
    desk.orders().into_iter().find_map(|order| match order {
        Command::Mute { channel, muted } => {
            assert!(channel == channel_id(2));
            Some(muted)
        }
        _ => None,
    })
}

#[gpui_kit::test]
fn channel_is_muted_and_unmuted(cx: &mut TestAppContext) {
    let mut desk = open_many(cx);
    let games = id("channel", [2; 32]);
    desk.at(|window, cx| window.right_click(games.clone(), cx));
    desk.click_label("Заглушить канал");
    assert_eq!(muting(&mut desk), Some(true));
    assert!(desk.see(id("muted", [2; 32])).is_none());
    desk.hear(mute(true));
    assert!(desk.see(id("muted", [2; 32])).is_some());
    assert!(desk.see(id("muted", [1; 32])).is_none());

    // The same from the open channel.
    desk.click(games);
    desk.page(2, vec![], true);
    assert_eq!(desk.label("mute").unwrap(), "Включить уведомления");
    desk.click("mute");
    assert_eq!(muting(&mut desk), Some(false));
    desk.hear(mute(false));
    assert_eq!(desk.label("mute").unwrap(), "Заглушить канал");
}

#[gpui_kit::test]
fn muted_channel_counts_quietly_but_calls_loudly(cx: &mut TestAppContext) {
    let mut desk = open_many(cx);
    let count = |messages, mentions| {
        let unread = Unread { messages, mentions };
        Update::Unread(HashMap::from([(channel_id(2), unread)]))
    };
    let calls = id("calls", [2; 32]);
    desk.hear(count(2, 0));
    assert!(desk.see(calls.clone()).is_none());
    desk.hear(count(3, 1));
    assert!(desk.see(calls.clone()).is_some());
    desk.hear(count(0, 0));

    desk.hear(mute(true));
    assert!(desk.updates.send(count(1, 0)).is_ok());
    assert_eq!(desk.wait(200), 0, "it does not even move");
    assert_eq!(desk.label(id("unread", [2; 32])).unwrap(), "1");
    assert!(desk.updates.send(count(2, 1)).is_ok());
    assert!(desk.wait(200) > 0);
    assert!(desk.see(calls).is_some());
}
