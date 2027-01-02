//! The settings: where they are, and what is behind them.

mod common;

use aravan_ui::link::{AlbumSpace, Automatic, Command, Sound, Space, TalkKey, Update};
use common::{
    BORYA, Desk, FIRE, ME, album, channel_id, id, open_group, open_rooms, said, seat, tab, voice,
};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{InputEvent as _, ScrollDelta, ScrollEvent, TestAppContext, point, px};

/// What every tab is called inside.
const TABS: [&str; 8] = [
    "me-tab",
    "computers-tab",
    "look-tab",
    "sound-tab",
    "space-tab",
    "friends-tab",
    "ways-tab",
    "about-tab",
];

fn channel() -> gpui_kit::ElementId {
    id("channel", channel_id(1).0.0)
}

/// Which channel the program was last told that the person sees.
fn looks(desk: &mut Desk) -> Vec<Option<aravan_protocol::ChannelId>> {
    let orders = desk.orders().into_iter();
    let looks = orders.filter_map(|order| match order {
        Command::Look(channel) => Some(channel),
        _ => None,
    });
    looks.collect()
}

#[gpui_kit::test]
fn settings_take_the_place_of_the_chat(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    assert!(desk.see("options").is_none() && desk.see("tabs").is_none());
    let chat = desk.see("chat").unwrap().bounds();
    for close in ["close-options", "escape", "settings"] {
        desk.click("settings");
        desk.settle();
        assert_eq!(desk.see("options").expect("not drawn").bounds(), chat);
        assert!(desk.see("tabs").is_some());
        assert!(desk.see("chat").is_none() && desk.see(channel()).is_none());
        match close {
            "escape" => desk.press("escape"),
            button => desk.click(button),
        }
        desk.settle();
        assert!(desk.see("options").is_none(), "{close}");
        assert!(desk.see(channel()).is_some());
        assert_eq!(desk.see("chat").unwrap().bounds(), chat);
        // And one can go on writing at once.
        desk.write("а");
    }
    assert_eq!(desk.field(), "ааа");
}

#[gpui_kit::test]
fn every_tab_opens(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    for (number, name) in TABS.into_iter().enumerate() {
        desk.open_tab(number);
        assert_eq!(desk.is_chosen(("tab", number)), Some(true), "{name}");
        for other in TABS {
            assert_eq!(desk.see(other).is_some(), other == name, "{name}: {other}");
        }
    }
    assert!(desk.see(("tab", TABS.len())).is_none());
    // The same one is there next time.
    desk.press("escape");
    desk.click("settings");
    desk.settle();
    assert!(desk.see("about-tab").is_some());
}

#[gpui_kit::test]
fn every_tab_begins_at_the_top(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.open_tab(tab::LOOK);
    let top = |desk: &mut Desk| desk.see("tab-title").map(|it| it.bounds().top());
    let before = top(&mut desk);
    assert!(before.is_some());
    desk.at(|window, cx| {
        let wheel = ScrollEvent {
            position: window.find("look-tab").bounds().center(),
            delta: ScrollDelta::Pixels(point(px(0.), px(-600.))),
            ..Default::default()
        };
        window.dispatch_event(wheel.to_platform_input(), cx);
    });
    assert_ne!(top(&mut desk), before);
    desk.open_tab(tab::COMPUTERS);
    assert_eq!(top(&mut desk), before);
}

