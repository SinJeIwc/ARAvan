//! Files in the chat.

mod common;

use std::io::Cursor;
use std::sync::Arc;

use aravan_protocol::BlobHash;
use aravan_ui::link::{Command, Delivery, File, Message, Shape, Then, Update};
use aravan_ui::look::{self, Talk};
use common::{BORYA, Desk, ME, channel_id, group, id, open_group, said};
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

// ---------- pictures ----------

fn photo(width: u32, height: u32) -> Arc<[u8]> {
    let mut png = vec![];
    image::RgbaImage::from_pixel(width, height, image::Rgba([200, 90, 40, 255]))
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    png.into()
}

fn picture(name: &str, pixels: (u32, u32)) -> (File, BlobHash) {
    let preview = BlobHash::of(format!("small {name}").as_bytes());
    let picture = Some(Shape { preview, pixels });
    (
        File {
            picture,
            ..file(name, 3 * MB)
        },
        preview,
    )
}

fn asked(desk: &mut Desk) -> Vec<BlobHash> {
    let orders = desk.orders().into_iter();
    let asked = orders.filter_map(|order| match order {
        Command::See(hash) => Some(hash),
        _ => None,
    });
    asked.collect()
}

fn seen(desk: &mut Desk, picture: BlobHash, bytes: Option<Arc<[u8]>>) {
    desk.hear(Update::Seen { picture, bytes });
}

fn frame(file: &File) -> ElementId {
    id("picture", file.hash.0)
}

#[gpui_kit::test]
fn picture_is_asked_for_once_and_shown(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let (sea, small) = picture("море.jpg", (3000, 2000));
    desk.page(1, vec![carrying(&sea)], true);
    assert!(asked(&mut desk) == [small], "only the small one");
    desk.wait(200);
    assert!(asked(&mut desk).is_empty());
    assert!(desk.see(id("waits", sea.hash.0)).is_some());
    seen(&mut desk, small, Some(photo(300, 200)));
    assert!(desk.see(id("waits", sea.hash.0)).is_none());
    assert_eq!(desk.label(frame(&sea)).unwrap(), "Картинка «море.jpg»");
    assert!(desk.see(card(&sea)).is_none());
    assert!(asked(&mut desk).is_empty());
}

#[gpui_kit::test]
fn feed_does_not_jump_when_a_picture_comes(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let (sea, small) = picture("море.jpg", (3000, 2000));
    let message = carrying(&sea);
    desk.page(1, vec![message.clone(), said(BORYA, 10, "вот")], true);
    let row = |desk: &mut Desk| desk.see(id("message", message.id.0)).unwrap().bounds();
    let before = row(&mut desk);
    // It is not of the shape that was promised.
    seen(&mut desk, small, Some(photo(100, 900)));
    assert_eq!(row(&mut desk), before);
}

#[gpui_kit::test]
fn picture_that_lies_becomes_a_file(cx: &mut TestAppContext) {
    let svg = b"<svg xmlns='http://www.w3.org/2000/svg'><script/></svg>";
    let whole = photo(8, 8);
    for bytes in [None, Some(&svg[..]), Some(b""), Some(&whole[..20])] {
        let mut desk = open_group(cx);
        let (lie, small) = picture("море.jpg", (3000, 2000));
        show(&mut desk, &lie, Delivery::Here);
        seen(&mut desk, small, bytes.map(Into::into));
        assert!(desk.see(frame(&lie)).is_none());
        assert_eq!(desk.label(card(&lie)).unwrap(), "море.jpg, 3 МБ");
    }
}

#[gpui_kit::test]
fn viewer_opens_and_closes(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let (sea, small) = picture("море.jpg", (3000, 2000));
    desk.page(1, vec![carrying(&sea)], true);
    tell(&mut desk, &sea, Delivery::Here);
    seen(&mut desk, small, Some(photo(300, 200)));
    desk.orders();
    let opens = |desk: &mut Desk| {
        desk.click(frame(&sea));
        desk.settle();
        desk.see("viewer").is_some()
    };
    assert!(opens(&mut desk));
    assert!(asked(&mut desk) == [sea.hash], "now the large one");
    seen(&mut desk, sea.hash, Some(photo(3000, 2000)));
    let shown = desk.see("viewed").unwrap().bounds();
    let ratio = shown.size.width / shown.size.height;
    assert!((ratio - 1.5).abs() < 0.02, "{shown:?}");
    assert!(f32::from(shown.size.width) > 600.);

    desk.click("viewed");
    assert!(desk.see("viewer").is_some(), "it is only looked at");
    desk.press("escape");
    assert!(desk.see("viewer").is_none());
    desk.write("красиво");
    assert_eq!(desk.field(), "красиво", "one can go on writing");

    assert!(opens(&mut desk));
    desk.click("close-viewer");
    assert!(desk.see("viewer").is_none());
    assert!(opens(&mut desk));
    desk.orders();
    desk.click("viewer-show");
    assert!(matches!(
        desk.orders()[..],
        [Command::Save {
            then: Then::Show,
            ..
        }]
    ));
}

