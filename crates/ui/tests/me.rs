//! The tab where a person chooses how friends see them.

mod common;

use std::time::Duration;

use aravan_protocol::Look;
use aravan_ui::link::{Avatar, Command, Group, Update};
use aravan_ui::look;
use aravan_ui::motion::Motion;
use common::{Desk, channel_id, group, open_group, tab};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    ElementId, ExternalPaths, FileDropEvent, InputEvent as _, ScrollDelta, ScrollEvent,
    TestAppContext, VisualTestContext, point, px,
};

/// The whole tab fits into a window of this size.
fn open_tab(cx: &mut TestAppContext) -> Desk<'_> {
    let mut desk = open_group(cx);
    desk.resize(1200., 1600.);
    desk.click("myself");
    desk.click_label("Как меня видят");
    desk.settle();
    assert_eq!(desk.is_chosen(nth("tab", tab::ME)), Some(true));
    desk.orders();
    desk
}

fn nth(kind: &'static str, number: usize) -> ElementId {
    (kind, number).into()
}

/// What the program was told to tell the friends.
fn worn(desk: &mut Desk) -> Vec<Look> {
    let orders = desk.orders().into_iter();
    let looks = orders.filter_map(|order| match order {
        Command::Wear(look) => Some(look),
        _ => None,
    });
    looks.collect()
}

/// When the bar has come up.
fn save(desk: &mut Desk) {
    desk.settle();
    desk.click("save");
}

/// Presses the button, and the group says the same a little later.
fn told(desk: &mut Desk) -> Look {
    save(desk);
    let worn = worn(desk);
    let [look] = &worn[..] else {
        panic!("once and not {worn:?}");
    };
    desk.hear(Update::Group(wearing(look.clone())));
    look.clone()
}

fn wearing(look: Look) -> Group {
    let mut group = group();
    group.people[0].look = Some(look);
    group
}

#[gpui_kit::test]
fn every_choice_is_seen_at_once(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    type Read = fn(&Look) -> u16;
    let settings: [(_, _, Read); 2] = [
        ("frame", 8, |look| look.frame),
        ("entrance", 6, |look| look.entrance),
    ];
    for (kind, count, read) in settings {
        assert_eq!(desk.is_chosen(nth(kind, 0)), Some(true), "{kind}");
        for number in (1..count).chain([0]) {
            desk.click(nth(kind, number));
            assert_eq!(desk.is_chosen(nth(kind, number)), Some(true));
            assert_eq!(usize::from(read(&told(&mut desk))), number, "{kind}");
        }
        assert!(desk.see(nth(kind, count)).is_none(), "{kind}");
    }
    let mut seen = vec![];
    for number in 0..8 {
        assert_eq!(desk.is_chosen(nth("pair", number)), Some(false));
        desk.click(nth("pair", number));
        assert_eq!(desk.is_chosen(nth("pair", number)), Some(true));
        seen.push(told(&mut desk).colours);
    }
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), 8);
    desk.click("shines");
    assert!(told(&mut desk).shines);
    desk.click("status-field");
    desk.write("ем плов");
    assert_eq!(desk.label("card-status").as_deref(), Some("ем плов"));
    let look = told(&mut desk);
    assert_eq!(look.status, "ем плов");
    assert!(look.shines, "the rest stays");
}

#[gpui_kit::test]
fn own_colour_is_chosen_by_hand(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    desk.click(nth("pair", 0));
    let before = told(&mut desk).colours;
    desk.click(nth("own-colour", 0));
    desk.settle();
    // The colours themselves have no names.
    let tab = desk.at(|window, _| window.find_by_label("Палитра").bounds());
    desk.click_at(tab.bottom_left() + point(px(12.), px(24.)), 1);
    let after = told(&mut desk).colours;
    assert_ne!(after[0], before[0]);
    assert_eq!(after[1], before[1]);
    assert_eq!(desk.is_chosen(nth("pair", 0)), Some(false));
}

fn value(desk: &mut Desk, field: &'static str) -> String {
    let field = desk.see(field).expect("no field");
    field.value().unwrap_or_default().to_string()
}

