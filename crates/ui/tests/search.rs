//! Finding a message, the way to it and the way back.

mod common;

use aravan_ui::link::{Command, Counting, Find, Message, Part, Update};
use common::{BORYA, Desk, ME, channel_id, id, many, open_group, row, said, scroll, tab, top};
use gpui_kit::{ElementId, Modifiers, TestAppContext, VisualTestContext, px};

fn hit(message: &Message) -> ElementId {
    id("found", message.id.0)
}

fn found(desk: &mut Desk, words: &str, channel: Option<u8>, messages: &[(u8, &Message)]) {
    answer(desk, words, channel, messages, false, true);
}

fn answer(
    desk: &mut Desk,
    words: &str,
    channel: Option<u8>,
    messages: &[(u8, &Message)],
    more: bool,
    first: bool,
) {
    by(desk, Find::Words, words, channel, messages, more, first);
}

fn by(
    desk: &mut Desk,
    find: Find,
    words: &str,
    channel: Option<u8>,
    messages: &[(u8, &Message)],
    more: bool,
    first: bool,
) {
    let messages = messages.iter();
    desk.hear(Update::Found {
        words: words.into(),
        channel: channel.map(channel_id),
        find,
        messages: messages
            .map(|(channel, message)| (channel_id(*channel), (*message).clone()))
            .collect(),
        more,
        first,
    });
}

/// What was asked, and in which channel.
fn questions(desk: &mut Desk) -> Vec<(String, Option<u8>)> {
    let asked = desk.orders().into_iter().filter_map(|order| match order {
        Command::Search { words, channel, .. } => {
            Some((words, channel.map(|channel| channel.0.0[0])))
        }
        _ => None,
    });
    asked.collect()
}

/// A part of a long talk, with the way to go on from it.
fn around(desk: &mut Desk, channel: u8, messages: &[Message], message: &Message, last: bool) {
    desk.hear(Update::Page {
        channel: channel_id(channel),
        messages: messages.to_vec(),
        whole: false,
        part: Part::Around {
            message: message.id,
            last,
        },
    });
}

/// The window looks at the middle of a talk of 400 messages.
fn in_the_past(desk: &mut Desk) -> Vec<Message> {
    let all = many(400);
    desk.page(1, all[300..].to_vec(), false);
    let old = &all[150];
    let mut answer = said(BORYA, 4000, "вот это");
    answer.reply = Some(aravan_ui::link::Reply {
        to: old.id,
        author: Some(old.author),
        text: old.text.clone(),
    });
    desk.message(answer.clone());
    desk.click(id("quote", answer.id.0));
    around(desk, 1, &all[100..200], old, false);
    all
}

fn is_visible(desk: &mut Desk, message: &Message) -> bool {
    desk.see(row(message)).is_some_and(|row| row.visible())
}

#[gpui_kit::test]
fn words_are_found_and_shown(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click("search");
    assert!(desk.see("search-panel").is_some());
    desk.write("ё");
    desk.write("ж");
    assert!(
        questions(&mut desk).is_empty(),
        "the person is still typing"
    );
    desk.settle();
    assert_eq!(questions(&mut desk), [("ёж".into(), Some(1))]);

    let (one, two) = (said(ME, 5, "два ежа"), said(BORYA, 0, "Ёжик в тумане"));
    answer(
        &mut desk,
        "ёж",
        Some(1),
        &[(1, &one), (1, &two)],
        true,
        true,
    );
    let label = desk.label(hit(&two)).unwrap();
    assert!(label.starts_with("Боря, "), "{label}");
    assert!(label.ends_with(": Ёжик в тумане"), "{label}");
    assert!(!label.contains("общий"), "it is this channel: {label}");

    desk.orders();
    desk.click("more-found");
    let orders = desk.orders();
    let [Command::Search { before, .. }] = &orders[..] else {
        panic!("nothing is asked");
    };
    assert!(*before == Some(two.order()));
    desk.click("more-found");
    assert!(desk.orders().is_empty(), "once is enough");
    let three = said(BORYA, 1, "ежи");
    answer(&mut desk, "ёж", Some(1), &[(1, &three)], false, false);
    for message in [&one, &two, &three] {
        assert!(desk.see(hit(message)).is_some());
    }
    assert!(desk.see("more-found").is_none(), "that is all");

    desk.press("backspace");
    desk.press("backspace");
    desk.settle();
    assert!(questions(&mut desk).is_empty());
    assert!(desk.see(hit(&one)).is_none());
}

