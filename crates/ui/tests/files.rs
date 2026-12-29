//! Files in the chat.

mod common;

use std::io::Cursor;
use std::sync::Arc;

use aravan_protocol::BlobHash;
use aravan_ui::link::{Command, Delivery, File, Message, Shape, Then, Update};
use aravan_ui::look::{self, Talk};
use common::{BORYA, Desk, FIRE, ME, channel_id, group, id, open_group, open_rooms, said};
use gpui_kit::{ElementId, TestAppContext, point, px};

fn file(name: &str, size: u64) -> File {
    File {
        hash: BlobHash::of(name.as_bytes()),
        name: name.into(),
        size,
        picture: None,
        danger: None,
        pretends: false,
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
    assert!(takes(&mut desk, &film));
    tell(&mut desk, &film, Delivery::Coming(0));
    assert!(desk.see(button("file-fetch", &film)).is_none());
}

/// Whether the only order is to load this file and to put it into the
/// downloads.
fn takes(desk: &mut Desk, file: &File) -> bool {
    matches!(&desk.orders()[..], [Command::Take(taken)] if taken.hash == file.hash)
}

#[gpui_kit::test]
fn one_press_on_a_card_is_enough(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let map = file("карта.pdf", 100);
    show(&mut desk, &map, Delivery::Absent);
    desk.click(card(&map));
    assert!(takes(&mut desk, &map));

    let game = File {
        danger: Some("это программа"),
        ..file("игра.exe", 100)
    };
    show(&mut desk, &game, Delivery::Absent);
    desk.click(card(&game));
    assert!(desk.orders().is_empty(), "there is a button for that");
    desk.click(button("file-fetch", &game));
    assert!(takes(&mut desk, &game));
}

#[gpui_kit::test]
fn absent_author_is_named(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let map = file("карта.pdf", 412 * MB);
    show(&mut desk, &map, Delivery::Waiting);
    let mut group = group();
    group.people[usize::from(BORYA) - 1].online = false;
    desk.hear(Update::Group(group));
    assert_eq!(
        desk.label(card(&map)).unwrap(),
        "карта.pdf, 412 МБ, загрузится, когда Боря будет в сети"
    );
    let (message, _) = five();
    show_all(&mut desk, &message, Delivery::Waiting);
    assert_eq!(
        desk.label(pack(&message)).unwrap(),
        "загрузится, когда Боря будет в сети"
    );
}

/// Only now, when it is here, it is known what is inside.
#[gpui_kit::test]
fn false_picture_is_not_shown(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let (cat, _) = picture("котик.jpg", (300, 200));
    let mut message = show(&mut desk, &cat, Delivery::Here);
    assert!(desk.see(frame(&cat)).is_some());
    let cat = File {
        picture: None,
        danger: Some("это программа"),
        pretends: true,
        ..cat
    };
    message.files = vec![cat.clone()];
    desk.message(message);
    assert!(desk.see(frame(&cat)).is_none());
    assert_eq!(
        desk.label(card(&cat)).unwrap(),
        "котик.jpg, 3 МБ, на самом деле это программа"
    );
    for kind in ["file-open", "file-show", "danger"] {
        assert!(desk.see(button(kind, &cat)).is_none(), "{kind}");
    }
    desk.orders();
    desk.click(card(&cat));
    assert!(desk.orders().is_empty());

    desk.click(button("disguise", &cat));
    desk.settle();
    let why = desk.label("hint").expect("nothing is explained");
    assert!(why.contains("вирус"), "{why}");
    desk.press("escape");
    desk.click(button("file-more", &cat));
    assert!(desk.sees_label("Проверить на VirusTotal"));
    for deed in ["Показать в папке", "Сохранить в…"] {
        assert!(!desk.sees_label(deed), "{deed}");
    }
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
    let picture = Some(Shape {
        preview: Some(preview),
        pixels: Some(pixels),
        plays: false,
    });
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

fn film(name: &str, size: u64) -> File {
    let picture = Some(Shape {
        preview: None,
        pixels: None,
        plays: true,
    });
    File {
        picture,
        ..file(name, size)
    }
}

/// Of the pictures of a message.
fn pack(message: &Message) -> ElementId {
    id("pack", message.id.0)
}

fn road(message: &Message) -> ElementId {
    id("pack-road", message.id.0)
}

/// Five photos of 18 megabytes together, in one message.
fn five() -> (Message, Vec<File>) {
    let photo = |n: u32| {
        let (photo, _) = picture(&format!("{n}.jpg"), (3000, 1500 + 500 * n));
        File {
            size: 18 * MB / 5,
            ..photo
        }
    };
    let photos: Vec<_> = (1..=5).map(photo).collect();
    let message = Message {
        files: photos.clone(),
        ..said(BORYA, 0, "")
    };
    (message, photos)
}

fn show_all(desk: &mut Desk, message: &Message, delivery: Delivery) {
    let files = message.files.iter().map(|file| (file.hash, delivery));
    desk.hear(Update::Files(files.collect()));
    desk.page(1, vec![message.clone()], true);
    desk.orders();
}

fn fetched(desk: &mut Desk) -> Vec<BlobHash> {
    let orders = desk.orders().into_iter();
    let fetched = orders.filter_map(|order| match order {
        Command::Fetch(hash) => Some(hash),
        _ => None,
    });
    fetched.collect()
}

fn hashes(files: &[File]) -> Vec<BlobHash> {
    files.iter().map(|file| file.hash).collect()
}

#[gpui_kit::test]
fn pictures_wait_for_a_press(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let (message, photos) = five();
    let files = photos.iter().map(|file| (file.hash, Delivery::Absent));
    desk.hear(Update::Files(files.collect()));
    desk.page(1, vec![message.clone()], true);
    assert_eq!(desk.label(pack(&message)).unwrap(), "5 фото, 18 МБ");
    let places: Vec<_> = photos
        .iter()
        .map(|photo| desk.see(frame(photo)).unwrap().bounds())
        .collect();
    for (n, place) in places.iter().enumerate() {
        assert!(!places[..n].iter().any(|other| other.intersects(place)));
    }
    desk.wait(500);
    assert!(fetched(&mut desk).is_empty(), "nobody has pressed");
    assert!(desk.see(road(&message)).is_none());
}

#[gpui_kit::test]
fn one_press_loads_all(cx: &mut TestAppContext) {
    let (message, photos) = five();
    for place in [frame(&photos[3]), pack(&message)] {
        let mut desk = open_group(cx);
        show_all(&mut desk, &message, Delivery::Absent);
        desk.double_click(place);
        assert!(fetched(&mut desk) == hashes(&photos), "each of them once");
        assert!(desk.see("viewer").is_none(), "there is nothing to view");
    }
}

#[gpui_kit::test]
fn press_leaves_out_what_is_forbidden(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let (mut message, photos) = five();
    message.files[1].blocked = true;
    message.files[2].danger = Some("это программа");
    show_all(&mut desk, &message, Delivery::Absent);
    let label = desk.label(pack(&message)).unwrap();
    assert_eq!(label, "3 фото, 11 МБ");
    assert!(desk.see(card(&photos[1])).is_some());
    assert!(desk.see(card(&photos[2])).is_some());
    desk.click(pack(&message));
    let good = [0, 3, 4].map(|n: usize| photos[n].hash);
    assert!(fetched(&mut desk) == good);
}

#[gpui_kit::test]
fn loading_is_seen(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let (message, photos) = five();
    show_all(&mut desk, &message, Delivery::Absent);
    let before = desk.see(id("message", message.id.0)).unwrap().bounds();
    let all = photos.iter().map(|file| (file.hash, Delivery::Waiting));
    desk.hear(Update::Files(all.collect()));
    assert_eq!(
        desk.label(pack(&message)).unwrap(),
        "ждёт, когда друг будет в сети"
    );
    tell(&mut desk, &photos[0], Delivery::Here);
    tell(&mut desk, &photos[1], Delivery::Coming(9 * MB / 5));
    assert_eq!(desk.label(pack(&message)).unwrap(), "5,4 из 18 МБ");
    let frame = desk.see(frame(&photos[4])).unwrap().bounds();
    let way = desk.see(road(&message)).expect("a camel").bounds();
    assert_eq!(way.bottom(), frame.bottom(), "along the lower edge");
    assert!(way.size.width > 1.5 * frame.size.width);
    desk.click(pack(&message));
    assert!(fetched(&mut desk).is_empty(), "it has been asked for");
    for photo in &photos {
        tell(&mut desk, photo, Delivery::Here);
    }
    desk.settle();
    assert!(desk.see(pack(&message)).is_none());
    assert!(desk.see(road(&message)).is_none(), "the camel has gone");
    let after = desk.see(id("message", message.id.0)).unwrap().bounds();
    assert_eq!(after, before, "the talk does not jump");
}

/// The sender has named one size, and the picture has another. Many tall ones
/// are cut as well, or the message would not fit on the screen.
#[gpui_kit::test]
fn pictures_stay_in_their_frames(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let names = (1..=10).map(|n| format!("{n}.jpg"));
    let photos: Vec<_> = names.map(|name| picture(&name, (3000, 2000))).collect();
    let lie = picture("море.jpg", (3000, 2000));
    let ten = Message {
        files: photos.iter().map(|(photo, _)| photo.clone()).collect(),
        ..said(BORYA, 0, "")
    };
    let one = Message {
        files: vec![lie.0.clone()],
        ..said(BORYA, 1, "")
    };
    let files = ten.files.iter().chain(&one.files);
    let here = files.map(|file| (file.hash, Delivery::Here));
    desk.hear(Update::Files(here.collect()));
    desk.resize(1000., 1400.);
    desk.page(1, vec![ten, one], true);
    for (file, small) in photos.iter().chain([&lie]) {
        seen(&mut desk, *small, Some(photo(150, 400)));
        let frame = desk.see(frame(file)).unwrap().bounds();
        let shown = desk.see(id("shown", file.hash.0)).unwrap().bounds();
        assert_eq!(shown, frame, "{}", file.name);
    }
}

/// What is left out by the first press, or has been erased since.
#[gpui_kit::test]
fn the_rest_can_be_loaded_too(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let (message, photos) = five();
    show_all(&mut desk, &message, Delivery::Here);
    tell(&mut desk, &photos[1], Delivery::Absent);
    tell(&mut desk, &photos[2], Delivery::Absent);
    assert_eq!(desk.label(pack(&message)).unwrap(), "2 фото, 7,2 МБ");
    desk.click(frame(&photos[2]));
    assert!(fetched(&mut desk) == hashes(&photos[1..3]));
}

#[gpui_kit::test]
fn next_press_opens_the_viewer(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let (message, photos) = five();
    show_all(&mut desk, &message, Delivery::Here);
    desk.click(frame(&photos[1]));
    desk.settle();
    assert_eq!(desk.label("viewer").unwrap(), "Картинка «2.jpg»");
    assert!(asked(&mut desk) == [photos[1].hash]);
    assert_eq!(desk.label("viewer-where").unwrap(), "2 из 5");
    let turn = |desk: &mut Desk, key: &str| {
        desk.press(key);
        desk.settle();
        desk.label("viewer").unwrap()
    };
    assert_eq!(turn(&mut desk, "right"), "Картинка «3.jpg»");
    assert!(asked(&mut desk) == [photos[2].hash]);
    assert_eq!(turn(&mut desk, "left"), "Картинка «2.jpg»");
    assert_eq!(turn(&mut desk, "left"), "Картинка «1.jpg»");
    assert_eq!(turn(&mut desk, "left"), "Картинка «1.jpg»", "no further");
    assert!(desk.see("viewer-back").is_none());
    for _ in 0..4 {
        desk.click("viewer-next");
        desk.settle();
    }
    assert_eq!(desk.label("viewer").unwrap(), "Картинка «5.jpg»");
    assert!(desk.see("viewer-next").is_none());
    desk.press("escape");
    assert!(desk.see("viewer").is_none());
}

/// Its bytes come when another one is before the eyes already.
#[gpui_kit::test]
fn late_picture_does_not_take_the_place_of_another(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let (message, photos) = five();
    show_all(&mut desk, &message, Delivery::Here);
    desk.click(frame(&photos[0]));
    desk.press("right");
    desk.settle();
    let shape = |desk: &mut Desk| {
        let size = desk.see("viewed").unwrap().bounds().size;
        size.width / size.height
    };
    let before = shape(&mut desk);
    seen(&mut desk, photos[0].hash, Some(photo(100, 900)));
    assert_eq!(shape(&mut desk), before);
    seen(&mut desk, photos[1].hash, Some(photo(900, 100)));
    assert!((shape(&mut desk) - 9.).abs() < 0.1);
}

/// The room stands beside the messages and is another view.
#[gpui_kit::test]
fn viewer_lies_over_the_room(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    let (message, photos) = five();
    show_all(&mut desk, &message, Delivery::Here);
    desk.click(id("room", channel_id(FIRE).0.0));
    desk.settle();
    let enter = desk.see("enter").expect("no room").bounds();
    desk.click(frame(&photos[0]));
    desk.settle();
    desk.orders();
    // Beside the picture.
    desk.click_at(enter.bottom_right() - point(px(9.), px(9.)), 1);
    let orders = desk.orders();
    let enters = |order: &Command| matches!(order, Command::Enter(_));
    assert!(!orders.iter().any(enters), "the room has got the click");
    assert!(desk.see("viewer").is_none());
}

/// It has been fetched from the viewer, and only now it is known what it is.
#[gpui_kit::test]
fn false_picture_leaves_the_viewer(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let (mut message, photos) = five();
    show_all(&mut desk, &message, Delivery::Here);
    desk.click(frame(&photos[1]));
    desk.settle();
    message.files[2].danger = Some("это программа");
    desk.message(message.clone());
    assert_eq!(desk.label("viewer-where").unwrap(), "2 из 4");
    desk.press("right");
    desk.settle();
    assert_eq!(desk.label("viewer").unwrap(), "Картинка «4.jpg»");
    message.files[3].danger = Some("это программа");
    desk.message(message);
    assert!(desk.see("viewer").is_none());
}

#[gpui_kit::test]
fn viewer_saves_to_the_computer(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let (message, photos) = five();
    show_all(&mut desk, &message, Delivery::Here);
    desk.click(frame(&photos[1]));
    desk.press("right");
    desk.settle();
    desk.orders();
    desk.click("viewer-save");
    let orders = desk.orders();
    let [
        Command::Save {
            file,
            name,
            folder: None,
            then: Then::Stay,
        },
    ] = &orders[..]
    else {
        panic!("it has to be saved");
    };
    assert!(*file == photos[2].hash && name == "3.jpg");
}

/// We cannot show films, but the computer can.
#[gpui_kit::test]
fn film_lies_among_the_pictures(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let game = film("игра.mp4", 86 * MB);
    let message = carrying(&game);
    show_all(&mut desk, &message, Delivery::Absent);
    assert_eq!(desk.label(pack(&message)).unwrap(), "Видео, 86 МБ");
    desk.click(frame(&game));
    assert!(fetched(&mut desk) == [game.hash]);
    tell(&mut desk, &game, Delivery::Here);
    desk.settle();
    desk.click(frame(&game));
    desk.settle();
    assert_eq!(desk.label("viewer").unwrap(), "Видео «игра.mp4»");
    assert!(asked(&mut desk).is_empty(), "it is not a picture");
    desk.click("viewer-play");
    assert!(matches!(
        desk.orders()[..],
        [Command::Save {
            then: Then::Open,
            ..
        }]
    ));

    let (mut both, _) = five();
    both.files.truncate(2);
    both.files.push(film("игра.mp4", 82 * MB));
    show_all(&mut desk, &both, Delivery::Absent);
    let label = desk.label(pack(&both)).unwrap();
    assert_eq!(label, "2 фото и 1 видео, 89 МБ");
}

/// The sender names the sizes.
#[gpui_kit::test]
fn strange_sizes_stay_in_the_frame(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.resize(720., 480.);
    let sizes = [None, Some((0, 0)), Some((100_000, 1)), Some((1, 100_000))];
    let (mut message, _) = five();
    message.files.truncate(4);
    for (file, pixels) in message.files.iter_mut().zip(sizes) {
        let shape = file.picture.as_mut().unwrap();
        shape.pixels = pixels;
    }
    let whole = message.clone();
    for some in [&whole.files[..], &whole.files[..1], &whole.files[3..]] {
        message.files = some.to_vec();
        show_all(&mut desk, &message, Delivery::Absent);
        let row = desk.see(id("message", message.id.0)).unwrap().bounds();
        assert!(f32::from(row.size.height) < 640., "{row:?}");
        for file in some {
            let place = desk.see(frame(file)).unwrap().bounds();
            assert!(place.left() >= row.left() && place.right() <= row.right());
            assert!(f32::from(place.size.width) >= 40.);
            assert!(f32::from(place.size.height) >= 40.);
        }
    }
}

#[gpui_kit::test]
fn picture_is_asked_for_once_and_shown(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let (sea, small) = picture("море.jpg", (3000, 2000));
    tell(&mut desk, &sea, Delivery::Here);
    desk.page(1, vec![carrying(&sea)], true);
    assert!(asked(&mut desk) == [small], "only the small one");
    desk.wait(200);
    assert!(asked(&mut desk).is_empty());
    assert!(desk.see(id("empty", sea.hash.0)).is_some());
    seen(&mut desk, small, Some(photo(300, 200)));
    assert!(desk.see(id("empty", sea.hash.0)).is_none());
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
fn picture_is_fetched_from_the_viewer_too(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let (message, photos) = five();
    show_all(&mut desk, &message, Delivery::Here);
    tell(&mut desk, &photos[1], Delivery::Absent);
    desk.click(frame(&photos[0]));
    desk.press("right");
    desk.settle();
    for none in ["viewer-save", "viewer-show"] {
        assert!(desk.see(none).is_none(), "there is nothing to save");
    }
    desk.orders();
    desk.click("viewer-fetch");
    assert!(fetched(&mut desk) == [photos[1].hash]);
}

fn stopped(desk: &mut Desk) -> Vec<BlobHash> {
    let orders = desk.orders().into_iter();
    let stopped = orders.filter_map(|order| match order {
        Command::Stop(hash) => Some(hash),
        _ => None,
    });
    stopped.collect()
}

#[gpui_kit::test]
fn file_on_its_way_can_be_called_off(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let film = file("фильм.mkv", 3 << 30);
    show(&mut desk, &film, Delivery::Absent);
    let stop = button("file-stop", &film);
    assert!(desk.see(stop.clone()).is_none());
    for delivery in [Delivery::Waiting, Delivery::Coming(MB)] {
        tell(&mut desk, &film, delivery);
        desk.click(stop.clone());
        assert!(stopped(&mut desk) == [film.hash]);
    }
    tell(&mut desk, &film, Delivery::Here);
    assert!(desk.see(stop.clone()).is_none());

    let banned = File {
        blocked: true,
        ..film
    };
    show(&mut desk, &banned, Delivery::Waiting);
    assert!(desk.see(stop).is_none());
}

/// One button comes in the place of the other, right under the mouse.
#[gpui_kit::test]
fn double_click_on_a_card_does_one_thing(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let film = file("фильм.mkv", 3 << 30);
    show(&mut desk, &film, Delivery::Absent);
    let at = |desk: &mut Desk, kind| {
        let button = desk.see(button(kind, &film)).unwrap();
        button.bounds().center()
    };
    let fetch = at(&mut desk, "file-fetch");
    desk.click_at(fetch, 2);
    assert!(desk.orders().is_empty(), "the second click is not a press");
    tell(&mut desk, &film, Delivery::Waiting);
    let stop = at(&mut desk, "file-stop");
    desk.click_at(stop, 2);
    assert!(desk.orders().is_empty());
}

#[gpui_kit::test]
fn pictures_on_their_way_can_be_called_off(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let (message, photos) = five();
    show_all(&mut desk, &message, Delivery::Absent);
    let stop = id("pack-stop", message.id.0);
    assert!(desk.see(stop.clone()).is_none());
    let all = photos.iter().map(|file| (file.hash, Delivery::Waiting));
    desk.hear(Update::Files(all.collect()));
    tell(&mut desk, &photos[0], Delivery::Here);
    tell(&mut desk, &photos[1], Delivery::Coming(MB));
    tell(&mut desk, &photos[2], Delivery::Absent);
    desk.click(stop.clone());
    let left = [1, 3, 4].map(|n: usize| photos[n].hash);
    assert!(stopped(&mut desk) == left, "what is here stays");
    for hash in left {
        desk.hear(Update::Files(vec![(hash, Delivery::Absent)]));
    }
    assert!(desk.see(stop).is_none());
    assert_eq!(desk.label(pack(&message)).unwrap(), "4 фото, 14 МБ");
}