fn rename(desk: &mut Desk, name: &str) {
    desk.click("own-name");
    desk.press("secondary-a");
    match name {
        "" => desk.press("backspace"),
        _ => desk.write(name),
    }
}

fn chosen_frame(desk: &mut Desk) -> Option<usize> {
    (0..8).find(|n| desk.is_chosen(nth("frame", *n)) == Some(true))
}

/// The person changes everything about themselves, but does not save it.
fn try_everything(desk: &mut Desk) {
    rename(desk, "Аня Ива ");
    desk.click(nth("frame", 2));
    desk.click(nth("pair", 3));
    desk.click("status-field");
    desk.write("сплю");
}

/// Whatever is told to the friends stays in the history for ever.
#[gpui_kit::test]
fn nothing_is_told_until_saved(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    assert!(desk.see("save-bar").is_none());
    try_everything(&mut desk);
    desk.press("enter");
    desk.cx.executor().advance_clock(Duration::from_secs(60));
    desk.settle();
    assert_eq!(desk.orders().len(), 0);
    let bar = desk.label("save-bar");
    let all = "Не сохранено: имя, рамка, цвета, статус";
    assert_eq!(bar.as_deref(), Some(all));
}

#[gpui_kit::test]
fn everything_is_saved_once(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    try_everything(&mut desk);
    save(&mut desk);
    let orders = desk.orders();
    let [Command::SetName(name), Command::Wear(look)] = &orders[..] else {
        panic!("not one of each");
    };
    assert_eq!((&name[..], &look.status[..]), ("Аня Ива", "сплю"));
    assert_eq!(look.frame, 2);
    assert!(desk.see("save-bar").is_none());
    // The group has not said the same yet, but it is already so.
    assert_eq!(desk.label("card-name").as_deref(), Some("Аня Ива"));
    assert_eq!(value(&mut desk, "own-name"), "Аня Ива");
    assert_eq!(desk.label("status").as_deref(), Some("сплю"));
    assert_eq!(chosen_frame(&mut desk), Some(2));

    // It says so one by one.
    desk.hear(Update::Group(called("Аня Ива")));
    assert_eq!(desk.label("status").as_deref(), Some("сплю"));
    let mut whole = wearing(look.clone());
    whole.people[0].name = name.clone();
    desk.hear(Update::Group(whole));
    assert_eq!(desk.label("status").as_deref(), Some("сплю"));
    assert!(desk.see("save-bar").is_none());
    desk.wait(5000);
    assert_eq!(desk.orders().len(), 0);
}

#[gpui_kit::test]
fn what_was_tried_can_be_taken_back(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    try_everything(&mut desk);
    assert_eq!(desk.label("card-name").as_deref(), Some("Аня Ива"));
    assert_eq!(desk.label("card-status").as_deref(), Some("сплю"));
    desk.settle();
    desk.click("take-back");
    assert!(desk.see("save-bar").is_none());
    assert_eq!(desk.label("card-name").as_deref(), Some("Аня"));
    assert_eq!(desk.label("card-status").as_deref(), Some(""));
    assert_eq!(value(&mut desk, "own-name"), "Аня");
    assert_eq!(value(&mut desk, "status-field"), "");
    assert_eq!(chosen_frame(&mut desk), Some(0));
    assert_eq!(desk.is_chosen(nth("pair", 3)), Some(false));
    assert_eq!(desk.orders().len(), 0);
}

#[gpui_kit::test]
fn the_same_as_before_is_not_a_change(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    desk.click("shines");
    assert!(desk.see("save-bar").is_some());
    desk.click("shines");
    assert!(desk.see("save-bar").is_none());
    desk.click("status-field");
    desk.write("  ");
    desk.click("own-name");
    desk.press("end");
    desk.write(" ");
    assert!(desk.see("save-bar").is_none());
    assert_eq!(value(&mut desk, "own-name"), "Аня ", "one may go on");
}

