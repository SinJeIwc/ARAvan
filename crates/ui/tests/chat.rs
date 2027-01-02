//! The group screen.

mod common;

use std::collections::HashMap;

use aravan_protocol::{EventId, Look};
use aravan_ui::link::{Command, Message, Part, Question, Update};
use aravan_ui::look::{self, Talk};
use common::{
    BORYA, Desk, ME, channel_id, group, id, many, notices, open, open_group, person, row, said,
    scroll, top, unread, user,
};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{TestAppContext, point, px};

#[gpui_kit::test]
fn channel_is_loaded_and_read(cx: &mut TestAppContext) {
    let mut desk = open(cx);
    desk.hear(Update::Group(group()));
    let orders = desk.orders();
    assert!(matches!(orders[..], [Command::Load { channel, .. }] if channel == channel_id(1)));
    desk.page(1, vec![said(BORYA, 0, "привет")], true);
    let orders = desk.orders();
    assert!(matches!(orders[..], [Command::Look(Some(channel))] if channel == channel_id(1)));
}

#[gpui_kit::test]
fn messages_are_shown_in_order(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let (first, second, third) = (
        said(BORYA, 0, "раз"),
        said(ME, 10, "два"),
        said(BORYA, 20, "три"),
    );
    desk.message(third.clone());
    desk.message(first.clone());
    desk.message(second.clone());
    let tops = [&first, &second, &third].map(|message| top(&mut desk, message));
    assert!(tops[0] < tops[1] && tops[1] < tops[2], "{tops:?}");
    assert_eq!(desk.label(row(&second)).unwrap(), "Аня: два");
}

#[gpui_kit::test]
fn status_stands_under_the_name(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let friend = id("friend", user(BORYA).0);
    let place = |desk: &mut Desk, what: &str| {
        desk.at(|window, _| {
            window
                .try_find_by_label(what)
                .map(|found| found.bounds().top())
        })
    };
    assert_eq!(desk.label(friend.clone()).unwrap(), "Боря, в сети");
    let mut group = group();
    for (person, status) in group.people.iter_mut().zip(["сплю", "в пути"]) {
        person.look = Some(Look {
            status: status.into(),
            frame: 900,
            ..Look::default()
        });
    }
    desk.hear(Update::Group(group.clone()));
    assert_eq!(desk.label(friend.clone()).unwrap(), "Боря, в сети, в пути");
    let row = desk.see(friend.clone()).unwrap().bounds();
    let status = place(&mut desk, "в пути").unwrap();
    assert!(row.center().y < status && status < row.bottom());
    assert!(place(&mut desk, "сплю").is_some(), "one's own is seen too");

    group.people[1].online = false;
    desk.hear(Update::Group(group));
    let label = desk.label(friend).unwrap();
    assert_eq!(label, "Боря, не в сети, в пути");
}

#[gpui_kit::test]
fn neighbours_share_one_name(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let page = vec![
        said(BORYA, 0, "раз"),
        said(BORYA, 1, "два"),
        said(ME, 2, "три"),
        said(ME, 30, "четыре"),
    ];
    desk.page(1, page.clone(), true);
    let mut named = |message: &Message| desk.label(id("name", message.id.0));
    assert_eq!(named(&page[0]).unwrap(), "Боря");
    assert_eq!(named(&page[1]), None);
    assert_eq!(named(&page[2]).unwrap(), "Аня");
    assert_eq!(named(&page[3]).unwrap(), "Аня");
}

#[gpui_kit::test]
fn enter_sends_and_clears_the_field(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click_label("Сообщение");
    desk.write("  привет ");
    desk.press("enter");
    let orders = desk.orders();
    let [Command::Send { text, reply_to, .. }] = &orders[..] else {
        panic!("not a message");
    };
    assert_eq!(text, "привет");
    assert!(reply_to.is_none());
    assert_eq!(desk.field(), "");
    desk.press("enter");
    desk.write("   ");
    desk.press("enter");
    assert!(desk.orders().is_empty(), "nothing to send");
}

#[gpui_kit::test]
fn shift_enter_makes_a_new_line(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click_label("Сообщение");
    desk.write("раз");
    desk.press("shift-enter");
    desk.write("два");
    assert!(desk.orders().is_empty());
    assert_eq!(desk.field(), "раз\nдва");
}