#[gpui_kit::test]
fn nothing_is_found(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.press("secondary-f");
    desk.write("!?");
    desk.settle();
    assert!(questions(&mut desk).is_empty(), "there is not a word in it");
    assert!(desk.see("nothing-found").is_none());
    desk.write("ы");
    desk.settle();
    assert!(desk.see("nothing-found").is_none(), "nobody has looked yet");
    found(&mut desk, "!?ы", Some(1), &[]);
    assert!(desk.see("nothing-found").is_some());
}

#[gpui_kit::test]
fn answers_to_older_questions_are_ignored(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.press("secondary-f");
    desk.write("кот");
    desk.settle();
    desk.write("ик");
    desk.settle();
    let asked = [("кот".into(), Some(1)), ("котик".into(), Some(1))];
    assert_eq!(questions(&mut desk), asked);
    let (old, new) = (said(BORYA, 0, "коты"), said(BORYA, 1, "котик"));
    found(&mut desk, "кот", Some(1), &[(1, &new), (1, &old)]);
    assert!(desk.see(hit(&old)).is_none());
    found(&mut desk, "котик", Some(1), &[(1, &new)]);
    assert!(desk.see(hit(&new)).is_some());
    // The next page of what was found before.
    answer(&mut desk, "котик", Some(1), &[(1, &old)], false, false);
    assert!(desk.see(hit(&old)).is_none());

    desk.click_label("Везде");
    desk.settle();
    assert_eq!(questions(&mut desk), [("котик".into(), None)]);
    found(&mut desk, "котик", Some(1), &[]);
    assert!(desk.see(hit(&new)).is_some());
}

#[gpui_kit::test]
fn next_page_does_not_come_before_the_first(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.press("secondary-f");
    desk.write("кот");
    desk.settle();
    let (one, two) = (said(BORYA, 1, "котик"), said(BORYA, 0, "коты"));
    answer(&mut desk, "кот", Some(1), &[(1, &one)], true, true);
    desk.click("more-found");
    // The person asks for something else and changes their mind.
    desk.click("search-field");
    desk.press("end");
    desk.write("и");
    desk.settle();
    desk.press("backspace");
    desk.settle();
    answer(&mut desk, "кот", Some(1), &[(1, &two)], false, false);
    assert!(desk.see(hit(&two)).is_none());
    found(&mut desk, "коти", Some(1), &[(1, &one)]);
    answer(&mut desk, "кот", Some(1), &[(1, &one)], true, true);
    assert!(desk.see(hit(&one)).is_some());
    assert!(desk.see("more-found").is_some());
}

#[gpui_kit::test]
fn found_message_opens_in_its_channel(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.resize(1400., 700.);
    desk.press("secondary-f");
    desk.settle();
    desk.write("сообщение");
    desk.click_label("Везде");
    let all = many(200);
    let old = &all[50];
    found(&mut desk, "сообщение", None, &[(2, old)]);
    assert!(desk.label(hit(old)).unwrap().contains("игры"));
    desk.orders();
    desk.click(hit(old));
    assert_eq!(desk.label("channel-name").unwrap(), "игры");
    let orders = desk.orders();
    let asked = orders.iter().filter_map(|order| match order {
        Command::Around { channel, message } => Some((*channel, *message)),
        Command::Load { .. } => panic!("the end is not needed"),
        _ => None,
    });
    assert!(asked.eq([(channel_id(2), old.id)]));
    around(&mut desk, 2, &all[..100], old, false);
    assert!(is_visible(&mut desk, old));
    assert!(is_visible(&mut desk, &all[49]), "and what was before it");
    assert!(desk.see("search-panel").is_some(), "there is room for both");
}