/// The friends see the old one, so the lists show it too.
#[gpui_kit::test]
fn until_saved_it_is_only_on_the_card(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    try_everything(&mut desk);
    assert!(desk.label("myself").unwrap().ends_with("Аня"));
    assert!(desk.see("status").is_none());
    save(&mut desk);
    assert!(desk.label("myself").unwrap().ends_with("Аня Ива"));
    assert_eq!(desk.label("status").as_deref(), Some("сплю"));
}

#[gpui_kit::test]
fn leaving_asks(cx: &mut TestAppContext) {
    let ways: [fn(&mut Desk); 5] = [
        |desk| desk.click(nth("tab", tab::LOOK)),
        |desk| desk.press("escape"),
        |desk| desk.click("close-options"),
        |desk| desk.click("settings"),
        |desk| desk.hear(Update::Show(channel_id(2))),
    ];
    let mut desk = open_tab(cx);
    for (number, leave) in ways.into_iter().enumerate() {
        desk.click(nth("frame", 2));
        leave(&mut desk);
        desk.settle();
        assert!(desk.see("me-tab").is_some(), "{number}: it has to wait");
        assert!(desk.see("stay").is_some(), "{number}: it has to ask");
        desk.click("stay");
        desk.settle();
        assert_eq!(chosen_frame(&mut desk), Some(2), "{number}");
        assert!(desk.see("stay").is_none());

        leave(&mut desk);
        desk.settle();
        desk.click("leave-unsaved");
        desk.settle();
        assert!(desk.see("me-tab").is_none(), "{number}");
        assert_eq!(worn(&mut desk), [], "{number}");

        desk.open_tab(tab::ME);
        assert_eq!(chosen_frame(&mut desk), Some(0), "{number}: forgotten");
        assert!(desk.see("save-bar").is_none());
    }
    desk.click(nth("frame", 4));
    desk.click(nth("tab", tab::SOUND));
    desk.settle();
    desk.click("save-and-leave");
    desk.settle();
    assert!(desk.see("sound-tab").is_some());
    assert_eq!(worn(&mut desk)[0].frame, 4);

    // There is nothing to ask about any more.
    desk.click("settings");
    desk.settle();
    assert!(desk.see("options").is_none());
}

#[gpui_kit::test]
fn closed_window_keeps_the_profile_as_it_was(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    try_everything(&mut desk);
    desk.at(|window, _| window.remove_window());
    assert_eq!(desk.orders().len(), 0);
}

#[gpui_kit::test]
fn nobody_is_without_a_name(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    rename(&mut desk, "");
    desk.click(nth("frame", 1));
    let bar = desk.label("save-bar");
    let why = "Без имени друзья тебя не узнают";
    assert_eq!(bar.as_deref(), Some(why));
    save(&mut desk);
    assert_eq!(desk.orders().len(), 0);
    desk.press("escape");
    desk.settle();
    desk.click("save-and-leave");
    assert_eq!(desk.orders().len(), 0);
    desk.click("stay");
    desk.settle();
    rename(&mut desk, "Я");
    save(&mut desk);
    assert_eq!(desk.orders().len(), 2);
}

/// The first click has made the bar come up right under the mouse.
#[gpui_kit::test]
fn double_click_does_not_save(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    desk.click(nth("frame", 2));
    desk.settle();
    let save = desk.see("save").unwrap().bounds().center();
    desk.click_at(save, 2);
    assert_eq!(worn(&mut desk), []);
    desk.click_at(save, 1);
    assert_eq!(worn(&mut desk).len(), 1);
}