#[gpui_kit::test]
fn failed_message_stays_in_the_field(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click_label("Сообщение");
    desk.write("важное");
    desk.press("enter");
    let Command::Send { draft, .. } = desk.orders().remove(0) else {
        panic!("not a message");
    };
    desk.write("ещё");
    desk.hear(Update::Failed {
        draft: Some(draft),
        text: "Диск заполнен".into(),
    });
    assert_eq!(desk.field(), "важное\nещё");
    assert_eq!(desk.label("not-sent").unwrap(), "Диск заполнен");
    desk.write("!");
    assert!(desk.see("not-sent").is_none());
}

#[gpui_kit::test]
fn failed_message_waits_in_its_channel(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click_label("Сообщение");
    desk.write("важное");
    desk.press("enter");
    let Command::Send { draft, .. } = desk.orders().remove(0) else {
        panic!("not a message");
    };
    desk.click(id("channel", [2; 32]));
    desk.hear(Update::Failed {
        draft: Some(draft),
        text: "Диск заполнен".into(),
    });
    assert_eq!(desk.field(), "");
    assert_eq!(notices(&mut desk), 1, "somebody has to tell");
    desk.click(id("channel", [1; 32]));
    assert_eq!(desk.field(), "важное");
}

#[gpui_kit::test]
fn up_arrow_edits_the_last_own_message(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let own = said(ME, 1, "превет");
    let page = vec![said(ME, 0, "старое"), own.clone(), said(BORYA, 2, "?")];
    desk.page(1, page, true);
    desk.orders();
    desk.click_label("Сообщение");
    desk.press("up");
    assert_eq!(desk.field(), "превет");
    assert_eq!(desk.label("purpose").unwrap(), "Исправляешь сообщение");
    desk.press("escape");
    assert_eq!(desk.field(), "");
    assert!(desk.see("purpose").is_none());

    desk.press("up");
    desk.write("!");
    desk.press("enter");
    let orders = desk.orders();
    let [Command::Edit { id, text, .. }] = &orders[..] else {
        panic!("not a correction");
    };
    assert!(*id == own.id);
    assert_eq!(text, "превет!");
    assert_eq!(desk.field(), "");
}

#[gpui_kit::test]
fn answer_goes_with_the_message(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let question = said(BORYA, 0, "во сколько?");
    desk.page(1, vec![question.clone()], true);
    desk.orders();
    desk.at(|window, cx| window.right_click(row(&question), cx));
    desk.click_label("Ответить");
    assert_eq!(desk.label("purpose").unwrap(), "Отвечаешь: Боря");
    desk.write("в восемь");
    desk.press("enter");
    let orders = desk.orders();
    let [Command::Send { reply_to, .. }] = &orders[..] else {
        panic!("not an answer");
    };
    assert!(*reply_to == Some(question.id));
    assert!(desk.see("purpose").is_none());
}

#[gpui_kit::test]
fn other_people_cannot_be_edited(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let theirs = said(BORYA, 0, "моё");
    desk.page(1, vec![theirs.clone()], true);
    desk.at(|window, cx| window.right_click(row(&theirs), cx));
    assert!(desk.sees_label("Скопировать"));
    assert!(!desk.sees_label("Исправить"));
    assert!(!desk.sees_label("Удалить"));
    desk.click_label("Скопировать");
    let copied = desk.cx.read_from_clipboard().unwrap();
    assert_eq!(copied.text().unwrap(), "моё");
}

#[gpui_kit::test]
fn deleting_asks_first(cx: &mut TestAppContext) {
    let mut desk = open(cx);
    desk.hear(Update::Group(common::led_by_me()));
    let theirs = said(BORYA, 0, "чужое");
    desk.page(1, vec![theirs.clone()], true);
    desk.orders();
    desk.at(|window, cx| window.right_click(row(&theirs), cx));
    desk.click_label("Удалить");
    assert!(desk.orders().is_empty(), "not yet");
    desk.press("escape");
    assert!(desk.orders().is_empty());

    desk.at(|window, cx| window.right_click(row(&theirs), cx));
    desk.click_label("Удалить");
    desk.click_label("Удалить");
    let orders = desk.orders();
    assert!(matches!(orders[..], [Command::Delete(id)] if id == theirs.id));
    desk.message(Message {
        text: None,
        ..theirs.clone()
    });
    assert_eq!(desk.label(row(&theirs)).unwrap(), "Сообщение удалено");
}

