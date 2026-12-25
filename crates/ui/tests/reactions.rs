//! What friends think of a message.

mod common;

use aravan_protocol::EventId;
use aravan_ui::link::{Command, Message, Reaction, Update};
use aravan_ui::look;
use aravan_ui::motion::Motion;
use common::{BORYA, Desk, ME, channel_id, id, open_group, said, user};
use gpui_kit::{ElementId, TestAppContext};

fn reaction(emoji: &str, by: &[u8]) -> Reaction {
    Reaction {
        emoji: emoji.into(),
        by: by.iter().copied().map(user).collect(),
    }
}

fn with(reactions: &[Reaction]) -> Message {
    Message {
        reactions: reactions.into(),
        ..said(BORYA, 0, "смотрите")
    }
}

fn pill(at: usize) -> ElementId {
    ("reaction", at).into()
}

fn emoji(at: usize) -> ElementId {
    ("emoji", at).into()
}

fn reacted(desk: &mut Desk) -> Vec<(EventId, String, bool)> {
    let orders = desk.orders().into_iter();
    let reacted = orders.filter_map(|order| match order {
        Command::React {
            message,
            emoji,
            put,
        } => Some((message, emoji, put)),
        _ => None,
    });
    reacted.collect()
}

/// The program tells that the message is different now, and the window is seen
/// a moment later.
fn change(desk: &mut Desk, message: &Message) -> usize {
    let sent = desk.updates.send(Update::Message {
        channel: channel_id(1),
        message: message.clone(),
        new: false,
    });
    assert!(sent.is_ok());
    desk.wait(200)
}

#[gpui_kit::test]
fn reaction_is_put_and_taken_back(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let message = with(&[reaction("🔥", &[BORYA])]);
    desk.page(1, vec![message.clone()], true);
    desk.orders();
    assert_eq!(desk.is_chosen(pill(0)), Some(false));
    desk.click(pill(0));
    let id = message.id;
    assert!(reacted(&mut desk) == [(id, "🔥".into(), true)]);

    change(&mut desk, &with(&[reaction("🔥", &[BORYA, ME])]));
    assert_eq!(desk.is_chosen(pill(0)), Some(true));
    desk.click(pill(0));
    assert!(reacted(&mut desk) == [(id, "🔥".into(), false)]);

    change(&mut desk, &with(&[]));
    assert!(desk.see(pill(0)).is_none());
}

#[gpui_kit::test]
fn reaction_is_chosen_at_the_message(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let first = with(&[]);
    let last = said(BORYA, 10, "и это");
    desk.page(1, vec![first.clone(), last], true);
    desk.orders();
    desk.hover(id("message", first.id.0));
    desk.click(id("react", first.id.0));
    desk.settle();
    desk.click(emoji(0));
    assert!(reacted(&mut desk) == [(first.id, "👍".into(), true)]);
    desk.settle();
    assert!(desk.see(emoji(0)).is_none(), "one is enough");
}

#[gpui_kit::test]
fn reactions_say_who(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let all = [reaction("🔥", &[BORYA, ME]), reaction("🐫", &[ME])];
    desk.page(1, vec![with(&all)], true);
    assert_eq!(desk.label(pill(0)).unwrap(), "🔥 2: Боря, Аня");
    assert_eq!(desk.label(pill(1)).unwrap(), "🐫 1: Аня");
}

#[gpui_kit::test]
fn smile_at_the_field_goes_to_the_last_message(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click("react");
    desk.settle();
    assert!(desk.see(emoji(0)).is_none(), "there is nothing to react to");

    let last = said(BORYA, 5, "последнее");
    let deleted = Message {
        text: None,
        ..said(BORYA, 9, "")
    };
    desk.page(1, vec![with(&[]), last.clone(), deleted], true);
    desk.orders();
    desk.click("react");
    desk.settle();
    desk.click(emoji(3));
    assert!(reacted(&mut desk) == [(last.id, "🔥".into(), true)]);
    desk.write("ага");
    assert_eq!(desk.field(), "ага", "one can go on writing");
}

#[gpui_kit::test]
fn only_our_own_reaction_bursts(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.page(1, vec![with(&[reaction("🔥", &[ME])])], true);
    assert_eq!(desk.wait(200), 0, "it was there before");

    let friend = with(&[reaction("🔥", &[ME, BORYA])]);
    assert!(change(&mut desk, &friend) > 0, "the number leaps");
    assert!(desk.see("burst").is_none());
    desk.settle();

    let own = |emoji| with(&[reaction("🔥", &[ME, BORYA]), reaction(emoji, &[ME])]);
    change(&mut desk, &own("🐫"));
    assert!(desk.see("burst").is_some());
    desk.settle();
    assert!(desk.see("burst").is_none());

    for motion in [Motion::Calm, Motion::Still] {
        let motion = move |taste: &mut look::Taste| taste.motion = motion;
        desk.at(|_, cx| look::change(cx, motion));
        change(&mut desk, &friend);
        desk.settle();
        change(&mut desk, &own("👍"));
        assert!(desk.see("burst").is_none());
        desk.settle();
    }
}

#[gpui_kit::test]
fn long_word_instead_of_an_emoji_does_no_harm(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.page(1, vec![with(&[reaction("🔥", &[ME])])], true);
    let usual = desk.see(pill(0)).unwrap().bounds();
    let mut strange: Vec<_> = (0..60)
        .map(|n| reaction(&format!("{n:02}{}", "ш".repeat(15)), &[BORYA]))
        .collect();
    strange.insert(0, reaction("а\n\u{202e}б\u{0}\n\n\nв", &[BORYA]));
    strange.insert(1, reaction("\n", &[BORYA]));
    desk.page(1, vec![with(&strange)], true);
    assert_eq!(desk.label(pill(0)).unwrap(), "абв 1: Боря");
    assert_eq!(desk.label(pill(1)).unwrap(), "? 1: Боря");
    let sheet = desk.see("chat").unwrap().bounds();
    let mut seen = 0;
    for at in 0..strange.len() {
        let Some(pill) = desk.see(pill(at)) else {
            continue;
        };
        seen += 1;
        let place = pill.bounds();
        assert_eq!(place.size.height, usual.size.height);
        assert!(place.left() >= sheet.left() && place.right() <= sheet.right());
    }
    assert!((2..=20).contains(&seen), "{seen}");
}
