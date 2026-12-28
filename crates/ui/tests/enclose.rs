//! Files that the person sends.

mod common;

use std::io::Cursor;
use std::path::PathBuf;

use aravan_protocol::ChannelId;
use aravan_ui::link::{Command, Enclosure, Update};
use common::{Desk, channel_id, id, notices, open_group, said};
use gpui_kit::component::input::Paste;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    ClipboardEntry, ClipboardItem, ElementId, ExternalPaths, FileDropEvent, Image, ImageFormat,
    TestAppContext, VisualTestContext,
};

/// The message that went out: where, its number, its words and its files.
fn sent(desk: &mut Desk) -> (ChannelId, u64, String, Vec<Enclosure>) {
    let sent = desk.orders().into_iter().find_map(|order| match order {
        Command::Send {
            draft,
            channel,
            text,
            files,
            ..
        } => Some((channel, draft, text, files)),
        _ => None,
    });
    sent.expect("nothing was sent")
}

fn names(files: &[Enclosure]) -> Vec<String> {
    let names = files.iter().map(|file| match file {
        Enclosure::File(path) => path.to_str().unwrap().into(),
        Enclosure::Snapshot { name, .. } => name.clone(),
    });
    names.collect()
}

fn choose(desk: &mut Desk, files: &[&str]) {
    desk.click("attach");
    desk.cx.run_until_parked();
    let files = files.iter().map(PathBuf::from).collect();
    desk.cx.simulate_path_prompt_response(|options| {
        assert!(options.multiple && options.files && !options.directories);
        Some(files)
    });
    desk.settle();
}

fn drop_on_the_talk(desk: &mut Desk, files: &[&str]) {
    let position = desk.see("chat").unwrap().bounds().center();
    let paths = ExternalPaths(files.iter().map(PathBuf::from).collect());
    let mut window = VisualTestContext::from_window(desk.window, desk.cx);
    window.simulate_event(FileDropEvent::Entered { position, paths });
    window.simulate_event(FileDropEvent::Submit { position });
    desk.settle();
}

fn paste(desk: &mut Desk, entry: ClipboardEntry) {
    desk.at(|window, cx| {
        cx.write_to_clipboard(ClipboardItem {
            entries: vec![entry],
        });
        window.dispatch_action(Box::new(Paste), cx);
    });
    desk.settle();
}

fn files(names: &[&str]) -> ClipboardEntry {
    ClipboardEntry::ExternalPaths(ExternalPaths(names.iter().map(PathBuf::from).collect()))
}

fn nth(kind: &'static str, at: usize) -> ElementId {
    (kind, at).into()
}

/// The names over the field.
fn waiting(desk: &mut Desk) -> Vec<String> {
    (0..)
        .map_while(|at| desk.label(nth("attached", at)))
        .collect()
}

#[gpui_kit::test]
fn files_are_attached_and_sent(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    choose(&mut desk, &["C:/фото/море.jpg"]);
    drop_on_the_talk(&mut desk, &["C:/карта.pdf", "C:/песня.mp3"]);
    paste(&mut desk, files(&["C:/список.txt"]));
    let all = ["море.jpg", "карта.pdf", "песня.mp3", "список.txt"];
    assert_eq!(waiting(&mut desk), all);
    assert_eq!(desk.field(), "", "the names are not typed");
    desk.press("enter");
    let (channel, _, text, files) = sent(&mut desk);
    assert!(channel == channel_id(1));
    assert_eq!(text, "", "a file needs no words");
    let paths = [
        "C:/фото/море.jpg",
        "C:/карта.pdf",
        "C:/песня.mp3",
        "C:/список.txt",
    ];
    assert_eq!(names(&files), paths);
    assert!(waiting(&mut desk).is_empty());
    desk.press("enter");
    assert!(desk.orders().is_empty(), "there is nothing more to send");
}

#[gpui_kit::test]
fn attached_file_can_be_taken_back(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    drop_on_the_talk(&mut desk, &["C:/а.txt", "C:/б.txt", "C:/в.txt"]);
    desk.click(nth("detach", 1));
    assert_eq!(waiting(&mut desk), ["а.txt", "в.txt"]);
    desk.write("держи");
    desk.click("send");
    let (_, _, text, files) = sent(&mut desk);
    assert_eq!((&*text, names(&files).len()), ("держи", 2));
}