#[gpui_kit::test]
fn change_from_another_computer_is_seen(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    let other = |name: &str, frame, status: &str| {
        let look = Look {
            frame,
            status: status.into(),
            ..Default::default()
        };
        let mut group = wearing(look);
        group.people[0].name = name.into();
        Update::Group(group)
    };
    desk.hear(other("Анна", 6, "сплю"));
    assert_eq!(value(&mut desk, "own-name"), "Анна");
    assert_eq!(value(&mut desk, "status-field"), "сплю");
    assert_eq!(chosen_frame(&mut desk), Some(6));
    assert!(desk.see("save-bar").is_none());

    // What is being chosen here stays, and the rest comes from there.
    desk.click(nth("frame", 2));
    desk.hear(other("Анюта", 5, "ем"));
    assert_eq!(chosen_frame(&mut desk), Some(2));
    assert_eq!(value(&mut desk, "own-name"), "Анюта");
    assert_eq!(value(&mut desk, "status-field"), "ем");
    let bar = desk.label("save-bar");
    assert_eq!(bar.as_deref(), Some("Не сохранено: рамка"));
    desk.settle();
    desk.click("take-back");
    assert_eq!(chosen_frame(&mut desk), Some(5));
}

fn photo(folder: &std::path::Path) -> std::path::PathBuf {
    let photo = folder.join("я.png");
    image::RgbaImage::from_pixel(400, 300, image::Rgba([200, 10, 10, 255]))
        .save(&photo)
        .unwrap();
    photo
}

fn choose(desk: &mut Desk, file: std::path::PathBuf) {
    desk.click("choose-picture");
    desk.cx.simulate_path_prompt_response(|_| Some(vec![file]));
    desk.settle();
    if desk.see("crop").is_some() {
        desk.click("done");
        desk.settle();
    }
}

#[gpui_kit::test]
fn chosen_picture_becomes_the_avatar(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    let folder = tempfile::tempdir().unwrap();
    choose(&mut desk, photo(folder.path()));
    assert_eq!(desk.orders().len(), 0);
    let bar = desk.label("save-bar");
    assert_eq!(bar.as_deref(), Some("Не сохранено: фотография"));
    save(&mut desk);
    let orders = desk.orders();
    let [Command::Avatar(Some(picture))] = &orders[..] else {
        panic!("not a picture");
    };
    let picture = image::load_from_memory(picture).unwrap();
    assert_eq!((picture.width(), picture.height()), (256, 256));
    assert!(desk.see("save-bar").is_none());

    let film = folder.path().join("film.png");
    std::fs::write(&film, b"not a picture").unwrap();
    choose(&mut desk, film);
    assert!(desk.see("save-bar").is_none());
    assert_eq!(notices(&mut desk), 1, "it is explained");
}

/// They go away in a few seconds.
fn notices(desk: &mut Desk) -> usize {
    use gpui_kit::component::WindowExt as _;
    desk.at(|window, cx| window.notifications(cx).len())
}

#[gpui_kit::test]
fn picture_can_be_given_up(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    assert!(desk.see("no-picture").is_none());
    // Before it is saved it goes away without a trace.
    let folder = tempfile::tempdir().unwrap();
    choose(&mut desk, photo(folder.path()));
    desk.click("no-picture");
    assert!(desk.see("save-bar").is_none());

    let mut with_avatar: Group = group();
    // A friend may send anything instead of a picture.
    for person in &mut with_avatar.people {
        person.avatar = Some(Avatar {
            hash: aravan_protocol::BlobHash([9; 32]),
            data: (*b"garbage").into(),
        });
    }
    desk.hear(Update::Group(with_avatar));
    desk.click("no-picture");
    assert!(desk.see("no-picture").is_none());
    assert_eq!(desk.orders().len(), 0);
    save(&mut desk);
    assert!(matches!(desk.orders()[..], [Command::Avatar(None)]));
    assert!(desk.see("no-picture").is_none());
}

#[gpui_kit::test]
fn picture_dropped_on_the_name_is_tried_on(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let folder = tempfile::tempdir().unwrap();
    let file = photo(folder.path());
    let position = desk.see("myself").unwrap().bounds().center();
    let paths = ExternalPaths([file].into_iter().collect());
    let mut window = VisualTestContext::from_window(desk.window, desk.cx);
    window.simulate_event(FileDropEvent::Entered { position, paths });
    window.simulate_event(FileDropEvent::Submit { position });
    desk.settle();
    assert!(desk.see("me-tab").is_some());
    desk.click("done");
    desk.settle();
    let bar = desk.label("save-bar");
    assert_eq!(bar.as_deref(), Some("Не сохранено: фотография"));
    let mut orders = desk.orders().into_iter();
    assert!(!orders.any(|order| matches!(order, Command::Avatar(_))));
}