#[gpui_kit::test]
fn reading_old_messages_is_not_interrupted(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let page = many(50);
    desk.page(1, page.clone(), true);
    desk.orders();
    scroll(&mut desk, 900.);
    assert!(matches!(desk.orders()[..], [Command::Look(None)]));
    let shown = page.iter().rev().find(|message| {
        let row = desk.see(row(message));
        row.is_some_and(|row| row.visible())
    });
    let shown = shown.unwrap().clone();
    let before = top(&mut desk, &shown);
    desk.message(said(BORYA, 1000, "новое"));
    assert_eq!(top(&mut desk, &shown), before);
    desk.hear(Update::Stale);
    let mut page = page;
    page.push(said(BORYA, 1000, "новое"));
    page.push(said(BORYA, 1001, "и ещё"));
    desk.page(1, page, true);
    assert!((top(&mut desk, &shown) - before).abs() < 1.);
    assert!(
        desk.orders()
            .iter()
            .all(|order| matches!(order, Command::Load { .. }))
    );
    scroll(&mut desk, -5000.);
    assert!(matches!(desk.orders()[..], [Command::Look(Some(_))]));
}

#[gpui_kit::test]
fn new_message_is_in_sight_at_the_end(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.page(1, many(50), true);
    let new = said(BORYA, 1000, "новое");
    desk.message(new.clone());
    assert!(desk.see(row(&new)).unwrap().visible());
}

#[gpui_kit::test]
fn older_page_is_asked_for_once(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let page: Vec<_> = many(100).split_off(50);
    let first = page[0].clone();
    let before_it = first.order();
    desk.page(1, page, false);
    desk.orders();
    scroll(&mut desk, 20_000.);
    let older = |orders: Vec<Command>| {
        let older = |order: &Command| matches!(order, Command::Older { .. });
        orders.iter().filter(|order| older(order)).count()
    };
    assert_eq!(older(desk.orders()), 1);
    scroll(&mut desk, 100.);
    assert_eq!(older(desk.orders()), 0);
    let before = top(&mut desk, &first);
    let mut messages = many(100);
    messages.truncate(50);
    desk.hear(Update::Page {
        channel: channel_id(1),
        messages,
        whole: true,
        part: Part::Older { before: before_it },
    });
    let moved = top(&mut desk, &first) - before;
    // The date above it is gone, the message itself is where it was.
    assert!(moved.abs() < 60., "{moved}");
}

#[gpui_kit::test]
fn long_words_do_not_widen_the_window(cx: &mut TestAppContext) {
    for talk in [Talk::Roomy, Talk::Dense, Talk::Bubbles] {
        long_words_fit(talk, cx);
    }
}

fn long_words_fit(talk: Talk, cx: &mut TestAppContext) {
    let mut desk = open(cx);
    desk.at(|_, cx| look::change(cx, |taste| taste.talk = talk));
    let mut long = group();
    long.name = "Г".repeat(120);
    long.channels[0].name = "к".repeat(60);
    long.people[1].name = "Ы".repeat(60);
    desk.hear(Update::Group(long));
    let page = vec![
        said(BORYA, 0, &"А".repeat(4000)),
        said(BORYA, 1, &format!("https://ya.ru/{}", "a".repeat(2000))),
        said(ME, 9, &"строка\n".repeat(100)),
    ];
    desk.page(1, page.clone(), true);
    desk.cx
        .simulate_window_resize(desk.window, gpui_kit::size(px(720.), px(480.)));
    let elements = desk.at(|window, _| window.elements());
    for element in elements.iter().filter(|element| element.visible()) {
        let right = f32::from(element.bounds().right());
        assert!(
            right <= 720.5,
            "{talk:?}: {:?} ends at {right}",
            element.path()
        );
    }
    let field = desk.at(|window, _| window.find_by_label("Сообщение").bounds());
    assert!(field.bottom() <= px(480.));
}

#[gpui_kit::test]
fn messages_are_shown_as_the_person_likes(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.page(
        1,
        vec![said(BORYA, 0, "Привет"), said(ME, 9, "Ну привет")],
        true,
    );
    let mut places = |talk| {
        desk.at(|_, cx| look::change(cx, |taste| taste.talk = talk));
        [0, 9].map(|number| {
            desk.see(id("words", said(ME, number, "").id.0))
                .unwrap()
                .bounds()
        })
    };
    let [theirs, mine] = places(Talk::Roomy);
    assert_eq!(theirs.left(), mine.left());
    let roomy = mine.top() - theirs.top();
    let [theirs, mine] = places(Talk::Dense);
    assert_eq!(theirs.left(), mine.left());
    assert!(mine.top() - theirs.top() < roomy);
    let [theirs, mine] = places(Talk::Bubbles);
    assert!(
        mine.left() > theirs.right(),
        "one's own are on the other side"
    );
    assert!(
        mine.size.width < px(200.),
        "a bubble is as wide as the words"
    );
}

