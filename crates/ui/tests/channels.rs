//! Channels and rooms get another name or go away.

mod common;

use aravan_protocol::ChannelId;
use aravan_ui::link::{Command, Group, Standing, Update};
use common::{Desk, FIRE, channel_id, id, open, with_rooms};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{ElementId, TestAppContext};

const RENAME: &str = "Переименовать";
const DELETE: &str = "Удалить";

fn group_of(admin: bool) -> Group {
    let mut group = with_rooms();
    group.channels.push(aravan_ui::link::Channel {
        id: channel_id(3),
        name: "кино".into(),
        muted: false,
    });
    group.people[0].admin = admin;
    group
}

fn open_as(cx: &mut TestAppContext, group: Group) -> Desk<'_> {
    let mut desk = open(cx);
    desk.resize(1200., 900.);
    desk.hear(Update::Group(group));
    desk.page(1, vec![], true);
    desk.orders();
    desk
}

fn channel(n: u8) -> ElementId {
    id("channel", [n; 32])
}

fn menu_of(desk: &mut Desk, row: ElementId) {
    desk.at(|window, cx| window.right_click(row, cx));
}

fn close_menu(desk: &mut Desk) {
    desk.press("escape");
    assert!(!desk.sees_label(RENAME), "the menu is still open");
}

fn renamed(desk: &mut Desk) -> Option<(ChannelId, String)> {
    let orders = desk.orders().into_iter();
    let mut renamed = orders.filter_map(|order| match order {
        Command::RenameChannel { channel, name } => Some((channel, name)),
        _ => None,
    });
    let first = renamed.next();
    assert!(renamed.next().is_none(), "once is enough");
    first
}

fn deleted(desk: &mut Desk) -> Option<ChannelId> {
    desk.orders().into_iter().find_map(|order| match order {
        Command::DeleteChannel(channel) => Some(channel),
        _ => None,
    })
}

#[gpui_kit::test]
fn anybody_renames_a_channel(cx: &mut TestAppContext) {
    let mut desk = open_as(cx, group_of(false));
    for (row, what, name) in [
        (channel(2), channel_id(2), "игры"),
        (id("room", [FIRE; 32]), channel_id(FIRE), "Костёр"),
    ] {
        menu_of(&mut desk, row.clone());
        desk.click_label(RENAME);
        let field = desk.see("name-field").unwrap();
        assert_eq!(field.value().unwrap(), name, "the name is there already");
        desk.write("Шахматы ");
        desk.press("enter");
        desk.settle();
        assert_eq!(renamed(&mut desk), Some((what, "Шахматы".into())));
        assert!(desk.see("name-field").is_none());

        // The same name is not worth telling the friends about.
        menu_of(&mut desk, row);
        desk.click_label(RENAME);
        desk.click("rename");
        desk.settle();
        assert_eq!(renamed(&mut desk), None);
        assert!(desk.see("name-field").is_none());
    }
}

#[gpui_kit::test]
fn only_an_admin_deletes_a_channel(cx: &mut TestAppContext) {
    let rows = [channel(2), id("room", [FIRE; 32])];
    let mut desk = open_as(cx, group_of(false));
    for row in rows.clone() {
        menu_of(&mut desk, row);
        assert!(!desk.sees_label(DELETE));
        close_menu(&mut desk);
    }
    desk.hear(Update::Group(group_of(true)));
    for (row, what) in rows.into_iter().zip([2, FIRE]) {
        menu_of(&mut desk, row.clone());
        desk.click_label(DELETE);
        desk.settle();
        assert_eq!(deleted(&mut desk), None, "it asks first");
        desk.click_label("Отмена");
        desk.settle();
        assert_eq!(deleted(&mut desk), None);
        menu_of(&mut desk, row);
        desk.click_label(DELETE);
        desk.settle();
        desk.click_label(DELETE);
        desk.settle();
        assert_eq!(deleted(&mut desk), Some(channel_id(what)));
    }
}

/// There would be nowhere to write.
#[gpui_kit::test]
fn last_channel_is_not_deleted(cx: &mut TestAppContext) {
    let mut group = group_of(true);
    group.channels.truncate(1);
    let mut desk = open_as(cx, group);
    menu_of(&mut desk, channel(1));
    assert!(desk.sees_label(RENAME) && !desk.sees_label(DELETE));
    close_menu(&mut desk);
    // A room is not a channel to write in.
    menu_of(&mut desk, id("room", [FIRE; 32]));
    assert!(desk.sees_label(DELETE));
}

#[gpui_kit::test]
fn who_may_not_write_changes_no_channels(cx: &mut TestAppContext) {
    let mut group = group_of(true);
    group.standing = Standing::Suspended;
    group.channels[1].muted = true;
    let mut desk = open_as(cx, group);
    menu_of(&mut desk, channel(2));
    assert!(desk.sees_label("Включить уведомления"));
    assert!(!desk.sees_label(RENAME) && !desk.sees_label(DELETE));
    desk.press("escape");
    menu_of(&mut desk, id("room", [FIRE; 32]));
    assert!(!desk.sees_label(RENAME) && !desk.sees_label(DELETE));
}

#[gpui_kit::test]
fn open_channel_was_deleted(cx: &mut TestAppContext) {
    let mut desk = open_as(cx, group_of(true));
    let loads = |desk: &mut Desk| {
        desk.orders().into_iter().find_map(|order| match order {
            Command::Load { channel, .. } => Some(channel),
            _ => None,
        })
    };
    desk.click(channel(2));
    assert_eq!(loads(&mut desk), Some(channel_id(2)));
    let mut group = group_of(true);
    group.channels.remove(1);
    desk.hear(Update::Group(group.clone()));
    assert_eq!(loads(&mut desk), Some(channel_id(3)), "the next one");
    group.channels.pop();
    desk.hear(Update::Group(group.clone()));
    assert_eq!(loads(&mut desk), Some(channel_id(1)), "the one before");

    // Two admins have deleted the last two at the same time.
    group.channels.clear();
    desk.hear(Update::Group(group.clone()));
    desk.settle();
    assert!(!desk.sees_label("Сообщение"), "there is nowhere to write");
    assert!(desk.see("new-channel").is_some());
    group.channels = group_of(true).channels;
    desk.hear(Update::Group(group));
    assert_eq!(loads(&mut desk), Some(channel_id(1)));
    assert!(desk.sees_label("Сообщение"));
}
