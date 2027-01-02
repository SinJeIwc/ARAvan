//! How voices are taken and played, and the key to talk.

mod common;

use aravan_ui::link::{Command, Devices, Sound, SoundChange, TalkKey, Trial, Update};
use common::{BORYA, Desk, FIRE, ME, open_rooms, seat, tab, voice};
use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{
    InputEvent as _, KeyDownEvent, KeyUpEvent, Keystroke, MouseButton, MouseDownEvent,
    MouseUpEvent, TestAppContext, VisualTestContext, point, px,
};

fn usual() -> Sound {
    Sound {
        echo: true,
        noise: true,
        strong: false,
        gain: false,
        music: false,
        hold_to_talk: false,
        volume: 100,
        threshold: 0,
        microphone: None,
        speakers: None,
        fps: 60,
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

/// With the tab open.
fn open_sound<'a>(cx: &'a mut TestAppContext, sound: Sound, key: TalkKey) -> Desk<'a> {
    let mut desk = open_rooms(cx);
    desk.resize(1500., 1200.);
    desk.hear(told(sound, key));
    desk.open_tab(tab::SOUND);
    assert!(desk.see("sound-tab").is_some());
    let orders = desk.orders();
    let asked = orders.iter().any(|o| matches!(o, Command::AskDevices));
    assert!(asked, "a headset may have been put on just now");
    desk.hear(devices());
    desk
}

