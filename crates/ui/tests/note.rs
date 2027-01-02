//! Saying a message out loud instead of writing it.

mod common;

use aravan_ui::link::{Command, LONGEST_NOTE, Update};
use common::{Desk, open_group};
use gpui_kit::TestAppContext;

/// The program answers a press: the microphone opened, or it did not.
fn began(desk: &mut Desk, going: bool) {
    desk.hear(Update::Note(going));
}

#[gpui_kit::test]
fn a_press_asks_for_the_microphone(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    assert!(desk.see("record").is_some(), "the button is by the field");
    desk.orders();
    desk.click("record");
    let asked = desk.orders();
    assert!(
        asked.iter().any(|order| matches!(order, Command::Record)),
        "the program was asked to open the microphone"
    );
    // Nothing is said to be recording until the program says it is: the
    // microphone may well refuse.
    assert!(desk.see("drop-note").is_none());
}

#[gpui_kit::test]
fn while_it_goes_on_the_field_gives_way_to_it(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click("record");
    began(&mut desk, true);
    assert!(desk.see("drop-note").is_some(), "it can be thrown away");
    assert!(desk.see("record").is_none(), "one note at a time");
    assert!(!desk.sees_label("Сообщение"), "the field stepped aside");
}

#[gpui_kit::test]
fn what_was_said_goes_where_the_message_would_have_gone(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click("record");
    began(&mut desk, true);
    desk.orders();
    desk.click("send");
    let sent = desk.orders().into_iter().find_map(|order| match order {
        Command::SendNote { channel, .. } => Some(channel),
        _ => None,
    });
    assert!(sent.is_some(), "the note was sent into the channel");
    assert!(desk.see("record").is_some(), "the field is back");
}

#[gpui_kit::test]
fn a_note_can_be_thrown_away(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click("record");
    began(&mut desk, true);
    desk.orders();
    desk.click("drop-note");
    let orders = desk.orders();
    assert!(orders.iter().any(|o| matches!(o, Command::DropNote)));
    assert!(
        !orders.iter().any(|o| matches!(o, Command::SendNote { .. })),
        "nothing was sent"
    );
    assert!(desk.see("record").is_some(), "the field is back");
}

/// Pressing a button that does nothing, with no word about why, is the worst
/// thing the window can do to somebody.
#[gpui_kit::test]
fn a_microphone_that_is_busy_says_so(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click("record");
    began(&mut desk, false);
    assert!(desk.see("drop-note").is_none(), "nothing is being recorded");
    assert!(
        desk.sees_label("Пока ты в комнате, записать нельзя: микрофон занят разговором. Там можно просто сказать."),
        "and the person is told why"
    );
}

/// A note that has grown as long as a note may be used to send itself. A
/// person who walked away from the computer would have had five minutes of
/// their room go to their friends, and nobody asked for that.
#[gpui_kit::test]
fn a_note_that_is_long_enough_waits_instead_of_leaving(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click("record");
    began(&mut desk, true);
    desk.orders();
    desk.hear(Update::NoteHeld(LONGEST_NOTE));
    let orders = desk.orders();
    assert!(
        !orders
            .iter()
            .any(|order| matches!(order, Command::SendNote { .. })),
        "nothing left on its own"
    );
    assert!(
        desk.see("drop-note").is_some(),
        "the row stays, so the person can see and drop it"
    );
    assert!(desk.see("record").is_none(), "one note at a time");
}

/// What was said is not lost: the person presses send, and it goes.
#[gpui_kit::test]
fn a_note_that_waited_is_still_sent_by_hand(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click("record");
    began(&mut desk, true);
    desk.hear(Update::NoteHeld(LONGEST_NOTE));
    desk.orders();
    desk.click("send");
    assert!(
        desk.orders()
            .iter()
            .any(|order| matches!(order, Command::SendNote { .. })),
        "the press sent it"
    );
}

/// Nothing was said into it, so there is nothing to wait for and the field
/// comes back.
#[gpui_kit::test]
fn an_empty_note_that_ends_leaves_no_row(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click("record");
    began(&mut desk, true);
    began(&mut desk, false);
    assert!(desk.see("drop-note").is_none(), "the row is gone");
    assert!(desk.see("record").is_some(), "the button is back");
}