/// Whoever sends it may not know what has got onto their computer.
#[gpui_kit::test]
fn false_picture_is_told_to_the_sender(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    choose(&mut desk, &["C:/фото/котик.jpg", "C:/фото/дача.jpg"]);
    let orders = desk.orders().into_iter();
    let looked: Vec<_> = orders
        .filter_map(|order| match order {
            Command::LookInside(path) => Some(path),
            _ => None,
        })
        .collect();
    assert_eq!(
        looked,
        ["C:/фото/котик.jpg", "C:/фото/дача.jpg"].map(PathBuf::from)
    );
    desk.hear(Update::Disguised {
        path: looked[0].clone(),
        danger: "это программа",
    });
    assert_eq!(
        desk.label(nth("attached", 0)).unwrap(),
        "котик.jpg, на самом деле это программа"
    );
    assert_eq!(desk.label(nth("attached", 1)).unwrap(), "дача.jpg");
    assert!(desk.see(nth("disguised", 1)).is_none());
    desk.click(nth("disguised", 0));
    desk.settle();
    let why = desk.label("hint").expect("nothing is explained");
    assert!(why.contains("вирус"), "{why}");
}

#[gpui_kit::test]
fn files_wait_with_their_channel(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    drop_on_the_talk(&mut desk, &["C:/а.txt"]);
    // The question is still open when the person goes to another channel.
    desk.click("attach");
    desk.cx.run_until_parked();
    desk.click(id("channel", [2; 32]));
    desk.page(2, vec![], true);
    assert!(waiting(&mut desk).is_empty());
    desk.cx
        .simulate_path_prompt_response(|_| Some(vec!["C:/б.txt".into()]));
    desk.settle();
    assert!(waiting(&mut desk).is_empty());
    desk.click(id("channel", [1; 32]));
    desk.page(1, vec![], true);
    assert_eq!(waiting(&mut desk), ["а.txt", "б.txt"]);
}

#[gpui_kit::test]
fn refused_files_come_back(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    drop_on_the_talk(&mut desk, &["C:/фильм.mkv"]);
    desk.write("смотри");
    desk.press("enter");
    let (_, draft, ..) = sent(&mut desk);
    assert!(desk.sees_label("Готовлю файлы"));
    desk.write("и это");
    drop_on_the_talk(&mut desk, &["C:/ещё.txt"]);
    assert_eq!(waiting(&mut desk), ["ещё.txt"]);
    desk.hear(Update::Failed {
        draft: Some(draft),
        text: "На диске нет места".into(),
    });
    assert!(!desk.sees_label("Готовлю файлы"));
    assert_eq!(desk.field(), "смотри\nи это");
    assert_eq!(waiting(&mut desk), ["фильм.mkv", "ещё.txt"]);

    desk.press("enter");
    let (_, draft, ..) = sent(&mut desk);
    desk.hear(Update::Sent { draft });
    assert!(!desk.sees_label("Готовлю файлы"));
    assert!(waiting(&mut desk).is_empty());
}

fn fail(desk: &mut Desk, draft: u64) {
    desk.hear(Update::Failed {
        draft: Some(draft),
        text: "На диске нет места".into(),
    });
}

