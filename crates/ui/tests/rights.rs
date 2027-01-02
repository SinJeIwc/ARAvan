//! Every button is there for those who may press it, and for nobody else.

mod common;

use aravan_protocol::{BlobHash, Right, Rights};
use aravan_ui::link::{Command, Delivery, File, Group, Message, Standing, Update};
use common::{BORYA, Desk, FIRE, ME, channel_id, crown, id, open, said, with_rooms};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;

const FILE: BlobHash = BlobHash([9; 32]);

/// What a person who may do nothing but this finds in the window.
#[derive(PartialEq, Eq, Debug, Default)]
struct Buttons {
    new_channel: bool,
    new_room: bool,
    change: bool,
    delete: bool,
    invite: bool,
    clean: bool,
    block: bool,
}

/// Borya has written something and sent a file.
fn theirs() -> Message {
    let file = File {
        hash: FILE,
        name: "карта.pdf".into(),
        size: 100,
        picture: None,
        danger: None,
        pretends: false,
        blocked: false,
        voice: false,
    };
    Message {
        files: vec![file],
        ..said(BORYA, 0, "вот карта")
    }
}

fn open_with(cx: &mut TestAppContext, group: Group) -> Desk<'_> {
    let mut desk = open(cx);
    desk.resize(1200., 900.);
    desk.hear(Update::Group(group));
    desk.page(1, vec![theirs()], true);
    desk.hear(Update::Files(vec![(FILE, Delivery::Here)]));
    desk.orders();
    desk
}

fn menu_has<const N: usize>(
    desk: &mut Desk,
    row: gpui_kit::ElementId,
    items: [&str; N],
) -> [bool; N] {
    desk.at(|window, cx| window.right_click(row, cx));
    let has = items.map(|item| desk.sees_label(item));
    desk.press("escape");
    desk.settle();
    has
}

fn buttons(desk: &mut Desk) -> Buttons {
    let [change, delete] = menu_has(desk, id("channel", [2; 32]), ["Изменить", "Удалить"]);
    let of_a_room = menu_has(desk, id("room", [FIRE; 32]), ["Изменить", "Удалить"]);
    assert_eq!(of_a_room, [change, delete]);
    let [clean] = menu_has(desk, common::row(&theirs()), ["Удалить"]);
    desk.click(id("file-more", FILE.0));
    let block = desk.sees_label("Запретить файл");
    desk.press("escape");
    desk.settle();
    // The dialog about a channel has a button of its own.
    let in_the_dialog = change && {
        desk.at(|window, cx| window.right_click(id("channel", [2; 32]), cx));
        desk.click_label("Изменить");
        desk.settle();
        let is_there = desk.see("delete").is_some();
        desk.press("escape");
        desk.settle();
        is_there
    };
    Buttons {
        new_channel: desk.see("new-channel").is_some(),
        new_room: desk.see("new-room").is_some(),
        change,
        delete: delete || in_the_dialog,
        invite: desk.see("invite").is_some(),
        clean,
        block,
    }
}

#[gpui_kit::test]
fn buttons_follow_the_rights(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, with_rooms());
    let nothing = Buttons::default;
    for (right, sees) in [
        (None, nothing()),
        (
            Some(Right::MakePlaces),
            Buttons {
                new_channel: true,
                new_room: true,
                change: true,
                ..nothing()
            },
        ),
        (
            Some(Right::DropPlaces),
            Buttons {
                delete: true,
                ..nothing()
            },
        ),
        (
            Some(Right::Invite),
            Buttons {
                invite: true,
                ..nothing()
            },
        ),
        (
            Some(Right::Clean),
            Buttons {
                clean: true,
                ..nothing()
            },
        ),
        (
            Some(Right::BlockFiles),
            Buttons {
                block: true,
                ..nothing()
            },
        ),
        (Some(Right::MakeStories), nothing()),
    ] {
        let mut group = with_rooms();
        group.can = right.map_or(Rights::NONE, |right| Rights::of(&[right]));
        desk.hear(Update::Group(group.clone()));
        assert_eq!(buttons(&mut desk), sees, "only {right:?}");

        // And with all the others there is everything but that.
        let Some(right) = right else { continue };
        group.can = Rights::ALL.with(right, false);
        desk.hear(Update::Group(group));
        let others = buttons(&mut desk);
        let differs = |a: bool, b: bool| a != b;
        assert!(differs(others.new_channel, sees.new_channel), "{right:?}");
        assert!(differs(others.new_room, sees.new_room), "{right:?}");
        assert!(differs(others.change, sees.change), "{right:?}");
        assert!(differs(others.delete, sees.delete), "{right:?}");
        assert!(differs(others.invite, sees.invite), "{right:?}");
        assert!(differs(others.clean, sees.clean), "{right:?}");
        assert!(differs(others.block, sees.block), "{right:?}");
    }
}

#[gpui_kit::test]
fn nobody_acts_while_nobody_listens(cx: &mut TestAppContext) {
    let mut group = with_rooms();
    crown(&mut group);
    group.standing = Standing::Suspended;
    let mut desk = open_with(cx, group);
    assert_eq!(buttons(&mut desk), Buttons::default());
}

#[gpui_kit::test]
fn channel_is_deleted_right_from_the_menu(cx: &mut TestAppContext) {
    let mut group = with_rooms();
    group.can = Rights::of(&[Right::DropPlaces]);
    let mut desk = open_with(cx, group);
    for (row, place) in [(("channel", 2), 2), (("room", FIRE), FIRE)] {
        let row = id(row.0, [row.1; 32]);
        desk.at(|window, cx| window.right_click(row, cx));
        desk.click_label("Удалить");
        desk.settle();
        assert!(desk.orders().is_empty(), "it asks first");
        assert!(desk.see("question").is_some());
        desk.click("ok");
        desk.settle();
        assert!(
            matches!(desk.orders()[..], [Command::DeleteChannel(id)] if id == channel_id(place))
        );
    }
}

/// Whoever may only invite takes back only their own invites.
#[gpui_kit::test]
fn invites_of_others_are_for_admins(cx: &mut TestAppContext) {
    let mut group = with_rooms();
    group.can = Rights::of(&[Right::Invite]);
    group.gone = vec![(common::user(40), "Тимур".into())];
    let mut desk = open_with(cx, group.clone());
    desk.open_tab(common::tab::FRIENDS);
    let invite = |n, by| aravan_ui::link::Invite {
        id: aravan_protocol::EventId([n; 32]),
        by: common::user(by),
        left_ms: 1000,
    };
    desk.hear(Update::Invites(vec![invite(1, BORYA), invite(2, ME)]));
    assert!(desk.see("new-invite").is_some());
    assert!(desk.see(("cancel-invite", 0usize)).is_none());
    assert!(desk.see(("cancel-invite", 1usize)).is_some());
    let gone = || id("person", [40; 32]);
    assert!(desk.see(gone()).is_none(), "nothing can be done about them");
    crown(&mut group);
    desk.hear(Update::Group(group));
    assert!(desk.see(gone()).is_some());
    assert!(desk.see(("cancel-invite", 0usize)).is_some());
}
