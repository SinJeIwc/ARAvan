//! The shared album: how it begins and where it stands in the window.

mod common;

use std::collections::HashMap;

use aravan_protocol::{ChannelId, Right, Rights};
use aravan_ui::link::{Album, Command, Standing, Update};
use common::album::{ALBUM, album, photo, story};
use common::{BORYA, Desk, channel_id, group, id, open_group, tab, unread};
use gpui_kit::TestAppContext;

const TALK: usize = 0;
const SPECIAL: usize = 2;

fn seaside() -> Album {
    album(vec![story(1, "Море")], vec![photo(1, BORYA, 1)])
}

fn open_with(cx: &mut TestAppContext, album: Album) -> Desk<'_> {
    let mut desk = open_group(cx);
    desk.resize(1200., 900.);
    desk.hear(Update::Album(Some(album.into())));
    desk.orders();
    desk
}

fn makes_stories(desk: &mut Desk) -> usize {
    let orders = desk.orders().into_iter();
    let made = orders.filter(|order| matches!(order, Command::MakeStories));
    made.count()
}

/// The last thing that is said to be read.
fn reads(desk: &mut Desk) -> Option<Option<ChannelId>> {
    let orders = desk.orders().into_iter().rev();
    let mut looks = orders.filter_map(|order| match order {
        Command::Look(channel) => Some(channel),
        _ => None,
    });
    looks.next()
}

#[gpui_kit::test]
fn special_is_offered_beside_a_channel(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.resize(1200., 900.);
    for presses_enter in [false, true] {
        desk.click("new-channel");
        desk.settle();
        desk.write("Кино");
        desk.click(("kind", SPECIAL));
        desk.settle();
        assert_eq!(desk.label("sign").as_deref(), Some("Истории"));
        assert_eq!(desk.label("scenery").as_deref(), Some("Барханы"));
        assert!(desk.see("name-field").is_none(), "it has a name");
        assert!(desk.see(("icon", 0usize)).is_none());

        desk.click(("kind", TALK));
        desk.settle();
        assert_eq!(desk.label("sign").as_deref(), Some("Кино"), "it is kept");
        assert_eq!(desk.label("scenery").as_deref(), Some("Море"));

        desk.click(("kind", SPECIAL));
        desk.settle();
        match presses_enter {
            true => desk.press("enter"),
            false => desk.click("done"),
        }
        desk.settle();
        assert_eq!(makes_stories(&mut desk), 1);
        assert!(desk.see("board").is_none());
    }
}

#[gpui_kit::test]
fn second_stories_are_not_offered(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, album(vec![], vec![]));
    desk.click("new-channel");
    desk.settle();
    desk.click(("kind", SPECIAL));
    desk.settle();
    let done = desk.see("done").unwrap();
    assert_eq!(
        done.label().map(ToString::to_string).as_deref(),
        Some("Уже есть")
    );
    assert_eq!(done.disabled(), Some(true));
    desk.press("enter");
    desk.settle();
    assert_eq!(makes_stories(&mut desk), 0);
}

#[gpui_kit::test]
fn stories_stand_above_the_channels(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    assert!(desk.see("stories").is_none());
    desk.hear(Update::Album(Some(seaside().into())));
    let top = |desk: &mut Desk, id: gpui_kit::ElementId| desk.see(id).unwrap().bounds().top();
    let row = top(&mut desk, "stories".into());
    assert!(row < top(&mut desk, id("channel", [1; 32])));

    let count = id("unread", [ALBUM; 32]);
    assert!(desk.see(count.clone()).is_none());
    desk.hear(Update::Unread(HashMap::from([(
        channel_id(ALBUM),
        unread(3),
    )])));
    assert_eq!(desk.label(count).as_deref(), Some("3"));

    desk.orders();
    desk.click("stories");
    desk.settle();
    assert!(desk.see("album").is_some());
    assert!(desk.see("chat").is_none());
    assert!(desk.see("mark").is_none(), "no channel is open");
    assert_eq!(reads(&mut desk), Some(Some(channel_id(ALBUM))));

    // The program shows it as well, such as after a click on a notice.
    desk.click(id("channel", [1; 32]));
    desk.settle();
    assert!(desk.see("album").is_none());
    desk.hear(Update::Show(channel_id(ALBUM)));
    assert!(desk.see("album").is_some());
}

#[gpui_kit::test]
fn stories_give_way_to_a_channel(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, seaside());
    desk.click("stories");
    desk.settle();

    // The settings lie over them, and they are there again after that.
    desk.open_tab(tab::ME);
    assert!(desk.see("album").is_none());
    assert_eq!(reads(&mut desk), Some(None));
    desk.click("close-options");
    desk.settle();
    assert!(desk.see("album").is_some());

    // It is the channel that was open before.
    desk.click(id("channel", [1; 32]));
    desk.settle();
    assert!(desk.see("album").is_none());
    assert_eq!(reads(&mut desk), Some(Some(channel_id(1))));
    desk.write("привет");
    assert_eq!(desk.field(), "привет");

    // An admin deletes them while they are before the eyes.
    desk.click("stories");
    desk.settle();
    desk.hear(Update::Album(None));
    assert!(desk.see("album").is_none());
    assert!(desk.see("stories").is_none());
    desk.write(", друзья");
    assert_eq!(desk.field(), "привет, друзья");
}

#[gpui_kit::test]
fn empty_stories_invite_to_begin(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, album(vec![], vec![]));
    desk.click("stories");
    desk.settle();
    assert!(desk.see("album-empty").is_some());
    assert!(desk.see("add-photos").is_some());
    assert!(desk.see("new-story").is_some());

    // Whoever may not make events still adds photos.
    let mut group = group();
    group.can = Rights::of(&[Right::Invite]);
    desk.hear(Update::Group(group.clone()));
    assert!(desk.see("add-photos").is_some());
    assert!(desk.see("new-story").is_none());
    group.standing = Standing::Suspended;
    desk.hear(Update::Group(group));
    assert!(desk.see("add-photos").is_none());

    desk.hear(Update::Album(Some(seaside().into())));
    assert!(desk.see("album-empty").is_none());
}