#[gpui_kit::test]
fn found_message_is_lit_for_a_while(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let page = many(60);
    desk.page(1, page.clone(), true);
    desk.press("secondary-f");
    desk.write("5");
    desk.settle();
    found(&mut desk, "5", Some(1), &[(1, &page[5]), (1, &page[59])]);
    desk.orders();
    let lit = |message: &Message| id("lit", message.id.0);
    desk.click(hit(&page[5]));
    assert!(is_visible(&mut desk, &page[5]));
    assert!(desk.see(lit(&page[5])).is_some());
    assert!(desk.see("search-panel").is_none(), "it would lie over it");
    let orders = desk.orders();
    assert!(matches!(orders[..], [Command::Look(None)]), "it is here");
    desk.wait(3000);
    assert!(desk.see(lit(&page[5])).is_some());
    desk.wait(2500);
    assert!(desk.see(lit(&page[5])).is_none());
    assert_eq!(desk.wait(500), 0, "and nothing is drawn afterwards");
}

#[gpui_kit::test]
fn quote_leads_to_the_message(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let all = many(400);
    let page = all[300..].to_vec();
    desk.page(1, page, false);
    let answer_to = |old: &Message, minute| {
        let mut answer = said(BORYA, minute, "вот это");
        answer.reply = Some(aravan_ui::link::Reply {
            to: old.id,
            author: Some(old.author),
            text: old.text.clone(),
        });
        answer
    };
    let (near, far) = (answer_to(&all[310], 5000), answer_to(&all[150], 5001));
    desk.message(near.clone());
    desk.message(far.clone());
    desk.orders();
    desk.click(id("quote", near.id.0));
    assert!(is_visible(&mut desk, &all[310]));
    let is_around = |order: &Command| matches!(order, Command::Around { .. });
    assert!(!desk.orders().iter().any(is_around), "it is here already");
    scroll(&mut desk, -20_000.);
    desk.click(id("quote", far.id.0));
    assert!(desk.orders().iter().any(is_around));
    around(&mut desk, 1, &all[100..200], &all[150], false);
    assert!(is_visible(&mut desk, &all[150]));
    assert!(desk.see(row(&far)).is_none());
}

#[gpui_kit::test]
fn lost_message_leads_nowhere(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let mut answer = said(BORYA, 0, "вот это");
    answer.reply = Some(aravan_ui::link::Reply {
        to: said(BORYA, 9, "").id,
        author: None,
        text: None,
    });
    desk.page(1, vec![answer.clone()], true);
    desk.orders();
    desk.click(id("quote", answer.id.0));
    assert!(desk.orders().is_empty());
}

#[gpui_kit::test]
fn news_do_not_stick_to_the_old_page(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let all = in_the_past(&mut desk);
    let new = said(BORYA, 9000, "новое");
    desk.message(new.clone());
    scroll(&mut desk, -20_000.);
    assert!(desk.see(row(&new)).is_none(), "there is a gap between them");
    // It has come late, but it is from here.
    scroll(&mut desk, 300.);
    let late = said(BORYA, 1995, "опоздало");
    desk.message(late.clone());
    assert!(desk.see(row(&late)).is_none());
    let late = said(BORYA, 1925, "опоздало");
    desk.message(late.clone());
    assert!(desk.see(row(&late)).is_some());

    // After a long break everything is read again, and the place is the same.
    let shown = all[100..200].iter().find(|old| is_visible(&mut desk, old));
    let shown = shown.unwrap().clone();
    let before = top(&mut desk, &shown);
    desk.orders();
    desk.hear(Update::Stale);
    let orders = desk.orders();
    let [Command::Around { message, .. }] = orders[..] else {
        panic!("another page is asked for");
    };
    let at = all.iter().position(|old| old.id == message).unwrap();
    around(&mut desk, 1, &all[at - 50..at + 50], &all[at], false);
    assert!((top(&mut desk, &shown) - before).abs() < 40.);
}

/// After a long break, or when the disk is slow.
#[gpui_kit::test]
fn nobody_is_led_astray_while_a_page_is_on_its_way(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let all = in_the_past(&mut desk);
    let old = &all[20];
    let mut answer = said(BORYA, 1955, "и ещё это");
    answer.reply = Some(aravan_ui::link::Reply {
        to: old.id,
        author: Some(old.author),
        text: old.text.clone(),
    });
    scroll(&mut desk, -20_000.);
    desk.message(answer.clone());
    desk.click(id("quote", answer.id.0));
    desk.orders();
    desk.hear(Update::Stale);
    let orders = desk.orders();
    let is_same =
        |order: &Command| matches!(order, Command::Around { message, .. } if *message == old.id);
    assert!(is_same(&orders[0]), "the end would come instead");
    around(&mut desk, 1, &all[..70], old, false);
    around(&mut desk, 1, &all[..70], old, false);
    assert!(is_visible(&mut desk, old));

    // The end has come first, and there is no need to go back from it.
    desk.hear(Update::Page {
        channel: channel_id(1),
        messages: all[70..].to_vec(),
        whole: false,
        part: Part::Newer {
            after: all[69].order(),
            last: true,
        },
    });
    assert!(desk.see("to-the-new").is_none());
    around(&mut desk, 1, &all[..70], old, false);
    assert!(desk.see("to-the-new").is_none());
}