/// The film fails while an old message is being corrected.
fn fail_while_correcting(cx: &mut TestAppContext, is_elsewhere: bool) {
    let mut desk = open_group(cx);
    let old = said(common::ME, 0, "превет");
    let film = said(common::BORYA, 5, "а фильм?");
    desk.page(1, vec![old.clone(), film.clone()], true);
    desk.hover(id("message", film.id.0));
    desk.click(id("reply", film.id.0));
    desk.write("смотри");
    drop_on_the_talk(&mut desk, &["C:/фильм.mkv"]);
    desk.press("enter");
    let (_, draft, ..) = sent(&mut desk);
    desk.press("up");
    desk.write("!");
    assert_eq!(desk.field(), "превет!");
    if is_elsewhere {
        desk.click(id("channel", [2; 32]));
    }
    fail(&mut desk, draft);
    assert_eq!(notices(&mut desk), 1);
    if is_elsewhere {
        desk.click(id("channel", [1; 32]));
        desk.page(1, vec![old.clone(), film.clone()], true);
        desk.orders();
    }
    assert_eq!(desk.field(), "превет!");
    assert!(desk.sees_label("Исправляешь сообщение"));
    desk.press("enter");
    let corrected = desk.orders().into_iter().find_map(|order| match order {
        Command::Edit { id, text, .. } => Some((id, text)),
        Command::Send { .. } => panic!("a new message instead"),
        _ => None,
    });
    assert!(corrected == Some((old.id, "превет!".into())));
    assert_eq!(desk.field(), "смотри");
    assert!(desk.sees_label("Отвечаешь: Боря"));
    assert_eq!(waiting(&mut desk), ["фильм.mkv"]);
}

#[gpui_kit::test]
fn correction_and_draft_survive_a_failure(cx: &mut TestAppContext) {
    fail_while_correcting(cx, false);
}

#[gpui_kit::test]
fn correction_left_in_a_channel_survives_a_failure(cx: &mut TestAppContext) {
    fail_while_correcting(cx, true);
}

#[gpui_kit::test]
fn failed_correction_does_not_push_out_the_next_one(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let messages = vec![said(common::ME, 0, "раз"), said(common::ME, 5, "два")];
    desk.page(1, messages.clone(), true);
    desk.click_label("Сообщение");
    desk.write("черновик");
    let edit = |desk: &mut Desk, n: usize| {
        let message = messages[n].id.0;
        desk.hover(id("message", message));
        desk.click(id("more", message));
        desk.click_label("Исправить");
        desk.write("!");
    };
    edit(&mut desk, 0);
    desk.press("enter");
    let draft = desk.orders().into_iter().find_map(|order| match order {
        Command::Edit { draft, .. } => Some(draft),
        _ => None,
    });
    edit(&mut desk, 1);
    fail(&mut desk, draft.unwrap());
    let mut corrected = vec![];
    for _ in 0..2 {
        corrected.push(desk.field());
        desk.press("enter");
    }
    corrected.sort();
    assert_eq!(corrected, ["два!", "раз!"]);
    let is_edit = |order: &Command| matches!(order, Command::Edit { .. });
    assert_eq!(
        desk.orders().iter().filter(|order| is_edit(order)).count(),
        2
    );
    assert_eq!(desk.field(), "черновик");
}

#[gpui_kit::test]
fn eleventh_file_is_refused(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let many: Vec<_> = (0..12).map(|n| format!("C:/{n}.txt")).collect();
    let many: Vec<_> = many.iter().map(|name| &**name).collect();
    drop_on_the_talk(&mut desk, &many);
    assert_eq!(waiting(&mut desk).len(), 10);
    assert_eq!(notices(&mut desk), 1);
    // Ten came back, and there are new ones.
    desk.press("enter");
    let (_, draft, ..) = sent(&mut desk);
    drop_on_the_talk(&mut desk, &["C:/ещё.txt"]);
    desk.hear(Update::Failed {
        draft: Some(draft),
        text: "Не вышло".into(),
    });
    assert_eq!(waiting(&mut desk).len(), 11, "nothing is lost");
    desk.orders();
    desk.press("enter");
    assert!(desk.orders().is_empty());
    desk.click(nth("detach", 0));
    desk.press("enter");
    assert_eq!(sent(&mut desk).3.len(), 10);
}

#[gpui_kit::test]
fn pasted_text_is_still_text(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let text = ClipboardItem::new_string("просто слова".into());
    paste(&mut desk, text.entries[0].clone());
    assert_eq!(desk.field(), "просто слова");
    assert!(waiting(&mut desk).is_empty());
}

fn picture(format: image::ImageFormat) -> Vec<u8> {
    let mut bytes = vec![];
    image::RgbImage::from_pixel(40, 30, image::Rgb([200, 90, 40]))
        .write_to(&mut Cursor::new(&mut bytes), format)
        .unwrap();
    bytes
}

