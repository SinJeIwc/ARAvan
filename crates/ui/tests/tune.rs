//! The panel where a person makes the window their own.

mod common;

use aravan_ui::link::{Command, Update};
use aravan_ui::look::{self, GLASS, RADIUS, Sheet, TEXT, Talk, Taste};
use aravan_ui::motion::Motion;
use aravan_ui::scene::{Hour, Logo, Place, Weather};
use aravan_ui::words;
use common::{Desk, open_group};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{ElementId, Modifiers, TestAppContext, VisualTestContext, px};

/// All settings fit into a window of this size.
fn open_panel(cx: &mut TestAppContext) -> Desk<'_> {
    let mut desk = open_group(cx);
    desk.resize(1200., 2300.);
    desk.click("tune");
    desk.settle();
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
    let settings: [(&'static str, Vec<String>, Read); 8] = [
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
            [Talk::Bubbles, Talk::Roomy, Talk::Dense]
                .map(debug)
                .to_vec(),
            |taste| debug(taste.talk),
        ),
        ("logo", Logo::ALL.map(debug).to_vec(), |taste| {
            debug(taste.logo)
        }),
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
            desk.click(nth("tab", 2));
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
        // There are no others, except for one's own picture.
        let more = values.len() + usize::from(kind == "place");
        assert!(desk.see(nth(kind, more)).is_none(), "{kind}");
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
    desk.settle();
    assert!(desk.see("tune-panel").is_some());
    desk.press("escape");
    assert!(desk.see("tune-panel").is_none());
    // And one can go on writing at once.
    desk.write("привет");
    assert_eq!(desk.field(), "привет");

    desk.click("tune");
    desk.settle();
    desk.click_label("Сообщение");
    desk.press("escape");
    assert!(desk.see("tune-panel").is_none(), "from the field too");
    for close in ["tune", "close-tune"] {
        desk.click("tune");
        desk.settle();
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
        desk.settle();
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
            taste.motion = Motion::Calm;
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
    // The picture has stayed with the friend, and how much may move is not for
    // a friend to decide.
    let worn = Taste {
        picture: false,
        motion: Motion::All,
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

/// The button after the road and all the places.
const PICTURE: usize = Place::ALL.len() + 1;

fn photo(colour: [u8; 3]) -> Vec<u8> {
    let photo = image::RgbImage::from_pixel(160, 90, image::Rgb(colour));
    let mut file = vec![];
    let format = image::ImageFormat::Png;
    photo
        .write_to(&mut std::io::Cursor::new(&mut file), format)
        .unwrap();
    file
}

#[gpui_kit::test]
fn own_picture_is_behind_the_window(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let choose = |desk: &mut Desk, name: &str, file: &[u8]| {
        let path = folder.path().join(name);
        std::fs::write(&path, file).unwrap();
        desk.cx.simulate_path_prompt_response(|_| Some(vec![path]));
        desk.orders()
    };
    cx.executor().allow_parking();
    let mut desk = open_panel(cx);
    desk.orders();

    desk.click(nth("place", PICTURE));
    assert_eq!(taste(&mut desk), Taste::default(), "nothing is chosen yet");
    assert!(choose(&mut desk, "film.mp4", b"not a picture").is_empty());
    assert_eq!(complaints(&mut desk), 1);

    desk.click(nth("place", PICTURE));
    let mut orders = choose(&mut desk, "meadow.png", &photo([40, 160, 60]));
    let kept = orders.iter_mut().find_map(|order| match order {
        Command::Picture(picture) => Some(std::mem::take(picture)),
        _ => None,
    });
    let kept: std::sync::Arc<[u8]> = kept.expect("it has to be kept").into();
    assert!(taste(&mut desk).picture);
    desk.hear(Update::Picture(kept.clone()));
    assert_eq!(desk.is_chosen(nth("place", PICTURE)), Some(true));
    assert!(desk.see(nth("hour", 0)).is_none(), "it is always the same");
    let green = desk.at(|_, cx| look::air(cx).accent.h);
    assert!((0.25..0.45).contains(&green), "{green}");

    // It is still there after a journey.
    desk.click(nth("place", 2));
    let there = taste(&mut desk);
    assert_eq!((there.place, there.picture), (Some(Place::ALL[1]), false));
    assert!(desk.see(nth("hour", 0)).is_some());
    desk.click(nth("place", PICTURE));
    assert!(taste(&mut desk).picture);
    assert_eq!(desk.is_chosen(nth("place", PICTURE)), Some(true));

    desk.orders();
    desk.click("other-picture");
    let orders = choose(&mut desk, "sea.png", &photo([30, 60, 200]));
    assert!(matches!(&orders[..], [Command::Picture(_)]));

    desk.at(|window, _| window.remove_window());
    let left = desk.cx.update(|cx| look::picture(cx).is_some());
    assert!(!left, "nobody sees it, and it is large");
}

/// The system asks about the name that was typed and not about ours.
#[gpui_kit::test]
fn saved_look_replaces_nothing_without_asking(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let file = |name: &str| folder.path().join(name);
    std::fs::write(file("мой.aravan-look"), "precious").unwrap();
    cx.executor().allow_parking();
    let mut desk = open_panel(cx);
    let save = |desk: &mut Desk, name: &str| {
        let chosen = file(name);
        desk.click("save-look");
        desk.cx.simulate_new_path_selection(|_| Some(chosen));
        desk.at(|_, _| ());
    };
    save(&mut desk, "мой");
    save(&mut desk, "вид 1.5");
    let kept = std::fs::read(file("мой.aravan-look")).unwrap();
    assert_eq!(kept, b"precious");
    for name in ["мой 2.aravan-look", "вид 1.5.aravan-look"] {
        let text = std::fs::read_to_string(file(name)).expect(name);
        assert_eq!(Taste::shared(&text), Some(Taste::default()));
    }
    // Here the system has asked.
    save(&mut desk, "мой.aravan-look");
    let replaced = std::fs::read_to_string(file("мой.aravan-look")).unwrap();
    assert_eq!(Taste::shared(&replaced), Some(Taste::default()));
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 3);
}

#[gpui_kit::test]
fn missing_picture_falls_back_to_the_landscape(cx: &mut TestAppContext) {
    let mut desk = open_panel(cx);
    let sea = Taste {
        place: Some(Place::Sea),
        picture: true,
        ..Taste::default()
    };
    desk.at(|_, cx| look::change(cx, |taste| *taste = sea));
    let number = 1 + Place::ALL
        .iter()
        .position(|place| *place == Place::Sea)
        .unwrap();
    assert_eq!(desk.is_chosen(nth("place", number)), Some(true));
    assert!(desk.see(nth("hour", 0)).is_some());
    let landscape = desk.at(|_, cx| look::air(cx).accent);
    // Something has happened to the file.
    desk.hear(Update::Picture((*b"garbage").into()));
    assert_eq!(desk.is_chosen(nth("place", number)), Some(true));
    assert_eq!(desk.at(|_, cx| look::air(cx).accent), landscape);
}

fn complaints(desk: &mut Desk) -> usize {
    use gpui_kit::component::WindowExt as _;
    desk.at(|window, cx| window.notifications(cx).len())
}

/// Answers the question about a file, and stops while it is being prepared.
fn give(desk: &mut Desk, file: &std::path::Path) {
    let file = file.to_path_buf();
    desk.cx.simulate_path_prompt_response(|_| Some(vec![file]));
    for _ in 0..100 {
        if desk.meanwhile(|window, _| window.try_find("preparing").is_some()) {
            return;
        }
        desk.cx.executor().tick();
    }
    panic!("nothing says that the picture is being prepared");
}

fn pictures(desk: &mut Desk) -> usize {
    let orders = desk.orders().into_iter();
    let is_picture = |order: &Command| matches!(order, Command::Picture(_));
    orders.filter(is_picture).count()
}

#[gpui_kit::test]
fn picture_is_not_lost_while_it_is_prepared(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("meadow.png");
    std::fs::write(&file, photo([40, 160, 60])).unwrap();
    cx.executor().allow_parking();
    let mut desk = open_panel(cx);
    desk.orders();

    desk.click(nth("place", PICTURE));
    give(&mut desk, &file);
    desk.meanwhile(|window, cx| window.press("escape", cx));
    assert_eq!(pictures(&mut desk), 1, "the panel is closed");
    assert!(desk.see("tune-panel").is_none());
    assert!(taste(&mut desk).picture);

    // The person has changed their mind before it was ready.
    desk.at(|_, cx| look::change(cx, |taste| taste.picture = false));
    desk.click("tune");
    desk.settle();
    desk.click(nth("place", PICTURE));
    give(&mut desk, &file);
    desk.meanwhile(|window, cx| window.click(nth("place", 2), cx));
    assert_eq!(pictures(&mut desk), 0);
    let taste = taste(&mut desk);
    assert_eq!((taste.place, taste.picture), (Some(Place::ALL[1]), false));
    assert!(desk.see("preparing").is_none());
}

/// Whichever of them is ready first.
#[gpui_kit::test(iterations = 6)]
fn last_chosen_picture_wins(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let files = [("meadow.png", [40, 160, 60]), ("sea.png", [30, 60, 200])];
    let [meadow, sea] = files.map(|(name, colour)| {
        let file = folder.path().join(name);
        std::fs::write(&file, photo(colour)).unwrap();
        file
    });
    cx.executor().allow_parking();
    let mut desk = open_panel(cx);
    desk.orders();
    desk.click(nth("place", PICTURE));
    give(&mut desk, &meadow);
    desk.meanwhile(|window, cx| window.click(nth("place", PICTURE), cx));
    desk.cx.simulate_path_prompt_response(|_| Some(vec![sea]));
    let orders = desk.orders().into_iter();
    let mut pictures = orders.filter_map(|order| match order {
        Command::Picture(picture) => Some(picture),
        _ => None,
    });
    let picture = image::load_from_memory(&pictures.next_back().unwrap()).unwrap();
    assert!(picture.into_rgb8().get_pixel(0, 0).0[2] > 150, "it is blue");
}

/// In a narrow window the bell of the channel is right under the cross.
#[gpui_kit::test]
fn clicks_do_not_go_through_the_panel(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.resize(900., 640.);
    let under = ["search", "mute"];
    let under: Vec<_> = under.map(|id| desk.see(id).unwrap().bounds()).into();
    desk.click("tune");
    desk.settle();
    let panel = desk.see("panel").unwrap().bounds();
    assert!(under.iter().all(|under| panel.contains(&under.center())));
    desk.orders();
    for place in under {
        VisualTestContext::from_window(desk.window, desk.cx)
            .simulate_click(place.center(), Modifiers::default());
        assert!(desk.orders().is_empty());
        assert!(desk.see("search-panel").is_none());
    }
}

#[gpui_kit::test]
fn sign_tells_more_when_pressed(cx: &mut TestAppContext) {
    let mut desk = open_panel(cx);
    assert!(desk.see("hint").is_none());
    for away in ["escape", "beside"] {
        desk.click("about-logo");
        let more = desk.label("hint").expect("nothing has come up");
        assert_eq!(more, words::look::LOGO_ABOUT);
        match away {
            "escape" => desk.press("escape"),
            _ => desk.click("channel-name"),
        }
        desk.settle();
        assert!(desk.see("hint").is_none(), "{away}");
        assert!(desk.see("tune-panel").is_some(), "{away}");
    }
}