#[gpui_kit::test]
fn looking_at_the_past_is_not_reading(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let all = in_the_past(&mut desk);
    let looks = |desk: &mut Desk| -> Vec<bool> {
        let orders = desk.orders().into_iter();
        let looks = orders.filter_map(|order| match order {
            Command::Look(channel) => Some(channel.is_some()),
            _ => None,
        });
        looks.collect()
    };
    assert_eq!(looks(&mut desk).last(), Some(&false));
    scroll(&mut desk, -20_000.);
    assert!(is_visible(&mut desk, &all[199]));
    assert!(looks(&mut desk).is_empty(), "it is not the end of the talk");
}

#[gpui_kit::test]
fn way_back_to_the_new_ones(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    for way in ["button", "answer", "notice"] {
        let all = in_the_past(&mut desk);
        desk.orders();
        match way {
            "button" => desk.click("to-the-new"),
            "answer" => {
                desk.write("вспомнил");
                desk.press("enter");
            }
            _ => desk.hear(Update::Show(channel_id(1))),
        }
        let orders = desk.orders();
        let is_load = |order: &Command| matches!(order, Command::Load { count: 0, .. });
        assert!(is_load(orders.last().unwrap()), "{way}");
        desk.page(1, all[300..].to_vec(), false);
        assert!(is_visible(&mut desk, &all[399]), "{way}");
        assert!(desk.see("to-the-new").is_none());
        let orders = desk.orders();
        assert!(matches!(orders[..], [Command::Look(Some(_))]), "{way}");
    }
}

#[gpui_kit::test]
fn scrolling_down_from_the_past_loads_more(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let all = in_the_past(&mut desk);
    let newer = |desk: &mut Desk| -> Vec<_> {
        let orders = desk.orders().into_iter();
        let newer = orders.filter_map(|order| match order {
            Command::Newer { after, .. } => Some(after),
            _ => None,
        });
        newer.collect()
    };
    assert!(newer(&mut desk).is_empty(), "the end of the page is far");
    let page = |desk: &mut Desk, after: &Message, messages: &[Message], last| {
        desk.hear(Update::Page {
            channel: channel_id(1),
            messages: messages.to_vec(),
            whole: false,
            part: Part::Newer {
                after: after.order(),
                last,
            },
        });
    };
    while desk.see(row(&all[193])).is_none() {
        scroll(&mut desk, -200.);
    }
    assert!(newer(&mut desk) == [all[199].order()], "once");
    let before = top(&mut desk, &all[193]);
    page(&mut desk, &all[199], &all[200..300], false);
    assert!((top(&mut desk, &all[193]) - before).abs() < 1.);
    assert!(newer(&mut desk).is_empty(), "nobody has asked for more");

    // Straight to the bottom, faster than the page comes.
    scroll(&mut desk, -20_000.);
    assert!(newer(&mut desk) == [all[299].order()]);
    page(&mut desk, &all[299], &all[300..], true);
    assert!(is_visible(&mut desk, &all[299]) && is_visible(&mut desk, &all[300]));
    assert!(!is_visible(&mut desk, &all[399]));
    assert!(desk.see("to-the-new").is_none());
    desk.orders();
    scroll(&mut desk, -20_000.);
    assert!(is_visible(&mut desk, &all[399]));
    let orders = desk.orders();
    assert!(matches!(orders[..], [Command::Look(Some(_))]));
    let new = said(BORYA, 9000, "новое");
    desk.message(new.clone());
    assert!(is_visible(&mut desk, &new));
}