#[gpui_kit::test]
fn pasted_picture_becomes_a_snapshot(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let copied = |format, bytes| ClipboardEntry::Image(Image::from_bytes(format, bytes));
    let bmp = picture(image::ImageFormat::Bmp);
    paste(&mut desk, copied(ImageFormat::Bmp, bmp));
    let waits = waiting(&mut desk);
    assert!(waits[0].starts_with("Снимок 20") && waits[0].ends_with(".png"));
    assert!(!waits[0].contains(':'), "it has to be a name for a file");
    desk.press("enter");
    let (_, _, _, files) = sent(&mut desk);
    let Enclosure::Snapshot { png, .. } = &files[0] else {
        panic!("it has never been a file");
    };
    let read = image::load_from_memory_with_format(png, image::ImageFormat::Png).unwrap();
    assert_eq!((read.width(), read.height()), (40, 30));

    paste(&mut desk, copied(ImageFormat::Png, b"not a picture".into()));
    assert!(waiting(&mut desk).is_empty());
    assert_eq!(notices(&mut desk), 1);
}

/// A picture of a large screen is not ready at once.
fn paste_and_send_at_once(desk: &mut Desk, bytes: Vec<u8>) {
    let image = Image::from_bytes(ImageFormat::Png, bytes);
    desk.at(|window, cx| {
        window.input("смотри", cx);
        cx.write_to_clipboard(ClipboardItem {
            entries: vec![ClipboardEntry::Image(image)],
        });
    });
    desk.meanwhile(|window, cx| window.dispatch_action(Box::new(Paste), cx));
    desk.meanwhile(|window, cx| window.press("enter", cx));
}

#[gpui_kit::test]
fn message_waits_for_its_snapshot(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click_label("Сообщение");
    paste_and_send_at_once(&mut desk, picture(image::ImageFormat::Png));
    let (channel, draft, text, files) = sent(&mut desk);
    assert!(channel == channel_id(1));
    assert_eq!(text, "смотри");
    let [Enclosure::Snapshot { png, .. }] = &files[..] else {
        panic!("without the picture");
    };
    assert!(image::load_from_memory(png).is_ok());
    assert!(desk.field().is_empty() && waiting(&mut desk).is_empty());
    assert!(desk.orders().is_empty(), "sent once");
    // It can still come back.
    fail(&mut desk, draft);
    assert_eq!(desk.field(), "смотри");
    assert_eq!(waiting(&mut desk).len(), 1);
}

#[gpui_kit::test]
fn message_comes_back_without_a_broken_snapshot(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click_label("Сообщение");
    paste_and_send_at_once(&mut desk, b"not a picture".into());
    desk.settle();
    assert!(desk.orders().is_empty(), "the words alone make no sense");
    assert_eq!(desk.field(), "смотри");
    assert!(waiting(&mut desk).is_empty());
    assert!(!desk.sees_label("Готовлю файлы"));
}

#[gpui_kit::test]
fn files_wait_while_a_message_is_corrected(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.page(1, vec![said(common::ME, 0, "превет")], true);
    drop_on_the_talk(&mut desk, &["C:/а.txt"]);
    // The arrow up is only for an empty field, and this one has a file.
    desk.press("up");
    assert_eq!(desk.field(), "");
    desk.click(nth("detach", 0));
    desk.press("up");
    assert_eq!(desk.field(), "превет");
    drop_on_the_talk(&mut desk, &["C:/а.txt"]);
    assert!(waiting(&mut desk).is_empty());
    assert_eq!(notices(&mut desk), 1);
}

#[gpui_kit::test]
fn attached_picture_is_seen(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("море.png");
    std::fs::write(&path, picture(image::ImageFormat::Png)).unwrap();
    let lie = folder.path().join("ложь.png");
    std::fs::write(&lie, "not a picture").unwrap();
    let mut desk = open_group(cx);
    drop_on_the_talk(&mut desk, &[path.to_str().unwrap(), lie.to_str().unwrap()]);
    assert!(desk.see(nth("attached-picture", 0)).is_some());
    assert!(desk.see(nth("attached-picture", 1)).is_none());
    assert_eq!(waiting(&mut desk).len(), 2);
}
