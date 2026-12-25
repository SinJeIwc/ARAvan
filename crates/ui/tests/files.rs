//! Files in the chat.

mod common;

use aravan_protocol::BlobHash;
use aravan_ui::link::{Command, Delivery, File, Message, Then, Update};
use aravan_ui::look::{self, Talk};
use common::{BORYA, Desk, ME, group, id, open_group, said};
use gpui_kit::{ElementId, TestAppContext};

fn file(name: &str, size: u64) -> File {
    File {
        hash: BlobHash::of(name.as_bytes()),
        name: name.into(),
        size,
        picture: None,
        danger: None,
        blocked: false,
    }
}

fn carrying(file: &File) -> Message {
    Message {
        files: vec![file.clone()],
        ..said(BORYA, 0, "")
    }
}

fn card(file: &File) -> ElementId {
    id("file", file.hash.0)
}

fn button(kind: &'static str, file: &File) -> ElementId {
    id(kind, file.hash.0)
}

/// Shows a message with this file.
fn show(desk: &mut Desk, file: &File, delivery: Delivery) -> Message {
    let message = carrying(file);
    desk.hear(Update::Files(vec![(file.hash, delivery)]));
    desk.page(1, vec![message.clone()], true);
    desk.orders();
    message
}

fn tell(desk: &mut Desk, file: &File, delivery: Delivery) {
    desk.hear(Update::Files(vec![(file.hash, delivery)]));
}

const MB: u64 = 1 << 20;

#[gpui_kit::test]
fn card_tells_how_much_has_come(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let map = file("карта.pdf", 412 * MB);
    show(&mut desk, &map, Delivery::Waiting);
    let mut said = |delivery| {
        tell(&mut desk, &map, delivery);
        desk.label(card(&map)).unwrap()
    };
    assert_eq!(
        said(Delivery::Waiting),
        "карта.pdf, 412 МБ, ждёт, когда друг будет в сети"
    );
    assert_eq!(said(Delivery::Coming(216 * MB)), "карта.pdf, 216 из 412 МБ");
    assert_eq!(said(Delivery::Here), "карта.pdf, 412 МБ");
}

#[gpui_kit::test]
fn file_without_words_is_only_a_card(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let map = file("карта.pdf", 100);
    let message = show(&mut desk, &map, Delivery::Here);
    assert!(desk.see(id("words", message.id.0)).is_none());
    let row = desk.label(id("message", message.id.0)).unwrap();
    assert_eq!(row, "Боря: Файл «карта.pdf»");
}

#[gpui_kit::test]
fn ordinary_file_opens_with_a_click(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let map = file("карта.pdf", 100);
    show(&mut desk, &map, Delivery::Coming(50));
    desk.click(card(&map));
    assert!(desk.orders().is_empty(), "it is not here yet");
    tell(&mut desk, &map, Delivery::Here);
    desk.click(card(&map));
    let orders = desk.orders();
    let [
        Command::Save {
            file,
            name,
            folder: None,
            then: Then::Open,
        },
    ] = &orders[..]
    else {
        panic!("it has to be opened");
    };
    assert!(*file == map.hash && name == "карта.pdf");

    desk.click(button("file-more", &map));
    desk.click_label("Показать в папке");
    let orders = desk.orders();
    assert!(matches!(
        orders[..],
        [Command::Save {
            then: Then::Show,
            ..
        }]
    ));
}

#[gpui_kit::test]
fn dangerous_file_is_called_so(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let game = File {
        danger: Some("это программа"),
        ..file("игра.exe", 100)
    };
    show(&mut desk, &game, Delivery::Here);
    let warning = desk.label(button("danger", &game)).unwrap();
    assert_eq!(
        warning,
        "Осторожно, это программа. Открывай, только если точно знаешь, от кого это и зачем."
    );
    desk.click(card(&game));
    assert!(desk.orders().is_empty(), "a click alone does not start it");
    desk.click(button("file-show", &game));
    assert!(matches!(
        desk.orders()[..],
        [Command::Save {
            then: Then::Show,
            ..
        }]
    ));

    desk.click(button("file-open", &game));
    assert!(desk.sees_label("Точно открыть?"));
    desk.click_label("Отмена");
    desk.settle();
    assert!(desk.orders().is_empty());
    desk.click(button("file-open", &game));
    desk.click_label("Всё равно открыть");
    assert!(matches!(
        desk.orders()[..],
        [Command::Save {
            then: Then::Open,
            ..
        }]
    ));
}