#[gpui_kit::test]
fn switching_the_channel_keeps_the_draft(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click_label("Сообщение");
    desk.write("недописанное");
    desk.click(id("channel", [2; 32]));
    assert_eq!(desk.label("channel-name").unwrap(), "игры");
    assert_eq!(desk.field(), "");
    desk.write("другое");
    desk.click(id("channel", [1; 32]));
    assert_eq!(desk.field(), "недописанное");
    desk.click(id("channel", [2; 32]));
    assert_eq!(desk.field(), "другое");
}

/// A message with nothing but a link, and a click on it.
fn follow<'a>(cx: &'a mut TestAppContext, link: &str) -> Desk<'a> {
    let mut desk = open_group(cx);
    let message = said(BORYA, 0, link);
    desk.page(1, vec![message.clone()], true);
    let text = desk.at(|window, _| window.find(row(&message)).bounds());
    // Past the picture and the name, inside the bubble.
    let place = text.origin + point(px(110.), text.size.height - px(22.));
    gpui_kit::VisualTestContext::from_window(desk.window, desk.cx)
        .simulate_click(place, gpui_kit::Modifiers::default());
    desk.settle();
    desk
}

#[gpui_kit::test]
fn links_open_in_the_browser(cx: &mut TestAppContext) {
    let desk = follow(cx, "https://ya.ru/a");
    assert_eq!(desk.cx.opened_url().as_deref(), Some("https://ya.ru/a"));
}

#[gpui_kit::test]
fn disguised_link_opens_only_after_a_question(cx: &mut TestAppContext) {
    // The second letter is Russian.
    let link = "https://g\u{43e}ogle.com/a";
    let mut desk = follow(cx, link);
    assert_eq!(desk.cx.opened_url(), None);
    desk.click("ok");
    assert_eq!(desk.cx.opened_url().as_deref(), Some(link));
}

#[gpui_kit::test]
fn disguised_link_can_be_left_alone(cx: &mut TestAppContext) {
    let mut desk = follow(cx, "https://g\u{43e}ogle.com/a");
    desk.click("cancel");
    desk.settle();
    assert!(desk.see("cancel").is_none());
    assert_eq!(desk.cx.opened_url(), None);
}

#[gpui_kit::test]
fn unread_messages_are_counted(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.hear(Update::Unread(HashMap::from([(
        channel_id(2),
        unread(120),
    )])));
    assert_eq!(desk.label(id("unread", [2; 32])).unwrap(), "99+");
    desk.hear(Update::Unread(HashMap::new()));
    assert!(desk.see(id("unread", [2; 32])).is_none());
}

#[gpui_kit::test]
fn channel_is_created_and_opened(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click("new-channel");
    desk.write("кино");
    desk.press("enter");
    let orders = desk.orders();
    let created =
        |order: &Command| matches!(order, Command::AddChannel { name, .. } if name == "кино");
    assert!(orders.iter().any(created));
    desk.hear(Update::Show(channel_id(2)));
    assert_eq!(desk.label("channel-name").unwrap(), "игры");
}

#[gpui_kit::test]
fn invite_is_shown_only_to_the_admin(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    assert!(desk.see("invite").is_none());
    desk.hear(Update::Group(common::led_by_me()));
    desk.orders();
    desk.click("invite");
    assert!(matches!(
        desk.orders()[..],
        [Command::Ask(Question::Invite)]
    ));
    let link = "aravan://join/abc";
    desk.hear(Update::Secret(Question::Invite, link.into()));
    assert_eq!(desk.label("secret-link").unwrap(), link);
    desk.click("copy");
    let copied = desk.cx.read_from_clipboard().unwrap();
    assert_eq!(copied.text().unwrap(), link);
}

#[gpui_kit::test]
fn friends_who_are_here_come_first(cx: &mut TestAppContext) {
    let mut desk = open(cx);
    let mut many = group();
    many.people[1].online = false;
    many.people.push(person(3, "Вася"));
    desk.hear(Update::Group(many));
    let mut place = |n| desk.see(id("friend", user(n).0)).unwrap();
    assert_eq!(place(3).label(), Some("Вася, в сети"));
    assert_eq!(place(BORYA).label(), Some("Боря, не в сети"));
    assert!(place(3).bounds().top() < place(BORYA).bounds().top());
    assert!(desk.see(id("friend", user(ME).0)).is_none());
}