#[gpui_kit::test]
fn search_works_from_the_keyboard(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.resize(1400., 700.);
    let page = many(60);
    desk.page(1, page.clone(), true);
    desk.press("secondary-f");
    desk.write("1");
    desk.press("enter");
    assert_eq!(questions(&mut desk), [("1".into(), Some(1))], "at once");
    let three = [&page[31], &page[21], &page[1]];
    found(&mut desk, "1", Some(1), &three.map(|message| (1, message)));
    let chosen = |desk: &mut Desk| three.map(|one| desk.is_chosen(hit(one)) == Some(true));
    assert_eq!(chosen(&mut desk), [true, false, false]);
    desk.press("down");
    desk.press("down");
    desk.press("down");
    assert_eq!(chosen(&mut desk), [false, false, true], "there is an end");
    desk.press("up");
    desk.press("enter");
    assert_eq!(chosen(&mut desk), [false, true, false]);
    assert!(is_visible(&mut desk, &page[21]));
    assert!(questions(&mut desk).is_empty());
    // The field still has the focus.
    desk.press("down");
    desk.press("enter");
    assert!(is_visible(&mut desk, &page[1]));

    // The same words are ready to be replaced.
    desk.press("secondary-f");
    desk.write("2");
    desk.settle();
    assert_eq!(questions(&mut desk), [("2".into(), Some(1))]);
    desk.press("escape");
    assert!(desk.see("search-panel").is_none());
    desk.write("я тут");
    assert_eq!(desk.field(), "я тут");
}

#[gpui_kit::test]
fn search_leaves_room_for_the_chat(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    for (width, height, over) in [(720., 480., true), (1180., 760., false)] {
        desk.resize(width, height);
        let before = desk.see("chat").unwrap().bounds();
        desk.press("secondary-f");
        desk.settle();
        let (chat, panel) = (desk.see("chat"), desk.see("search-panel"));
        let (chat, panel) = (chat.unwrap().bounds(), panel.unwrap().bounds());
        assert!(panel.right() <= px(width) && panel.bottom() <= px(height));
        match over {
            true => assert_eq!(chat, before),
            false => assert!(chat.right() < panel.left() && chat.size.width > px(500.)),
        }
        desk.press("escape");
    }
}

/// In a narrow window the bell of the channel is right under the cross.
#[gpui_kit::test]
fn clicks_do_not_go_through_the_panel(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.resize(900., 640.);
    let under = ["search", "mute"].map(|id| desk.see(id).unwrap().bounds());
    for place in under {
        desk.press("secondary-f");
        desk.settle();
        let panel = desk.see("panel").unwrap().bounds();
        assert!(panel.contains(&place.center()));
        let cross = desk.see("close-search").unwrap().bounds();
        desk.orders();
        VisualTestContext::from_window(desk.window, desk.cx)
            .simulate_click(place.center(), Modifiers::default());
        assert!(desk.orders().is_empty());
        let closed = desk.see("search-panel").is_none();
        assert_eq!(closed, cross.contains(&place.center()));
        desk.press("escape");
    }
}

#[gpui_kit::test]
fn search_and_settings_take_turns(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    // The buttons are not under the panel.
    desk.resize(1200., 700.);
    desk.open_tab(tab::LOOK);
    desk.press("secondary-f");
    assert!(desk.see("options").is_none());
    assert!(desk.see("search-panel").is_some());
    desk.write("кот");
    desk.settle();
    let cat = said(BORYA, 0, "кот");
    found(&mut desk, "кот", Some(1), &[(1, &cat)]);
    desk.click("settings");
    assert!(desk.see("options").is_some());
    assert!(desk.see("search-panel").is_none());
    desk.orders();
    desk.press("secondary-f");
    assert!(desk.see(hit(&cat)).is_some(), "it remembers");
    assert!(questions(&mut desk).is_empty());
    for close in ["search", "close-search"] {
        desk.click(close);
        assert!(desk.see("search-panel").is_none(), "{close}");
        desk.click("search");
        desk.settle();
        assert!(desk.see("search-panel").is_some());
    }
}

#[gpui_kit::test]
fn search_here_goes_along_to_another_channel(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.resize(1400., 700.);
    desk.press("secondary-f");
    desk.write("кот");
    desk.settle();
    desk.orders();
    desk.click(id("channel", channel_id(2).0.0));
    desk.settle();
    assert_eq!(questions(&mut desk), [("кот".into(), Some(2))]);
}

