//! How voices are taken and played, and the key to talk.

mod common;

use aravan_ui::link::{Command, Devices, Sound, TalkKey, Update};
use common::{BORYA, Desk, FIRE, GAMES, ME, device, open_rooms, seat, voice};
use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{
    InputEvent as _, MouseButton, MouseDownEvent, MouseUpEvent, TestAppContext, VisualTestContext,
    point, px,
};

fn usual() -> Sound {
    Sound {
        echo: true,
        noise: true,
        gain: false,
        music: false,
        hold_to_talk: false,
        microphone: None,
        speakers: None,
    }
}

fn told(chosen: Sound, key: TalkKey) -> Update {
    Update::Sound { chosen, key }
}

fn devices() -> Update {
    Update::Devices(Devices {
        microphones: vec!["Realtek".into(), "AirPods".into()],
        speakers: vec!["Колонки на столе".into()],
    })
}

/// With the panel open.
fn open_sound<'a>(cx: &'a mut TestAppContext, sound: Sound, key: TalkKey) -> Desk<'a> {
    let mut desk = open_rooms(cx);
    desk.resize(1500., 1200.);
    desk.hear(told(sound, key));
    desk.click("myself");
    desk.settle();
    desk.click_label("Звук");
    desk.settle();
    assert!(desk.see("sound-panel").is_some());
    let orders = desk.orders();
    let asked = orders.iter().any(|o| matches!(o, Command::AskDevices));
    assert!(asked, "a headset may have been put on just now");
    desk.hear(devices());
    desk
}

fn wanted(desk: &mut Desk) -> Option<Sound> {
    let orders = desk.orders().into_iter();
    let mut sounds = orders.filter_map(|order| match order {
        Command::Sound(sound) => Some(sound),
        _ => None,
    });
    sounds.next_back()
}

fn is_on(desk: &mut Desk, label: &str) -> bool {
    let found = desk.at(|window, _| window.find_by_label(label).checked());
    found.expect("it is not a switch")
}

fn is_off_limits(desk: &mut Desk, label: &str) -> bool {
    let found = desk.at(|window, _| window.find_by_label(label).disabled());
    found.unwrap_or(false)
}

#[gpui_kit::test]
fn microphone_is_chosen(cx: &mut TestAppContext) {
    let mut desk = open_sound(cx, usual(), TalkKey::Unset);
    let label = desk.label("microphones");
    assert_eq!(label.as_deref(), Some("Микрофон: как в системе"));
    desk.click("microphones");
    desk.settle();
    desk.click_label("AirPods");
    let sound = wanted(&mut desk).expect("nobody has told the program");
    assert_eq!(sound.microphone.as_deref(), Some("AirPods"));
    assert!(sound.speakers.is_none() && sound.echo && !sound.gain);

    desk.hear(told(sound, TalkKey::Unset));
    let label = desk.label("microphones");
    assert_eq!(label.as_deref(), Some("Микрофон: AirPods"));
    desk.click("speakers");
    desk.settle();
    desk.click_label("Колонки на столе");
    let sound = wanted(&mut desk).expect("nobody has told the program");
    assert_eq!(sound.speakers.as_deref(), Some("Колонки на столе"));
    assert_eq!(sound.microphone.as_deref(), Some("AirPods"));

    desk.hear(told(sound, TalkKey::Unset));
    desk.click("microphones");
    desk.settle();
    desk.click_label("Как в системе");
    assert!(wanted(&mut desk).is_some_and(|sound| sound.microphone.is_none()));
}

#[gpui_kit::test]
fn lost_microphone_is_named(cx: &mut TestAppContext) {
    let sound = Sound {
        microphone: Some("Старая гарнитура".into()),
        ..usual()
    };
    let mut desk = open_sound(cx, sound, TalkKey::Unset);
    let label = desk.label("microphones");
    let expected = "Микрофон: Старая гарнитура, не подключён";
    assert_eq!(label.as_deref(), Some(expected));
    let label = desk.label("speakers");
    assert_eq!(label.as_deref(), Some("Колонки: как в системе"));
}

#[gpui_kit::test]
fn clean_sound_turns_the_rest_off(cx: &mut TestAppContext) {
    let mut desk = open_sound(cx, usual(), TalkKey::Unset);
    assert!(is_on(&mut desk, "Убирать эхо") && is_on(&mut desk, "Убирать шум"));
    assert!(!is_on(&mut desk, "Тихий голос делать громче"));
    desk.click_label("Тихий голос делать громче");
    let sound = wanted(&mut desk).expect("nobody has told the program");
    assert!(sound.gain && sound.echo && sound.noise && !sound.music);

    desk.click_label("Чистый звук");
    let sound = wanted(&mut desk).expect("nobody has told the program");
    assert!(sound.music && sound.echo, "the rest will come back with it");
    desk.hear(told(sound, TalkKey::Unset));
    for label in ["Убирать эхо", "Убирать шум", "Тихий голос делать громче"]
    {
        assert!(!is_on(&mut desk, label), "{label}");
        assert!(is_off_limits(&mut desk, label), "{label}");
    }
    assert!(is_on(&mut desk, "Чистый звук"));
}