#[gpui_kit::test]
fn sound_opens_from_the_voice_room(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    desk.resize(1300., 900.);
    desk.hear(Update::Voice(voice(vec![seat(FIRE, ME)])));
    desk.orders();
    desk.click("sound");
    desk.settle();
    assert!(desk.see("sound-tab").is_some());
    let asked = |desk: &mut Desk, what: fn(&Command) -> bool| desk.orders().iter().any(what);
    assert!(asked(&mut desk, |it| matches!(it, Command::AskDevices)));
    let (sheet, room) = (desk.see("options").unwrap(), desk.see("room").unwrap());
    assert!(sheet.bounds().right() < room.bounds().left());

    let chosen = Sound {
        echo: true,
        noise: true,
        strong: false,
        gain: false,
        music: false,
        hold_to_talk: true,
        volume: 100,
        threshold: 0,
        microphone: None,
        speakers: None,
        fps: 60,
    };
    let key = TalkKey::Waiting;
    desk.hear(Update::Sound { chosen, key });
    desk.orders();
    // The program hears the key by itself, and here it does nothing.
    desk.press("escape");
    assert!(desk.see("sound-tab").is_some());
    desk.click(("tab", tab::ME));
    assert!(asked(&mut desk, |it| matches!(
        it,
        Command::ChooseKey(false)
    )));
}

#[gpui_kit::test]
fn message_under_the_settings_is_not_read(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click("settings");
    desk.settle();
    assert_eq!(looks(&mut desk), [None]);
    desk.message(said(BORYA, 5, "ты где?"));
    desk.settle();
    assert_eq!(looks(&mut desk), []);
    desk.press("escape");
    desk.settle();
    assert_eq!(looks(&mut desk), [Some(channel_id(1))]);
}

#[gpui_kit::test]
fn settings_fit_into_a_small_window(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.resize(720., 480.);
    for (number, name) in TABS.into_iter().enumerate() {
        desk.click("settings");
        desk.settle();
        // The last ones may be further down.
        let list = desk.see("tabs").unwrap().bounds();
        if desk
            .see(("tab", number))
            .is_none_or(|tab| tab.bounds().bottom() > list.bottom())
        {
            desk.at(|window, cx| {
                let wheel = ScrollEvent {
                    position: window.find("tabs").bounds().center(),
                    delta: ScrollDelta::Pixels(point(px(0.), px(-400.))),
                    ..Default::default()
                };
                window.dispatch_event(wheel.to_platform_input(), cx);
            });
        }
        desk.click(("tab", number));
        desk.settle();
        let sheet = desk.see(name).expect(name).bounds();
        assert!(sheet.right() <= px(720.) && sheet.bottom() <= px(480.));
        desk.click("settings");
        desk.settle();
        assert!(desk.see("options").is_none());
    }
}

#[gpui_kit::test]
fn channel_that_calls_closes_the_settings(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    for channel in [2, 2] {
        desk.click("settings");
        desk.settle();
        desk.hear(Update::Show(channel_id(channel)));
        assert!(desk.see("options").is_none());
        assert!(desk.see("chat").is_some());
    }
}

#[gpui_kit::test]
fn place_for_files_is_chosen(cx: &mut TestAppContext) {
    const GB: u64 = 1 << 30;
    let mut desk = open_group(cx);
    desk.click("settings");
    desk.settle();
    desk.orders();
    desk.click(("tab", tab::SPACE));
    let asks = |desk: &mut Desk| {
        let orders = desk.orders().into_iter();
        orders.filter(|it| matches!(it, Command::AskSpace)).count()
    };
    assert_eq!(asks(&mut desk), 1);
    assert!(desk.see("taken").is_none(), "it is not known yet");
    let space = |taken, limit| {
        Update::Space(Space {
            taken,
            limit,
            automatic: Automatic::Nothing,
            washes: true,
            album: AlbumSpace::default(),
        })
    };
    desk.hear(space(GB * 3 / 2, 10 * GB));
    assert_eq!(desk.label("taken").unwrap(), "Сейчас занято 1,5 ГБ.");
    let given = |desk: &mut Desk| {
        let orders = desk.orders().into_iter();
        let given = orders.filter_map(|order| match order {
            Command::GiveSpace(bytes) => Some(bytes / GB),
            _ => None,
        });
        given.collect::<Vec<_>>()
    };
    desk.click(("space", 2usize));
    assert!(given(&mut desk).is_empty(), "it is ten already");
    desk.click(("space", 3usize));
    assert_eq!(given(&mut desk), [25]);
    // Somebody has chosen it in another way.
    desk.hear(space(0, 7 * GB));
    desk.click(("space", 2usize));
    assert_eq!(given(&mut desk), [10]);
}

