//! The panel where a person makes the window their own.

mod common;

use aravan_ui::link::Command;
use aravan_ui::look::{self, GLASS, RADIUS, Sheet, TEXT, Talk, Taste};
use aravan_ui::motion::Motion;
use aravan_ui::scene::{Hour, Place, Weather};
use common::{Desk, open_group};
use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{ElementId, TestAppContext, px};

/// All settings fit into a window of this size.
fn open_panel(cx: &mut TestAppContext) -> Desk<'_> {
    let mut desk = open_group(cx);
    desk.resize(1200., 1600.);
    desk.click("tune");
    desk
}

fn taste(desk: &mut Desk) -> Taste {
    desk.at(|_, cx| look::taste(cx).clone())
}

fn kept(desk: &mut Desk) -> Option<Taste> {
    let orders = desk.orders().into_iter();
    let mut tastes = orders.filter_map(|order| match order {
        Command::Taste(taste) => Some(taste),
        _ => None,
    });
    tastes.next_back()
}

fn nth(kind: &'static str, number: usize) -> ElementId {
    (kind, number).into()
}

#[gpui_kit::test]
fn every_setting_changes_the_window_at_once(cx: &mut TestAppContext) {
    let mut desk = open_panel(cx);
    type Read = fn(&Taste) -> String;
    let settings: [(&'static str, Vec<String>, Read); 7] = [
        (
            "place",
            [None]
                .into_iter()
                .chain(Place::ALL.map(Some))
                .map(debug)
                .collect(),
            |taste| debug(taste.place),
        ),
        (
            "hour",
            [None]
                .into_iter()
                .chain(Hour::ALL.map(Some))
                .map(debug)
                .collect(),
            |taste| debug(taste.hour),
        ),
        (
            "weather",
            [None]
                .into_iter()
                .chain(Weather::ALL.map(Some))
                .map(debug)
                .collect(),
            |taste| debug(taste.weather),
        ),
        (
            "sheet",
            [Sheet::Dark, Sheet::Light, Sheet::System]
                .map(debug)
                .to_vec(),
            |taste| debug(taste.sheet),
        ),
        (
            "paint",
            [None]
                .into_iter()
                .chain(look::PAINTS.map(Some))
                .map(debug)
                .collect(),
            |taste| debug(taste.accent),
        ),
        (
            "talk",
            [Talk::Roomy, Talk::Dense, Talk::Bubbles]
                .map(debug)
                .to_vec(),
            |taste| debug(taste.talk),
        ),
        (
            "motion",
            [Motion::All, Motion::Calm, Motion::Still]
                .map(debug)
                .to_vec(),
            |taste| debug(taste.motion),
        ),
    ];
    for (kind, values, read) in settings {
        if kind == "motion" {
            desk.click(nth("tab", 1));
        }
        assert_eq!(desk.is_chosen(nth(kind, 0)), Some(true), "{kind}");
        // The first one is chosen already, so it comes last.
        for (number, value) in values.iter().enumerate().cycle().skip(1).take(values.len()) {
            desk.click(nth(kind, number));
            assert_eq!(&read(&taste(&mut desk)), value, "{kind} {number}");
            assert_eq!(desk.is_chosen(nth(kind, number)), Some(true));
            let kept = kept(&mut desk).expect("nobody has told the program");
            assert_eq!(&read(&kept), value);
        }
        assert!(desk.see(nth(kind, values.len())).is_none(), "{kind}");
    }
    assert_eq!(taste(&mut desk), Taste::default());
}

fn debug(value: impl std::fmt::Debug) -> String {
    format!("{value:?}")
}

#[gpui_kit::test]
fn sliders_follow_the_keys(cx: &mut TestAppContext) {
    let mut desk = open_panel(cx);
    type Read = fn(&Taste) -> u8;
    let sliders: [(&str, _, Read); 3] = [
        ("Плотность", GLASS, |taste| taste.glass),
        ("Скругление", RADIUS, |taste| taste.radius),
        ("Размер текста", TEXT, |taste| taste.text),
    ];
    for (label, range, read) in sliders {
        desk.click_label(label);
        desk.press("home");
        assert_eq!(read(&taste(&mut desk)), *range.start(), "{label}");
        desk.press("right");
        assert_eq!(read(&taste(&mut desk)), range.start() + 1, "{label}");
        desk.press("end");
        assert_eq!(read(&taste(&mut desk)), *range.end(), "{label}");
        assert_eq!(kept(&mut desk), Some(taste(&mut desk)));
    }
}

#[gpui_kit::test]
fn panel_closes_with_escape(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    assert!(desk.see("tune-panel").is_none());
    desk.click("tune");
    assert!(desk.see("tune-panel").is_some());
    desk.press("escape");
    assert!(desk.see("tune-panel").is_none());
    // And one can go on writing at once.
    desk.write("привет");
    assert_eq!(desk.field(), "привет");

    desk.click("tune");
    desk.click_label("Сообщение");
    desk.press("escape");
    assert!(desk.see("tune-panel").is_none(), "from the field too");
    for close in ["tune", "close-tune"] {
        desk.click("tune");
        assert!(desk.see("tune-panel").is_some());
        desk.click(close);
        assert!(desk.see("tune-panel").is_none(), "{close}");
    }
}

#[gpui_kit::test]
fn panel_works_from_the_keyboard(cx: &mut TestAppContext) {
    let mut desk = open_panel(cx);
    let mut stops = vec![];
    for _ in 0..40 {
        desk.press("tab");
        let focused = desk.at(|window, _| {
            let elements = window.elements();
            let focused = elements
                .iter()
                .filter(|element| element.focused() == Some(true));
            // Whatever is around it has the focus within.
            let focused = focused.max_by_key(|element| element.path().len());
            focused.map(|element| format!("{:?}", element.path()))
        });
        stops.extend(focused);
    }
    for stop in [
        "tab",
        "place",
        "hour",
        "weather",
        "sheet",
        "paint",
        "talk",
        "slider",
        "save-look",
        "open-look",
    ] {
        assert!(
            stops.iter().any(|path| path.contains(stop)),
            "{stop}: {stops:#?}"
        );
    }
    // Every group is one stop, and the arrows go through what is in it.
    desk.click(nth("sheet", 1));
    desk.press("right");
    assert_eq!(taste(&mut desk).sheet, Sheet::System);
    desk.press("right");
    assert_eq!(taste(&mut desk).sheet, Sheet::Dark);
    desk.press("left");
    assert_eq!(taste(&mut desk).sheet, Sheet::System);
}

#[gpui_kit::test]
fn panel_leaves_room_for_the_chat(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    for (width, height, over) in [(720., 480., true), (1180., 760., false)] {
        desk.resize(width, height);
        let before = desk.see("chat").unwrap().bounds();
        desk.click("tune");
        let (chat, panel) = (desk.see("chat"), desk.see("tune-panel"));
        let (chat, panel) = (chat.unwrap().bounds(), panel.unwrap().bounds());
        assert!(panel.right() <= px(width) && panel.bottom() <= px(height));
        match over {
            true => assert_eq!(chat, before),
            false => assert!(chat.right() < panel.left() && chat.size.width > px(500.)),
        }
        desk.press("escape");
    }
}

#[gpui_kit::test]
fn look_of_a_friend_is_worn(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("наш вечер.aravan-look");
    cx.executor().allow_parking();
    let mut desk = open_panel(cx);
    desk.at(|_, cx| {
        look::change(cx, |taste| {
            taste.place = Some(Place::Sea);
            taste.accent = Some(0x00ff7f);
            taste.picture = true;
        });
    });
    let shared = taste(&mut desk);
    desk.click("save-look");
    let chosen = file.clone();
    desk.cx.simulate_new_path_selection(|_| Some(chosen));
    desk.at(|_, _| ());
    assert!(file.exists());

    let open = |desk: &mut Desk, file: &std::path::Path| {
        desk.at(|_, cx| look::change(cx, |taste| *taste = Taste::default()));
        desk.click("open-look");
        let chosen = file.to_path_buf();
        desk.cx
            .simulate_path_prompt_response(|_| Some(vec![chosen]));
        taste(desk)
    };
    // The picture has stayed with the friend.
    let worn = Taste {
        picture: false,
        ..shared
    };
    assert_eq!(open(&mut desk, &file), worn);
    assert_eq!(complaints(&mut desk), 0);

    let mut complained = 0;
    for (name, garbage) in [
        ("photo.jpg", b"\xff\xd8\xff\0\0garbage".to_vec()),
        ("empty", vec![]),
        (
            "other.json",
            b"{\"name\": \"package\", \"version\": 1}".to_vec(),
        ),
        ("large", vec![b' '; 100 << 20]),
    ] {
        let file = folder.path().join(name);
        std::fs::write(&file, garbage).unwrap();
        assert_eq!(open(&mut desk, &file), Taste::default(), "{name}");
        complained += 1;
        assert_eq!(complaints(&mut desk), complained, "{name}");
    }
}

fn complaints(desk: &mut Desk) -> usize {
    use gpui_kit::component::WindowExt as _;
    desk.at(|window, cx| window.notifications(cx).len())
}
