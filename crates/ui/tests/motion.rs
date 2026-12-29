//! What moves in the group screen, and what does not.

mod common;

use std::collections::HashMap;

use aravan_protocol::ChannelLook;
use aravan_ui::link::{Channel, Message, Part, Update};
use aravan_ui::look;
use aravan_ui::motion::Motion;
use common::{BORYA, Desk, ME, channel_id, group, id, open_group, said};
use gpui_kit::{Bounds, ElementId, Pixels, TestAppContext};

fn row(message: &Message) -> ElementId {
    id("message", message.id.0)
}

fn sweep(message: &Message) -> ElementId {
    id("sweep", message.id.0)
}

fn channel(n: u8) -> ElementId {
    id("channel", channel_id(n).0.0)
}

fn bounds(desk: &mut Desk, id: impl Into<ElementId>) -> Bounds<Pixels> {
    desk.see(id).expect("not drawn").bounds()
}

fn come(desk: &mut Desk, message: &Message) {
    let update = Update::Message {
        channel: channel_id(1),
        message: message.clone(),
        new: true,
    };
    assert!(desk.updates.send(update).is_ok());
    desk.wait(0);
}

#[gpui_kit::test]
fn only_new_messages_arrive_with_a_sweep(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let page: Vec<_> = (20..24).map(|n| said(BORYA, n * 10, "давно")).collect();
    desk.page(1, page.clone(), false);
    let places: Vec<_> = page.iter().map(|old| bounds(&mut desk, row(old))).collect();
    assert_eq!(desk.wait(100), 0, "a page is there at once");

    let older = vec![said(BORYA, 100, "ещё раньше")];
    desk.hear(Update::Page {
        channel: channel_id(1),
        messages: older.clone(),
        whole: true,
        part: Part::Older {
            before: page[0].order(),
        },
    });
    assert_eq!(desk.wait(100), 0);
    assert!(desk.see(sweep(&older[0])).is_none());

    let new = said(BORYA, 300, "только что");
    come(&mut desk, &new);
    desk.wait(100);
    let halfway = bounds(&mut desk, row(&new));
    assert!(desk.see(sweep(&new)).is_some());
    for old in page.iter().chain(&older) {
        assert!(desk.see(sweep(old)).is_none());
    }
    desk.settle();
    assert!(desk.see(sweep(&new)).is_none());
    let there = bounds(&mut desk, row(&new));
    assert!(halfway.top() > there.top(), "it comes from below");
    assert_eq!(desk.wait(1000), 0, "and nothing is drawn afterwards");
    let moved = bounds(&mut desk, row(&page[0])).top();
    assert!(moved < places[0].top(), "it has made room for the new one");
}

#[gpui_kit::test]
fn calm_is_without_the_light(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.at(|_, cx| look::change(cx, |taste| taste.motion = Motion::Calm));
    let new = said(BORYA, 300, "только что");
    come(&mut desk, &new);
    assert!(desk.wait(100) > 0);
    assert!(desk.see(sweep(&new)).is_none());
}

#[gpui_kit::test]
fn flood_does_not_dance(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let flood: Vec<_> = (0..200)
        .map(|n| said(BORYA, n * 10, "пропущенное"))
        .collect();
    for message in &flood {
        let update = Update::Message {
            channel: channel_id(1),
            message: message.clone(),
            new: true,
        };
        assert!(desk.updates.send(update).is_ok());
    }
    desk.wait(100);
    let last = flood.last().unwrap();
    assert!(desk.see(row(last)).is_some());
    assert!(desk.see(sweep(last)).is_none(), "nobody can follow that");
}