/// What the program was asked to change, one after another.
fn changes(desk: &mut Desk) -> Vec<SoundChange> {
    let orders = desk.orders().into_iter();
    let changes = orders.filter_map(|order| match order {
        Command::Sound(change) => Some(change),
        _ => None,
    });
    changes.collect()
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
    let airpods = || Some("AirPods".to_string());
    assert!(changes(&mut desk) == [SoundChange::Microphone(airpods())]);
    // It may take the headset a while, and the person sees what they chose.
    let label = desk.label("microphones");
    assert_eq!(label.as_deref(), Some("Микрофон: AirPods"));

    desk.click("speakers");
    desk.settle();
    desk.click_label("Колонки на столе");
    let speakers = SoundChange::Speakers(Some("Колонки на столе".into()));
    assert!(changes(&mut desk) == [speakers]);

    desk.click("microphones");
    desk.settle();
    desk.click_label("Как в системе");
    assert!(changes(&mut desk) == [SoundChange::Microphone(None)]);

    // It did not work out.
    let sound = Sound {
        microphone: airpods(),
        ..usual()
    };
    desk.hear(told(sound, TalkKey::Unset));
    let label = desk.label("microphones");
    assert_eq!(label.as_deref(), Some("Микрофон: AirPods"));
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

/// Pressing the noise deeper says nothing while the noise removal is off.
#[gpui_kit::test]
fn deeper_noise_removal_waits_for_the_noise_removal(cx: &mut TestAppContext) {
    let quiet = Sound {
        noise: false,
        ..usual()
    };
    let mut desk = open_sound(cx, quiet, TalkKey::Unset);
    assert!(is_off_limits(&mut desk, "Убирать шум сильнее"));
    desk.click_label("Убирать шум сильнее");
    assert!(changes(&mut desk).is_empty());

    desk.hear(told(usual(), TalkKey::Unset));
    assert!(!is_off_limits(&mut desk, "Убирать шум сильнее"));
    assert!(!is_on(&mut desk, "Убирать шум сильнее"));
    desk.click_label("Убирать шум сильнее");
    assert!(changes(&mut desk) == [SoundChange::Strong(true)]);
    assert!(is_on(&mut desk, "Убирать шум сильнее"));
}

#[gpui_kit::test]
fn clean_sound_turns_the_rest_off(cx: &mut TestAppContext) {
    let mut desk = open_sound(cx, usual(), TalkKey::Unset);
    assert!(is_on(&mut desk, "Убирать эхо") && is_on(&mut desk, "Убирать шум"));
    assert!(!is_on(&mut desk, "Тихий голос делать громче"));
    desk.click_label("Тихий голос делать громче");
    assert!(changes(&mut desk) == [SoundChange::Gain(true)]);
    assert!(is_on(&mut desk, "Тихий голос делать громче"));

    desk.click_label("Чистый звук");
    assert!(changes(&mut desk) == [SoundChange::Music(true)]);
    for label in [
        "Убирать эхо",
        "Убирать шум",
        "Убирать шум сильнее",
        "Тихий голос делать громче",
    ] {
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
    assert!(changes(&mut desk) == [SoundChange::HoldToTalk(true)]);
    let sound = Sound {
        hold_to_talk: true,
        ..usual()
    };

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
    desk.click("close-options");
    assert!(desk.see("sound-tab").is_none());
    let mut orders = desk.orders();
    orders.retain(|order| !matches!(order, Command::Look(_)));
    assert!(matches!(orders[..], [Command::ChooseKey(false)]));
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

fn level(desk: &mut Desk) -> f64 {
    let level = desk.see("level").expect("not drawn");
    level.numeric_value().expect("it is not a meter")
}

#[gpui_kit::test]
fn level_follows_the_microphone(cx: &mut TestAppContext) {
    let mut desk = open_sound(cx, usual(), TalkKey::Unset);
    assert_eq!(level(&mut desk), 0.);
    desk.hear(Update::Level(Some(0.8)));
    desk.wait(600);
    assert!(level(&mut desk) > 75.);

    // It is where it should be when the person comes again, and does not run
    // while nobody looks.
    desk.click("close-options");
    desk.hear(Update::Level(Some(0.3)));
    assert_eq!(desk.wait(600), 0);
    desk.open_tab(tab::SOUND);
    assert_eq!(level(&mut desk), 30.);
    desk.hear(Update::Level(None));
    desk.wait(1500);
    assert_eq!(level(&mut desk), 0.);
}

#[gpui_kit::test]
fn level_shows_what_friends_do_not_hear(cx: &mut TestAppContext) {
    let sound = Sound {
        threshold: 40,
        ..usual()
    };
    let mut desk = open_sound(cx, sound.clone(), TalkKey::Unset);
    let speak = |desk: &mut Desk, loud| {
        desk.hear(Update::Level(Some(loud)));
        desk.wait(1000);
        desk.label("level").expect("not drawn")
    };
    assert_eq!(speak(&mut desk, 0.3), "Громкость голоса, тише порога");
    assert_eq!(speak(&mut desk, 0.6), "Громкость голоса");
    let clean = Sound {
        music: true,
        ..sound
    };
    desk.hear(told(clean, TalkKey::Unset));
    assert_eq!(speak(&mut desk, 0.3), "Громкость голоса");
}

#[gpui_kit::test]
fn microphone_is_made_louder(cx: &mut TestAppContext) {
    let mut desk = open_sound(cx, usual(), TalkKey::Unset);
    let value = |desk: &mut Desk, label: &str| {
        desk.at(|window, _| window.find_by_label(label).numeric_value())
    };
    let volume = "Громкость микрофона";
    assert_eq!(value(&mut desk, volume), Some(100.));
    desk.click_label(volume);
    desk.press("end");
    desk.press("left");
    let last = changes(&mut desk).pop();
    assert!(last == Some(SoundChange::Volume(190)));
    desk.press("home");
    assert!(changes(&mut desk) == [SoundChange::Volume(10)]);

    desk.click_label("Порог");
    desk.press("home");
    desk.press("right");
    assert!(changes(&mut desk).pop() == Some(SoundChange::Threshold(5)));

    // It was changed in another program.
    let sound = Sound {
        volume: 150,
        threshold: 30,
        ..usual()
    };
    desk.hear(told(sound.clone(), TalkKey::Unset));
    assert_eq!(value(&mut desk, volume), Some(150.));
    assert_eq!(value(&mut desk, "Порог"), Some(30.));
    assert!(changes(&mut desk).is_empty(), "nobody has touched it");
    let clean = Sound {
        music: true,
        ..sound
    };
    desk.hear(told(clean, TalkKey::Unset));
    assert!(is_off_limits(&mut desk, "Порог"));
    assert!(!is_off_limits(&mut desk, volume));
}

/// What the button for the trial says and what it does.
fn try_it(desk: &mut Desk, trial: Trial) -> (String, Option<Command>) {
    desk.hear(Update::Trial(trial));
    let label = desk.label("trial").expect("not drawn");
    desk.orders();
    desk.click("trial");
    (label, desk.orders().pop())
}

#[gpui_kit::test]
fn person_listens_to_themselves(cx: &mut TestAppContext) {
    let mut desk = open_sound(cx, usual(), TalkKey::Unset);
    let (label, order) = try_it(&mut desk, Trial::Off);
    assert_eq!(label, "Проверить микрофон");
    assert!(matches!(order, Some(Command::BeginTrial)));
    let (label, order) = try_it(&mut desk, Trial::Waking);
    assert_eq!(label, "Включаю микрофон…");
    assert!(matches!(order, Some(Command::EndTrial)));
    let (label, order) = try_it(&mut desk, Trial::Speak(4));
    assert_eq!(label, "Говори, ещё 4 с");
    assert!(matches!(order, Some(Command::ListenToTrial)));
    let (label, order) = try_it(&mut desk, Trial::Listen);
    assert_eq!(label, "Так тебя слышат друзья");
    assert!(matches!(order, Some(Command::EndTrial)));
    let (label, order) = try_it(&mut desk, Trial::Unheard);
    assert_eq!(label, "Проверить микрофон");
    assert!(matches!(order, Some(Command::BeginTrial)));
    assert!(desk.see("unheard").is_some(), "and it says so");
}

/// Nobody leaves the microphone open by accident.
#[gpui_kit::test]
fn trial_ends_when_nobody_looks(cx: &mut TestAppContext) {
    let mut desk = open_sound(cx, usual(), TalkKey::Unset);
    let is_ended = |desk: &mut Desk, trial| {
        desk.open_tab(tab::SOUND);
        desk.hear(Update::Trial(trial));
        desk.orders();
        desk.click("close-options");
        let orders = desk.orders();
        orders.iter().any(|it| matches!(it, Command::EndTrial))
    };
    desk.click("close-options");
    assert!(is_ended(&mut desk, Trial::Waking));
    assert!(is_ended(&mut desk, Trial::Speak(3)));
    assert!(is_ended(&mut desk, Trial::Listen));
    assert!(
        is_ended(&mut desk, Trial::Unheard),
        "nobody needs it any more"
    );
    assert!(!is_ended(&mut desk, Trial::Off));
}

#[gpui_kit::test]
fn nobody_tries_a_microphone_that_is_busy(cx: &mut TestAppContext) {
    let mut desk = open_sound(cx, usual(), TalkKey::Unset);
    desk.hear(Update::Voice(voice(vec![seat(FIRE, BORYA)])));
    assert!(desk.see("trial").is_some());
    desk.hear(Update::Voice(voice(vec![seat(FIRE, ME)])));
    assert!(desk.see("trial").is_none());
    assert!(desk.see("level").is_some());
}

#[gpui_kit::test]
fn question_about_a_key_does_not_stay(cx: &mut TestAppContext) {
    let waiting = || {
        let sound = Sound {
            hold_to_talk: true,
            ..usual()
        };
        told(sound, TalkKey::Waiting)
    };
    let mut desk = open_sound(cx, usual(), TalkKey::Unset);
    desk.hear(waiting());
    desk.click_label("Всегда");
    let orders = desk.orders();
    let is_over = orders
        .iter()
        .any(|o| matches!(o, Command::ChooseKey(false)));
    assert!(is_over, "there is nothing to choose it for");

    desk.hear(waiting());
    desk.orders();
    VisualTestContext::from_window(desk.window, desk.cx).deactivate_window();
    let orders = desk.orders();
    let is_over = orders
        .iter()
        .any(|o| matches!(o, Command::ChooseKey(false)));
    assert!(is_over, "they may be writing a password in another window");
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
    reach_the_button(&mut desk);
    desk.press("space");
    assert_eq!(talks(&mut desk), [true, false]);

    space(&mut desk, true);
    assert_eq!(talks(&mut desk), [true]);
    desk.press("tab");
    desk.settle();
    assert_eq!(
        talks(&mut desk),
        [false],
        "another one hears of the key now"
    );
    space(&mut desk, false);
    assert!(talks(&mut desk).is_empty());
}

#[gpui_kit::test]
fn button_does_not_take_the_letters(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    desk.hear(Update::Voice(voice(vec![seat(FIRE, ME)])));
    desk.hear(holding());
    desk.write("Сейчас");
    hold(&mut desk);
    let_go(&mut desk);
    assert_eq!(talks(&mut desk), [true, false]);
    desk.write(" приду");
    assert_eq!(desk.field(), "Сейчас приду");
    assert!(talks(&mut desk).is_empty());
}

fn reach_the_button(desk: &mut Desk) {
    for _ in 0..60 {
        desk.press("tab");
        let button = desk.see("hold-to-talk").expect("not drawn");
        if button.focused() == Some(true) {
            desk.orders();
            return;
        }
    }
    panic!("the keyboard does not get there");
}

fn space(desk: &mut Desk, down: bool) {
    let keystroke = Keystroke::parse("space").unwrap();
    let event = match down {
        true => KeyDownEvent {
            keystroke,
            is_held: false,
            prefer_character_input: false,
        }
        .to_platform_input(),
        false => KeyUpEvent { keystroke }.to_platform_input(),
    };
    desk.at(|window, cx| window.dispatch_event(event, cx));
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

#[gpui_kit::test]
fn pictures_of_the_screen_are_chosen(cx: &mut TestAppContext) {
    let mut desk = open_sound(cx, usual(), TalkKey::Unset);
    desk.click_label("120 кадров");
    assert!(changes(&mut desk) == [SoundChange::Fps(120)]);
    desk.click_label("30 кадров");
    assert!(changes(&mut desk) == [SoundChange::Fps(30)]);
}