#[gpui_kit::test]
fn lost_reply_and_an_empty_channel_are_drawn(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    assert!(desk.see("empty").is_some());
    let mut answer = said(BORYA, 0, "ага");
    answer.reply = Some(aravan_ui::link::Reply {
        to: EventId([7; 32]),
        author: None,
        text: None,
    });
    desk.message(answer.clone());
    assert!(desk.see("empty").is_none());
    assert!(desk.see(row(&answer)).unwrap().visible());
}

/// Held messages stand in a strip of their own between the name of the channel
/// and the talk, so the row of the channel keeps all its buttons.
#[gpui_kit::test]
fn pinned_messages_stand_above_the_talk(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let held = said(BORYA, 0, "в субботу в шесть");
    let other = said(ME, 10, "взял мангал");
    desk.page(1, vec![held.clone(), other.clone()], true);
    assert!(desk.see("pinned").is_none(), "nothing is held yet");

    let pinned = Message {
        pinned: true,
        ..held.clone()
    };
    desk.hear(Update::Pinned {
        channel: channel_id(1),
        messages: vec![pinned.clone()],
    });
    let line = id("pinned-message", held.id.0);
    assert_eq!(desk.label(line).unwrap(), "Боря: в субботу в шесть");
    let strip = desk.see("pinned").expect("the strip is not drawn").bounds();
    let name = desk.see("channel-name").unwrap().bounds();
    let talk = desk.see(row(&other)).unwrap().bounds();
    assert!(
        name.bottom() <= strip.top(),
        "under the name of the channel"
    );
    assert!(strip.bottom() <= talk.top(), "above the talk");

    // The cross in the strip lets the message go.
    desk.click(id("unpin", held.id.0));
    let orders = desk.orders();
    let let_go = |order: &Command| matches!(order, Command::Pin { message, pinned } if *message == held.id && !*pinned);
    assert!(orders.iter().any(let_go), "it was not let go");

    // And it leaves the strip as soon as the program says it is not held.
    desk.message(held.clone());
    assert!(desk.see("pinned").is_none());
}

/// The strip holds three, and in a channel that has been held in for a year
/// the three worth seeing are the newest: somebody who has just held a
/// message looks for it right here. What is older is counted under them.
#[gpui_kit::test]
fn the_newest_held_messages_are_the_ones_in_sight(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let talk: Vec<_> = (0..5)
        .map(|n| said(BORYA, n * 10, &format!("разговор {n}")))
        .collect();
    desk.page(1, talk.clone(), true);
    desk.hear(Update::Pinned {
        channel: channel_id(1),
        messages: talk
            .iter()
            .map(|said| Message {
                pinned: true,
                ..said.clone()
            })
            .collect(),
    });

    for newest in &talk[2..] {
        let line = id("pinned-message", newest.id.0);
        assert!(
            desk.see(line).is_some(),
            "{:?} is held and new, so it is in the strip",
            newest.text
        );
    }
    for oldest in &talk[..2] {
        let line = id("pinned-message", oldest.id.0);
        assert!(
            desk.see(line).is_none(),
            "{:?} is held but old, so it is only counted",
            oldest.text
        );
    }
}

/// Pinning is about the channel, so it is in the menu of anybody's message.
#[gpui_kit::test]
fn any_message_can_be_held_from_its_menu(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let theirs = said(BORYA, 0, "в субботу в шесть");
    desk.page(1, vec![theirs.clone()], true);
    desk.orders();
    desk.at(|window, cx| window.right_click(row(&theirs), cx));
    assert!(!desk.sees_label("Открепить"));
    desk.click_label("Закрепить");
    let orders = desk.orders();
    let held = |order: &Command| matches!(order, Command::Pin { message, pinned } if *message == theirs.id && *pinned);
    assert!(orders.iter().any(held), "it was not held");

    // What is held already is offered the other way round.
    desk.message(Message {
        pinned: true,
        ..theirs.clone()
    });
    desk.at(|window, cx| window.right_click(row(&theirs), cx));
    assert!(!desk.sees_label("Закрепить"));
    assert!(desk.sees_label("Открепить"));
}