#[gpui_kit::test]
fn nothing_moves_when_asked_not_to(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.at(|_, cx| look::change(cx, |taste| taste.motion = Motion::Still));
    assert!(
        desk.at(|_, cx| cx.reduce_motion()),
        "menus have to know too"
    );
    let new = said(BORYA, 300, "только что");
    let gone = Message {
        text: None,
        ..new.clone()
    };
    let unread = |count| Update::Unread(HashMap::from([(channel_id(2), common::unread(count))]));
    let message = |message| Update::Message {
        channel: channel_id(1),
        message,
        new: true,
    };
    let page = Update::Page {
        channel: channel_id(2),
        messages: vec![said(BORYA, 0, "в играх")],
        whole: true,
        part: Part::Last,
    };
    for update in [unread(1), message(new), unread(2), message(gone)] {
        assert!(desk.updates.send(update).is_ok());
        assert_eq!(desk.wait(100), 0);
    }
    desk.write("привет");
    desk.wait(100);
    desk.press("enter");
    // Fields and sliders of the kit take one to measure themselves.
    assert!(desk.wait(100) <= 1);
    desk.click(channel(2));
    desk.hear(page);
    assert_eq!(desk.wait(100), 0);
    desk.click("settings");
    assert!(desk.wait(100) <= 1);
    assert_eq!(desk.wait(100), 0);
    desk.at(|_, cx| look::change(cx, |taste| taste.motion = Motion::All));
    assert!(!desk.at(|_, cx| cx.reduce_motion()));
}

#[gpui_kit::test]
fn every_event_moves_and_comes_to_rest(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let unread = |count| Update::Unread(HashMap::from([(channel_id(2), common::unread(count))]));
    desk.hear(unread(1));
    assert_eq!(desk.wait(100), 0, "it was there before the window");
    let own = said(ME, 300, "только что");
    let gone = Message {
        text: None,
        ..own.clone()
    };
    let message = |message| Update::Message {
        channel: channel_id(1),
        message,
        new: true,
    };
    for update in [unread(2), message(own), message(gone)] {
        assert!(desk.updates.send(update).is_ok());
        assert!(desk.wait(100) > 0);
        desk.settle();
        assert_eq!(desk.wait(1000), 0);
    }
    assert!(desk.updates.send(unread(1)).is_ok());
    assert_eq!(desk.wait(100), 0, "less is not news");
    desk.write("привет");
    desk.press("enter");
    assert!(desk.wait(100) > 0);
    desk.settle();
    assert_eq!(desk.wait(1000), 0);
}

#[gpui_kit::test]
fn channel_mark_slides_to_the_chosen_channel(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let mut group = group();
    group.channels.push(Channel {
        id: channel_id(3),
        name: "кино".into(),
        look: ChannelLook::default(),
        muted: false,
    });
    desk.hear(Update::Group(group));
    let under = |desk: &mut Desk, n| {
        let (mark, row) = (bounds(desk, "mark"), bounds(desk, channel(n)));
        (mark.top() - row.top()).abs() < Pixels::from(0.5) && mark.size == row.size
    };
    assert!(under(&mut desk, 1));
    desk.click(channel(3));
    desk.wait(100);
    let halfway = bounds(&mut desk, "mark").center().y;
    let [first, third] = [1, 3].map(|n| bounds(&mut desk, channel(n)).center().y);
    assert!(first < halfway && halfway < third);
    // The person has changed their mind.
    desk.click(channel(2));
    desk.settle();
    assert!(under(&mut desk, 2));
    assert_eq!(desk.wait(1000), 0);
}

#[gpui_kit::test]
fn channel_comes_from_where_it_is(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let old = said(BORYA, 0, "в играх");
    for (n, from_below) in [(2, true), (1, false)] {
        desk.click(channel(n));
        assert!(
            desk.updates
                .send(Update::Page {
                    channel: channel_id(n),
                    messages: vec![old.clone()],
                    whole: true,
                    part: Part::Last,
                })
                .is_ok()
        );
        desk.wait(50);
        let halfway = bounds(&mut desk, row(&old)).left();
        desk.settle();
        let there = bounds(&mut desk, row(&old)).left();
        assert!(halfway != there);
        assert_eq!(halfway > there, from_below);
    }
}