#[gpui_kit::test]
fn what_is_found_changes_with_the_message(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.press("secondary-f");
    desk.write("кот");
    desk.settle();
    let (one, two) = (said(BORYA, 0, "кот"), said(BORYA, 1, "котик"));
    found(&mut desk, "кот", Some(1), &[(1, &two), (1, &one)]);
    let mut change = |message: Message| {
        desk.hear(Update::Message {
            channel: channel_id(1),
            message: message.clone(),
            new: false,
        });
        desk.label(hit(&message))
    };
    let mut edited = one.clone();
    edited.text = Some("кот и кит".into());
    assert!(change(edited).unwrap().ends_with("кот и кит"));
    let mut deleted = two.clone();
    deleted.text = None;
    assert_eq!(change(deleted), None);
}

/// What was asked and how it was to be found.
fn ways(desk: &mut Desk) -> Vec<(String, Find)> {
    let asked = desk.orders().into_iter().filter_map(|order| match order {
        Command::Search { words, find, .. } => Some((words, find)),
        _ => None,
    });
    asked.collect()
}

#[gpui_kit::test]
fn a_message_is_found_by_what_it_was_about(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.press("secondary-f");
    desk.write("чинили кран");
    desk.settle();
    assert_eq!(ways(&mut desk), [("чинили кран".into(), Find::Words)]);

    desk.click_label("По смыслу");
    desk.settle();
    let asked = desk.all_orders();
    assert!(
        asked
            .iter()
            .any(|order| matches!(order, Command::AskCounting)),
        "it asks at once whether there is anything to count with"
    );
    let asked: Vec<_> = asked
        .into_iter()
        .filter_map(|order| match order {
            Command::Search {
                words,
                before,
                find,
                ..
            } => Some((words, before.is_some(), find)),
            _ => None,
        })
        .collect();
    assert_eq!(asked, [("чинили кран".into(), false, Find::Meaning)]);

    // The words are in neither of them, and they are found all the same: the
    // closest first, in the order the core gave them.
    let (close, far) = (
        said(BORYA, 5, "смеситель на кухне больше не течёт"),
        said(ME, 9, "завтра зайду"),
    );
    by(
        &mut desk,
        Find::Meaning,
        "чинили кран",
        Some(1),
        &[(1, &close), (1, &far)],
        false,
        true,
    );
    for message in [&close, &far] {
        assert!(desk.see(hit(message)).is_some());
    }
    assert!(
        desk.see("more-found").is_none(),
        "by meaning there is one page of the closest and nothing after it"
    );

    // And back: the same words, now letter by letter.
    desk.click_label("По словам");
    desk.settle();
    assert_eq!(ways(&mut desk), [("чинили кран".into(), Find::Words)]);
}

#[gpui_kit::test]
fn the_window_says_when_there_is_nothing_to_count_the_meaning_with(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.press("secondary-f");
    desk.settle();
    desk.click_label("По смыслу");
    desk.settle();
    assert!(desk.see("no-meaning").is_none(), "nobody has answered yet");
    desk.hear(Update::Counting(None));
    desk.settle();
    assert!(desk.see("no-meaning").is_some());

    // The search by words is not touched by any of it.
    desk.click_label("По словам");
    desk.write("кот");
    desk.settle();
    assert!(desk.see("no-meaning").is_none());
    assert_eq!(ways(&mut desk), [("кот".into(), Find::Words)]);
    let found_one = said(BORYA, 0, "кот");
    found(&mut desk, "кот", Some(1), &[(1, &found_one)]);
    assert!(desk.see(hit(&found_one)).is_some());
}

#[gpui_kit::test]
fn the_window_shows_how_much_has_been_counted(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.press("secondary-f");
    let counted = |counted, left| Update::Counting(Some(Counting { counted, left }));
    desk.hear(counted(12, 100));
    desk.settle();
    assert!(
        desk.see("counting").is_none(),
        "the search by words knows the whole history anyway"
    );
    desk.click_label("По смыслу");
    desk.settle();
    assert!(desk.see("counting").is_some());
    desk.hear(counted(112, 0));
    desk.settle();
    assert!(desk.see("counting").is_none(), "there is nothing left");
}