/// A picture over the whole window.
fn looking_at_the_sea(desk: &mut Desk) {
    let (sea, small) = picture("море.jpg", (3000, 2000));
    show(desk, &sea, Delivery::Here);
    seen(desk, small, Some(photo(300, 200)));
    desk.click(frame(&sea));
    desk.settle();
    desk.orders();
    assert!(desk.see("viewer").is_some());
}

#[gpui_kit::test]
fn notice_puts_the_picture_away(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    for channel in [1, 2] {
        looking_at_the_sea(&mut desk);
        desk.hear(Update::Show(channel_id(channel)));
        assert!(desk.see("viewer").is_none(), "{channel}");
        desk.write("иду");
        assert_eq!(desk.field(), "иду", "{channel}");
        for _ in 0..3 {
            desk.press("backspace");
        }
    }
}

/// Otherwise the person would write and send without seeing it.
#[gpui_kit::test]
fn picture_keeps_the_keyboard(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click_label("Сообщение");
    desk.write("не вышло");
    desk.press("enter");
    let draft = desk.orders().into_iter().find_map(|order| match order {
        Command::Send { draft, .. } => Some(draft),
        _ => None,
    });
    for backwards in [false, true] {
        looking_at_the_sea(&mut desk);
        for _ in 0..9 {
            desk.press(if backwards { "shift-tab" } else { "tab" });
            desk.write("ой");
        }
        assert_eq!(desk.field(), "");
        desk.press("escape");
        assert!(desk.see("viewer").is_none(), "backwards: {backwards}");
    }
    // The words come back, and the picture stays before the eyes.
    looking_at_the_sea(&mut desk);
    desk.hear(Update::Failed {
        draft,
        text: "Диск заполнен".into(),
    });
    desk.press("enter");
    let orders = desk.orders();
    let is_sent = |order: &Command| matches!(order, Command::Send { .. });
    assert!(!orders.iter().any(is_sent), "sent unseen");
    desk.press("escape");
    assert!(desk.see("viewer").is_none());
    assert_eq!(desk.field(), "не вышло");
}

#[gpui_kit::test]
fn search_puts_the_picture_away(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    looking_at_the_sea(&mut desk);
    desk.press("secondary-f");
    assert!(desk.see("viewer").is_none());
    desk.write("море");
    let is_search = |order: &Command| matches!(order, Command::Search { .. });
    desk.wait(1000);
    assert!(desk.orders().iter().any(is_search));
}

#[gpui_kit::test]
fn double_click_opens_once(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let map = file("карта.pdf", 100);
    show(&mut desk, &map, Delivery::Here);
    desk.double_click(card(&map));
    let orders = desk.orders();
    assert!(matches!(
        orders[..],
        [Command::Save {
            then: Then::Open,
            ..
        }]
    ));
}

/// The second click falls on what has just opened.
#[gpui_kit::test]
fn double_click_does_not_close_the_picture(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let (tower, small) = picture("башня.jpg", (100, 100));
    show(&mut desk, &tower, Delivery::Here);
    seen(&mut desk, small, Some(photo(100, 100)));
    let place = desk.see(frame(&tower)).unwrap().bounds().center();
    desk.double_click(frame(&tower));
    let viewed = desk.see("viewed").expect("closed at once").bounds();
    assert!(!viewed.contains(&place), "this checks nothing");
}

#[gpui_kit::test]
fn large_picture_is_fetched_from_the_viewer(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let (sea, small) = picture("море.jpg", (3000, 2000));
    show(&mut desk, &sea, Delivery::Absent);
    seen(&mut desk, small, Some(photo(300, 200)));
    desk.click(frame(&sea));
    desk.orders();
    assert!(
        desk.see("viewer-show").is_none(),
        "there is nothing to show"
    );
    desk.click("viewer-fetch");
    assert!(matches!(desk.orders()[..], [Command::Fetch(hash)] if hash == sea.hash));
}
