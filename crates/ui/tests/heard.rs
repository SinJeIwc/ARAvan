//! Reading a voice note instead of listening to it.

mod common;

use aravan_protocol::BlobHash;
use aravan_ui::link::{Command, Delivery, File, Heard, Message, Update};
use common::{BORYA, Desk, id, open_group, said};
use gpui_kit::{ElementId, TestAppContext};

fn note() -> File {
    File {
        hash: BlobHash::of(b"the note"),
        name: "голосовое 12с.ogg".into(),
        size: 36_000,
        picture: None,
        danger: None,
        pretends: false,
        blocked: false,
        voice: true,
    }
}

fn button(kind: &'static str) -> ElementId {
    id(kind, note().hash.0)
}

/// A note that has come, in the chat.
fn came(desk: &mut Desk, file: File) {
    let message = Message {
        files: vec![file.clone()],
        ..said(BORYA, 0, "")
    };
    desk.hear(Update::Files(vec![(file.hash, Delivery::Here)]));
    desk.page(1, vec![message], true);
    desk.orders();
}

fn heard(desk: &mut Desk, said: Heard) {
    desk.hear(Update::Heard {
        file: note().hash,
        said,
    });
}

#[gpui_kit::test]
fn a_note_can_be_read_instead_of_listened_to(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    came(&mut desk, note());
    desk.click(button("hear"));
    let asked = desk.orders();
    let hash = note().hash;
    assert!(
        asked
            .iter()
            .any(|o| matches!(o, Command::Hear(file) if *file == hash)),
        "the program was asked what is said in it"
    );
}

/// An ordinary file has nothing to read out.
#[gpui_kit::test]
fn nothing_is_offered_for_a_file_that_is_not_a_note(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    came(
        &mut desk,
        File {
            name: "карта.pdf".into(),
            voice: false,
            ..note()
        },
    );
    assert!(desk.see(button("hear")).is_none());
}

/// Minutes of waiting with nothing on the screen look like a broken program.
#[gpui_kit::test]
fn while_it_goes_on_it_is_seen_and_can_be_called_off(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    came(&mut desk, note());
    heard(&mut desk, Heard::Going);
    assert!(desk.sees_label("Расшифровываю…"));
    assert!(desk.see(button("hear")).is_none(), "one at a time");
    desk.click(button("note-stop"));
    let hash = note().hash;
    let asked = desk.orders();
    assert!(
        asked
            .iter()
            .any(|o| matches!(o, Command::StopHearing(f) if *f == hash)),
        "the program was told that it is not needed"
    );
    heard(&mut desk, Heard::No);
    assert!(desk.see(button("hear")).is_some(), "and can be asked again");
}

#[gpui_kit::test]
fn what_was_said_stands_under_the_note(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    came(&mut desk, note());
    heard(&mut desk, Heard::Said("привет, я опоздаю".into()));
    assert_eq!(
        desk.label(id("heard", note().hash.0)).as_deref(),
        Some("привет, я опоздаю")
    );
    assert!(
        desk.sees_label("Расшифровка"),
        "and it is clear that a computer wrote it, not a friend"
    );
    assert!(
        desk.see(button("hear")).is_none(),
        "there is nothing to ask"
    );
}

/// A button that is pressed and does nothing is the worst thing the window
/// can do to somebody, so it says what is missing instead.
#[gpui_kit::test]
fn a_computer_with_nothing_to_read_it_with_says_what_is_needed(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    came(&mut desk, note());
    desk.click(button("hear"));
    heard(&mut desk, Heard::Never);
    assert!(desk.sees_label(
        "Расшифровывать нечем. Нужна программа whisper: она ставится отдельно и работает на \
         твоём компьютере, в интернет ничего не уходит. Как её поставить, написано в \
         docs/guides/speech.md."
    ));
    assert!(desk.see(button("hear")).is_none(), "asking again is no use");
}

#[gpui_kit::test]
fn one_that_did_not_work_can_be_tried_again(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    came(&mut desk, note());
    heard(&mut desk, Heard::Failed);
    assert!(desk.sees_label("Не получилось разобрать, что здесь сказано."));
    desk.orders();
    desk.click(button("hear"));
    let hash = note().hash;
    let asked = desk.orders();
    assert!(
        asked
            .iter()
            .any(|o| matches!(o, Command::Hear(f) if *f == hash))
    );
}