/// It is how a program pretends to be a photo.
#[gpui_kit::test]
fn double_extension_is_seen_whole(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.resize(720., 480.);
    desk.at(|_, cx| {
        look::change(cx, |taste| {
            (taste.talk, taste.text) = (Talk::Dense, *look::TEXT.end());
        });
    });
    let short = file("а.jpg", 100);
    let long = File {
        danger: Some("это программа"),
        ..file(&format!("{}.jpg.exe", "отпуск".repeat(12)), 100)
    };
    let mut lines = |file: &File| {
        show(&mut desk, file, Delivery::Here);
        let name = desk.see(button("file-name", file)).unwrap().bounds();
        let card = desk.see(card(file)).unwrap().bounds();
        assert!(name.left() >= card.left() && name.right() <= card.right());
        f32::from(name.size.height)
    };
    let (one, many) = (lines(&short), lines(&long));
    assert!(many > 3. * one, "it is cut: {one} {many}");
}

#[gpui_kit::test]
fn large_file_waits_for_a_click(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let film = file("фильм.mkv", 3 << 30);
    show(&mut desk, &film, Delivery::Absent);
    assert_eq!(desk.label(card(&film)).unwrap(), "фильм.mkv, 3 ГБ");
    assert!(desk.see(button("file-more", &film)).is_none());
    desk.click(button("file-fetch", &film));
    let orders = desk.orders();
    assert!(matches!(orders[..], [Command::Fetch(hash)] if hash == film.hash));
    tell(&mut desk, &film, Delivery::Coming(0));
    assert!(desk.see(button("file-fetch", &film)).is_none());
}

#[gpui_kit::test]
fn blocked_file_offers_nothing(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let bad = File {
        blocked: true,
        danger: Some("это программа"),
        ..file("вирус.exe", 100)
    };
    show(&mut desk, &bad, Delivery::Absent);
    assert_eq!(
        desk.label(card(&bad)).unwrap(),
        "вирус.exe, админ запретил этот файл"
    );
    for kind in ["file-fetch", "file-open", "file-show", "file-more"] {
        assert!(desk.see(button(kind, &bad)).is_none(), "{kind}");
    }
    desk.click(card(&bad));
    assert!(desk.orders().is_empty());
}

#[gpui_kit::test]
fn only_admin_can_block_a_file(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let bad = file("вирус.pdf", 100);
    show(&mut desk, &bad, Delivery::Here);
    desk.click(button("file-more", &bad));
    assert!(desk.sees_label("Проверить на VirusTotal"));
    assert!(!desk.sees_label("Запретить файл"));
    desk.press("escape");
    let mut group = group();
    group.people[usize::from(ME) - 1].admin = true;
    desk.hear(Update::Group(group));
    desk.click(button("file-more", &bad));
    desk.click_label("Запретить файл");
    desk.settle();
    assert!(desk.orders().is_empty(), "it asks first");
    desk.click_label("Запретить");
    assert!(matches!(desk.orders()[..], [Command::Block(hash)] if hash == bad.hash));
}

#[gpui_kit::test]
fn copy_goes_where_the_person_wants(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let map = file("карта.pdf", 100);
    show(&mut desk, &map, Delivery::Here);
    desk.click(button("file-more", &map));
    desk.click_label("Сохранить в…");
    desk.cx.run_until_parked();
    desk.cx.simulate_path_prompt_response(|options| {
        assert!(options.directories && !options.files);
        Some(vec!["C:/фото".into()])
    });
    let orders = desk.orders();
    let [
        Command::Save {
            folder: Some(folder),
            then: Then::Stay,
            ..
        },
    ] = &orders[..]
    else {
        panic!("it has to be saved");
    };
    assert_eq!(folder.to_str(), Some("C:/фото"));
    desk.hear(Update::Saved {
        folder: "фото".into(),
    });
    let shown = desk.at(|window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.notifications(cx).len()
    });
    assert_eq!(shown, 1);
}
