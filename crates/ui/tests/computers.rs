//! The tab with the person's own computers.

mod common;

use aravan_protocol::DeviceId;
use aravan_ui::link::{Command, Deed, Group, Question, Update};
use common::{
    Desk, FIRE, ME, NOON, computer, device, id, led_by_me, open, open_rooms, seat, tab, voice,
};
use gpui_kit::TestAppContext;

const MAC: u8 = 21;
const OLD: u8 = 22;
const STRANGE: u8 = 23;

fn row(n: u8) -> gpui_kit::ElementId {
    id("computer", device(n).0)
}

fn cut_off(n: u8) -> gpui_kit::ElementId {
    id("cut-off-computer", device(n).0)
}

fn with_computers() -> Group {
    let mut group = led_by_me();
    let mut mac = computer(MAC, "Mac");
    mac.is_online = true;
    let mut strange = computer(STRANGE, "");
    (strange.name, strange.added_ms) = (None, u64::MAX);
    group
        .computers
        .extend([mac, computer(OLD, "Windows"), strange]);
    group
}

fn open_tab(cx: &mut TestAppContext) -> Desk<'_> {
    let mut desk = open(cx);
    desk.resize(1300., 1200.);
    desk.hear(Update::Group(with_computers()));
    desk.page(1, vec![], true);
    desk.open_tab(tab::COMPUTERS);
    desk.orders();
    desk
}

#[gpui_kit::test]
fn computers_say_what_they_are(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    assert_eq!(desk.label("tab-title").unwrap(), "Мои компьютеры");
    let mut told = |n, words: &[&str]| {
        let label = desk.label(row(n)).unwrap();
        for word in words {
            assert!(label.contains(word), "{word}: {label}");
        }
    };
    told(ME, &["Этот компьютер", "Windows", "добавлен 25 декабря"]);
    told(MAC, &["Mac", ", в сети", "добавлен 25 декабря"]);
    told(OLD, &["Windows", "не в сети"]);
    // It has not said a word yet, and its clock is wrong.
    told(STRANGE, &["Компьютер без имени"]);
    let mut group = with_computers();
    group.computers[1].is_online = false;
    group.computers.pop();
    desk.hear(Update::Group(group));
    assert!(desk.label(row(MAC)).unwrap().contains("не в сети"));
    assert!(desk.see(row(STRANGE)).is_none());
}

fn sworn(desk: &mut Desk) -> Option<DeviceId> {
    desk.write("слово раз слово два");
    desk.click("swear");
    let sworn = desk.orders().into_iter().find_map(|order| match order {
        Command::Swear {
            deed: Deed::CutOff(computer),
            ..
        } => Some(computer),
        _ => None,
    });
    desk.hear(Update::Sworn { trouble: None });
    desk.settle();
    sworn
}

#[gpui_kit::test]
fn another_is_cut_off_with_the_words(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    desk.click(cut_off(MAC));
    assert!(desk.sees_label("Отключить «Mac»?"));
    assert!(sworn(&mut desk) == Some(device(MAC)));
    assert!(desk.see(cut_off(ME)).is_none(), "it is among the farewells");
    desk.click("cut-off");
    assert!(sworn(&mut desk) == Some(device(ME)));
}

/// It would only be refused.
#[gpui_kit::test]
fn whoever_is_out_of_the_group_cuts_nothing_off(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    let mut group = with_computers();
    group.standing = aravan_ui::link::Standing::Out;
    desk.hear(Update::Group(group));
    assert!(desk.see(row(MAC)).is_some());
    for button in [cut_off(MAC), "copy-device-link".into(), "leave".into()] {
        assert!(desk.see(button).is_none());
    }
}

fn copied(desk: &mut Desk) -> Option<String> {
    let copied = desk.cx.read_from_clipboard()?;
    copied.text()
}

#[gpui_kit::test]
fn link_for_another_computer_is_copied(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    let told = |question, link: &str| Update::Secret(question, link.into());
    desk.hear(told(Question::DeviceLink, "aravan://device/nobody-asked"));
    assert_eq!(copied(&mut desk), None);
    desk.click("copy-device-link");
    desk.click("copy-device-link");
    let orders = desk.orders();
    assert!(matches!(orders[..], [Command::Ask(Question::DeviceLink)]));
    desk.hear(told(Question::Invite, "aravan://join/abc"));
    assert_eq!(copied(&mut desk), None);
    desk.hear(told(Question::DeviceLink, "aravan://device/abc"));
    assert_eq!(copied(&mut desk).as_deref(), Some("aravan://device/abc"));
    assert_eq!(desk.label("copy-device-link").unwrap(), "Скопировано");

    // One more try if there was no answer.
    desk.click("copy-device-link");
    let text = "Не вышло.".into();
    desk.hear(Update::Failed { draft: None, text });
    desk.orders();
    desk.click("copy-device-link");
    assert_eq!(desk.orders().len(), 1);
}

#[gpui_kit::test]
fn menu_of_the_person_leads_to_the_computers(cx: &mut TestAppContext) {
    let mut desk = open(cx);
    desk.hear(Update::Group(with_computers()));
    desk.click("myself");
    desk.settle();
    desk.click_label("Войти на другом компьютере");
    desk.settle();
    assert_eq!(desk.label("tab-title").unwrap(), "Мои компьютеры");
}

#[gpui_kit::test]
fn taken_over_room_says_so(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    desk.hear(Update::Voice(voice(vec![seat(FIRE, ME)])));
    desk.hear(Update::RoomTakenOver);
    assert_eq!(common::notices(&mut desk), 1);
}

#[gpui_kit::test]
fn everything_fits_a_small_window(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    let mut group = with_computers();
    group.computers[1].name = Some("Щ".repeat(64));
    group.computers[0].added_ms = NOON;
    desk.resize(720., 480.);
    desk.hear(Update::Group(group));
    let sheet = desk.see("options").unwrap().bounds();
    for part in [row(MAC), cut_off(MAC), "copy-device-link".into()] {
        let bounds = desk.see(part).unwrap().bounds();
        assert!(bounds.right() <= sheet.right() && bounds.left() >= sheet.left());
    }
}
