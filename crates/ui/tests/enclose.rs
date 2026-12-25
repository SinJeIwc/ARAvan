//! Files that the person sends.

mod common;

use std::io::Cursor;
use std::path::PathBuf;

use aravan_protocol::ChannelId;
use aravan_ui::link::{Command, Enclosure, Update};
use common::{Desk, channel_id, id, open_group, said};
use gpui_kit::component::input::Paste;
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

fn notices(desk: &mut Desk) -> usize {
    desk.at(|window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.notifications(cx).len()
    })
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