#[gpui_kit::test]
fn status_is_forty_signs_long(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    desk.click("status-field");
    desk.write(&"ж".repeat(39));
    for letter in ["ы", "ъ", "э"] {
        desk.write(letter);
    }
    let whole = "ж".repeat(39) + "ы";
    assert_eq!(desk.label("card-status"), Some(whole.clone()));
    assert_eq!(told(&mut desk).status, whole);
    // The same with everything at once.
    desk.press("secondary-a");
    desk.write(&"😀".repeat(70));
    assert_eq!(told(&mut desk).status, "😀".repeat(40));
}

#[gpui_kit::test]
fn entrance_can_be_tried(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    desk.wait(1000);
    assert_eq!(desk.wait(500), 0, "it does not play by itself");
    for _ in 0..2 {
        desk.click(nth("entrance", 2));
        desk.wait(500);
        assert!(desk.wait(500) > 0);
        desk.wait(2500);
        assert_eq!(desk.wait(500), 0, "it ends");
    }
    let about = desk.label("about-entrance");
    desk.at(|_, cx| look::change(cx, |taste| taste.motion = Motion::Calm));
    desk.click(nth("entrance", 3));
    desk.wait(100);
    assert_eq!(desk.wait(500), 0);
    assert_ne!(desk.label("about-entrance"), about, "it says why");
}

#[gpui_kit::test]
fn small_window_goes_up_to_the_card(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    desk.resize(1200., 700.);
    let top = |desk: &mut Desk| desk.see("card").map(|card| f32::from(card.bounds().top()));
    let before = top(&mut desk).expect("the card is not there");
    let wheel = |desk: &mut Desk| {
        desk.at(|window, cx| {
            let position = window.find("me-tab").bounds().center();
            let delta = ScrollDelta::Pixels(point(px(0.), px(-900.)));
            let wheel = ScrollEvent {
                position,
                delta,
                ..Default::default()
            };
            window.dispatch_event(wheel.to_platform_input(), cx);
        });
    };
    let scroll = |desk: &mut Desk| {
        desk.click(nth("tab", tab::ME));
        wheel(desk);
        desk.settle();
    };
    scroll(&mut desk);
    assert!(top(&mut desk).is_none_or(|top| top < before - 100.));
    desk.click(nth("entrance", 1));
    desk.wait(600);
    assert_eq!(top(&mut desk), Some(before));

    // Right after that one may go down to the next one.
    desk.click(nth("tab", tab::ME));
    desk.settle();
    scroll(&mut desk);
    desk.click(nth("entrance", 2));
    desk.wait(400);
    wheel(&mut desk);
    desk.wait(100);
    assert!(top(&mut desk).is_none_or(|top| top < before - 100.));
}

#[gpui_kit::test]
fn tab_works_from_the_keyboard(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    let mut stops = vec![];
    for _ in 0..40 {
        desk.press("tab");
        let focused = desk.at(|window, _| {
            let elements = window.elements();
            let focused = elements
                .iter()
                .filter(|element| element.focused() == Some(true));
            let focused = focused.max_by_key(|element| element.path().len());
            focused.map(|element| format!("{:?}", element.path()))
        });
        stops.extend(focused);
    }
    for stop in ["frame", "pair", "shines", "status-field", "entrance"] {
        assert!(
            stops.iter().any(|path| path.contains(stop)),
            "{stop}: {stops:#?}"
        );
    }
    desk.click(nth("frame", 1));
    desk.press("right");
    assert_eq!(desk.is_chosen(nth("frame", 2)), Some(true));
}