#[gpui_kit::test]
fn key_is_asked_for_and_named(cx: &mut TestAppContext) {
    let mut desk = open_sound(cx, usual(), TalkKey::Unset);
    assert!(desk.see("talk-key").is_none(), "nobody holds anything");
    desk.click_label("Пока держу кнопку");
    let sound = wanted(&mut desk).expect("nobody has told the program");
    assert!(sound.hold_to_talk);

    desk.hear(told(sound.clone(), TalkKey::Unset));
    assert_eq!(desk.label("talk-key").as_deref(), Some("Выбрать кнопку"));
    desk.click("talk-key");
    assert!(matches!(desk.orders()[..], [Command::ChooseKey(true)]));
    desk.hear(told(sound.clone(), TalkKey::Waiting));
    assert_eq!(desk.label("talk-key").as_deref(), Some("Нажми её сейчас"));
    desk.hear(told(sound.clone(), TalkKey::Named("F8".into())));
    assert_eq!(desk.label("talk-key").as_deref(), Some("Кнопка: F8"));

    // Nobody is going to press it when they do not see the question any more.
    desk.hear(told(sound, TalkKey::Waiting));
    desk.click("close-sound");
    assert!(desk.see("sound-panel").is_none());
    assert!(matches!(desk.orders()[..], [Command::ChooseKey(false)]));
}

#[gpui_kit::test]
fn no_key_where_the_system_does_not_let(cx: &mut TestAppContext) {
    let sound = Sound {
        hold_to_talk: true,
        ..usual()
    };
    let mut desk = open_sound(cx, sound, TalkKey::Impossible);
    assert!(desk.see("talk-key").is_none());
    assert!(desk.see("no-talk-key").is_some(), "and it says why");
}

#[gpui_kit::test]
fn level_is_seen_only_in_a_room(cx: &mut TestAppContext) {
    let mut desk = open_sound(cx, usual(), TalkKey::Unset);
    assert!(desk.see("level").is_none());
    desk.hear(Update::Voice(voice(vec![seat(FIRE, ME)])));
    let before = desk.see("level").expect("not drawn");
    assert_eq!(before.numeric_value(), Some(0.));
    desk.hear(Update::Loud(vec![(device(ME), 0.8)]));
    desk.wait(600);
    let now = desk.see("level").expect("not drawn").numeric_value();
    assert!(now.is_some_and(|now| now > 60.), "{now:?}");

    // They hear themselves in another room than the one before their eyes.
    desk.click(common::id("room", [GAMES; 32]));
    desk.hear(Update::Loud(vec![(device(ME), 0.)]));
    desk.wait(1500);
    let now = desk.see("level").expect("not drawn").numeric_value();
    assert_eq!(now, Some(0.));
}

// ---------- the button in the room ----------

/// The mouse goes down on the button and up somewhere else.
fn hold(desk: &mut Desk) {
    let position = desk.see("hold-to-talk").expect("not drawn");
    let position = position.bounds().center();
    let press = MouseDownEvent {
        button: MouseButton::Left,
        position,
        modifiers: Default::default(),
        click_count: 1,
        first_mouse: false,
    };
    desk.at(|window, cx| window.dispatch_event(press.to_platform_input(), cx));
}

fn let_go(desk: &mut Desk) {
    let release = MouseUpEvent {
        button: MouseButton::Left,
        position: point(px(300.), px(300.)),
        modifiers: Default::default(),
        click_count: 1,
    };
    desk.at(|window, cx| window.dispatch_event(release.to_platform_input(), cx));
}

fn talks(desk: &mut Desk) -> Vec<bool> {
    let orders = desk.orders().into_iter();
    let talks = orders.filter_map(|order| match order {
        Command::Talk(talks) => Some(talks),
        _ => None,
    });
    talks.collect()
}

fn holding() -> Update {
    let sound = Sound {
        hold_to_talk: true,
        ..usual()
    };
    told(sound, TalkKey::Unset)
}

#[gpui_kit::test]
fn let_go_outside_of_the_button(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    desk.hear(Update::Voice(voice(vec![seat(FIRE, ME)])));
    assert!(desk.see("hold-to-talk").is_none(), "they are always heard");
    desk.hear(holding());
    let label = desk.label("hold-to-talk");
    assert_eq!(label.as_deref(), Some("Держи и говори"));

    for width in [1200., 900.] {
        desk.resize(width, 700.);
        hold(&mut desk);
        assert_eq!(talks(&mut desk), [true]);
        assert_eq!(desk.label("hold-to-talk").as_deref(), Some("Тебя слышно"));
        let_go(&mut desk);
        assert_eq!(talks(&mut desk), [false]);
    }
}

#[gpui_kit::test]
fn button_is_held_with_the_keyboard(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    desk.hear(Update::Voice(voice(vec![seat(FIRE, ME)])));
    desk.hear(holding());
    hold(&mut desk);
    let_go(&mut desk);
    assert_eq!(talks(&mut desk), [true, false]);
    desk.press("space");
    assert_eq!(talks(&mut desk), [true, false]);
}

/// Whoever looks at something else does not know that they are heard.
#[gpui_kit::test]
fn nobody_is_heard_by_accident(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    let sits = || Update::Voice(voice(vec![seat(FIRE, ME), seat(FIRE, BORYA)]));
    desk.hear(sits());
    desk.hear(holding());
    hold(&mut desk);
    assert_eq!(talks(&mut desk), [true]);
    VisualTestContext::from_window(desk.window, desk.cx).deactivate_window();
    assert_eq!(talks(&mut desk), [false], "another window is in front");
    desk.at(|window, _| window.activate_window());
    let_go(&mut desk);
    assert!(talks(&mut desk).is_empty());

    hold(&mut desk);
    desk.hear(told(usual(), TalkKey::Unset));
    assert_eq!(talks(&mut desk), [true, false], "the button is gone");
    let_go(&mut desk);

    desk.hear(holding());
    hold(&mut desk);
    desk.hear(Update::Voice(voice(vec![seat(FIRE, BORYA)])));
    assert_eq!(talks(&mut desk), [true, false], "they have left the room");
}