#[gpui_kit::test]
fn files_come_by_themselves_only_if_told_to(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.open_tab(tab::SPACE);
    let space = |automatic| {
        Update::Space(Space {
            taken: 0,
            limit: 10 << 30,
            automatic,
            washes: true,
            album: AlbumSpace::default(),
        })
    };
    desk.hear(space(Automatic::Nothing));
    assert_eq!(desk.is_chosen(("automatic", 0usize)), Some(true));
    desk.orders();
    desk.click(("automatic", 1usize));
    let mut orders = desk.orders().into_iter();
    let told = orders.any(|it| matches!(it, Command::LoadByItself(Automatic::Pictures)));
    assert!(told);
    desk.hear(space(Automatic::Small));
    desk.settle();
    assert_eq!(desk.is_chosen(("automatic", 2usize)), Some(true));
}

#[gpui_kit::test]
fn log_is_saved(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.open_tab(tab::ABOUT);
    desk.orders();
    desk.click("save-log");
    let saved = |desk: &mut Desk| {
        let mut orders = desk.orders().into_iter();
        orders.any(|order| matches!(order, Command::SaveDiary))
    };
    assert!(saved(&mut desk));
}

#[gpui_kit::test]
fn autostart_is_a_switch(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.open_tab(tab::ABOUT);
    assert!(
        desk.see("autostart").is_none(),
        "it is not known to be possible"
    );
    for on in [true, false] {
        desk.hear(Update::Autostart(on));
        assert_eq!(desk.see("autostart").unwrap().checked(), Some(on));
        desk.orders();
        desk.click("autostart");
        assert!(matches!(desk.orders()[..], [Command::Autostart(new)] if new != on));
    }
}

const GB: u64 = 1 << 30;

fn space_with(album: AlbumSpace) -> Update {
    Update::Space(Space {
        taken: GB,
        limit: 10 * GB,
        automatic: Automatic::Nothing,
        washes: true,
        album,
    })
}

#[gpui_kit::test]
fn size_of_the_album_is_apart(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.open_tab(tab::SPACE);
    let size = AlbumSpace {
        taken: 3 * GB,
        coming: 12,
        is_tight: false,
        originals: true,
    };
    desk.hear(space_with(size));
    assert!(desk.see("album-taken").is_none(), "there is no album yet");
    desk.hear(Update::Album(Some(album::album(vec![], vec![]).into())));
    assert_eq!(desk.label("taken").unwrap(), "Сейчас занято 1 ГБ.");
    let told = desk.label("album-taken").unwrap();
    assert_eq!(told, "Сейчас занято 3 ГБ, ещё в пути 12 снимков.");
    desk.orders();
    desk.click(("originals", 1usize));
    let small = |order: &Command| matches!(order, Command::KeepOriginals(false));
    assert!(desk.orders().iter().any(small));
    let album = AlbumSpace {
        coming: 0,
        originals: false,
        ..size
    };
    desk.hear(space_with(album));
    assert_eq!(desk.label("album-taken").unwrap(), "Сейчас занято 3 ГБ.");
}

#[gpui_kit::test]
fn little_space_is_said(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.hear(Update::Album(Some(album::album(vec![], vec![]).into())));
    desk.open_tab(tab::SPACE);
    let size = AlbumSpace {
        originals: true,
        ..AlbumSpace::default()
    };
    desk.hear(space_with(size));
    assert!(desk.see("tight").is_none());
    let is_tight = true;
    desk.hear(space_with(AlbumSpace { is_tight, ..size }));
    assert!(desk.label("tight").unwrap().contains("5 ГБ"));
}

#[gpui_kit::test]
fn place_of_a_photo_is_taken_out_unless_told(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.open_tab(tab::SPACE);
    desk.hear(space_with(AlbumSpace::default()));
    desk.orders();
    desk.reach("washes");
    let leaves = |order: &Command| matches!(order, Command::Wash(false));
    assert!(desk.orders().iter().any(leaves));
}