/// The core may say no: the person is suspended, or the disk is full.
#[gpui_kit::test]
fn what_was_refused_is_still_not_saved(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    let folder = tempfile::tempdir().unwrap();
    rename(&mut desk, "Анна");
    desk.click(nth("frame", 3));
    choose(&mut desk, photo(folder.path()));
    save(&mut desk);
    assert_eq!(desk.orders().len(), 3);
    assert!(desk.see("save-bar").is_none());

    // The name has gone, and the rest has not.
    let refused = || Update::ProfileFailed("Диск полон.".into());
    assert!(desk.updates.send(refused()).is_ok());
    desk.hear(refused());
    assert_eq!(notices(&mut desk), 1, "it is explained once");
    desk.hear(Update::Group(called("Анна")));
    let bar = desk.label("save-bar");
    let left = "Не сохранено: фотография, рамка";
    assert_eq!(bar.as_deref(), Some(left));
    assert_eq!(value(&mut desk, "own-name"), "Анна");
    save(&mut desk);
    let orders = desk.orders();
    assert!(matches!(
        orders[..],
        [Command::Wear(_), Command::Avatar(Some(_))]
    ));
}

#[gpui_kit::test]
fn refusal_does_not_spoil_what_is_chosen_next(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    rename(&mut desk, "Анна");
    save(&mut desk);
    desk.click(nth("frame", 3));
    rename(&mut desk, "Анюта");
    desk.hear(Update::ProfileFailed("диск полон".into()));
    desk.settle();
    assert_eq!(value(&mut desk, "own-name"), "Анюта");
    let bar = desk.label("save-bar");
    assert_eq!(bar.as_deref(), Some("Не сохранено: имя, рамка"));
    desk.click("take-back");
    assert_eq!(value(&mut desk, "own-name"), "Аня");
}

/// It takes a second or two.
#[gpui_kit::test]
fn photo_that_is_being_prepared_is_asked_about(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    let folder = tempfile::tempdir().unwrap();
    let file = photo(folder.path());
    desk.click("choose-picture");
    desk.cx.simulate_path_prompt_response(|_| Some(vec![file]));
    let mut bar = None;
    while bar.is_none() {
        desk.cx.executor().tick();
        bar = desk.meanwhile(|window, _| {
            let bar = window.try_find("save-bar")?;
            Some(bar.label()?.to_string())
        });
    }
    assert_eq!(bar.as_deref(), Some("Фотография ещё готовится"));
    desk.meanwhile(|window, cx| window.press("escape", cx));
    desk.settle();
    assert!(desk.see("options").is_some(), "the person has to decide");
    // It is ready by now.
    desk.click("done");
    desk.settle();
    desk.click("save-and-leave");
    let mut orders = desk.orders().into_iter();
    assert!(orders.any(|order| matches!(order, Command::Avatar(Some(_)))));
    assert!(desk.see("options").is_none());
}

/// Somebody deletes the channel that is open behind the settings.
#[gpui_kit::test]
fn field_behind_the_settings_does_not_take_the_keys(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.write("привет");
    desk.press("enter");
    let draft = desk.orders().into_iter().find_map(|order| match order {
        Command::Send { draft, .. } => Some(draft),
        _ => None,
    });
    desk.open_tab(tab::ME);
    desk.click("status-field");
    desk.write("ем ");
    let text = "диск полон".to_string();
    desk.hear(Update::Failed { draft, text });
    assert_eq!(notices(&mut desk), 1, "the message waits for the person");
    desk.write("плов ");
    let mut less = group();
    less.channels.remove(0);
    desk.hear(Update::Group(less));
    desk.write("и сыт");
    let status = desk.label("card-status");
    assert_eq!(status.as_deref(), Some("ем плов и сыт"));
}

#[gpui_kit::test]
fn settings_close_when_the_channel_behind_them_is_gone(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.open_tab(tab::SOUND);
    let mut less = group();
    less.channels.remove(0);
    desk.hear(Update::Group(less));
    desk.press("escape");
    desk.settle();
    assert!(desk.see("options").is_none());
    desk.write("привет");
    assert_eq!(desk.field(), "привет");
}

fn called(name: &str) -> Group {
    let mut group = group();
    group.people[0].name = name.into();
    group
}
