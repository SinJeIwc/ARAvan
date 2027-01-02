//! The bot: the summary of a day and the answers to questions from the field.

mod common;

use aravan_ui::link::{Command, Said, Update};
use aravan_ui::words::bot as say;
use common::{BORYA, channel_id, open_group, said};
use gpui_kit::TestAppContext;

#[gpui_kit::test]
fn the_day_is_summed_up_by_the_button(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click_label("Сводка дня");
    let orders = desk.orders();
    let [Command::SumUpTheDay(channel)] = orders[..] else {
        panic!("not asked: {}", orders.len());
    };
    assert_eq!(channel, channel_id(1));
    // Thinking takes seconds, and the person can see that it has begun.
    assert!(desk.sees_label("Думаю…"), "nothing is said about waiting");

    desk.hear(Update::Bot(Said::Answer("Говорили про кино.".into())));
    assert!(desk.sees_label("Говорили про кино."));
    assert!(!desk.sees_label("Думаю…"));
    // Nobody must take a retelling for the words of a friend.
    assert!(desk.sees_label(say::ONLY_YOURS));
}

#[gpui_kit::test]
fn a_question_from_the_field_never_becomes_a_message(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click_label("Сообщение");
    desk.write("/bot  о чём спорили вчера? ");
    desk.press("enter");
    let orders = desk.orders();
    let [Command::AskBot { channel, question }] = &orders[..] else {
        panic!("not asked: {} orders", orders.len());
    };
    assert_eq!(*channel, channel_id(1));
    assert_eq!(question, "о чём спорили вчера?");
    // The field is empty again, and friends have heard nothing.
    assert_eq!(desk.field(), "");
    assert!(
        desk.sees_label("/bot о чём спорили вчера?"),
        "the question is shown"
    );

    desk.hear(Update::Bot(Said::Answer("О палатке.".into())));
    assert!(desk.sees_label("О палатке."));
}

#[gpui_kit::test]
fn the_command_alone_tells_what_the_bot_is_for(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click_label("Сообщение");
    desk.write("/bot");
    desk.press("enter");
    // The model is not bothered with a question that nobody asked.
    assert!(desk.orders().is_empty(), "something was sent all the same");
    assert!(desk.sees_label(say::ASK_SOMETHING));
    assert_eq!(desk.field(), "");
}

#[gpui_kit::test]
fn a_word_that_only_looks_like_the_command_is_a_message(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click_label("Сообщение");
    desk.write("/botanist уже идёт");
    desk.press("enter");
    let orders = desk.orders();
    let [Command::Send { text, .. }] = &orders[..] else {
        panic!("not sent: {} orders", orders.len());
    };
    assert_eq!(text, "/botanist уже идёт");
}

#[gpui_kit::test]
fn a_trouble_with_the_model_is_shown_and_nothing_else_breaks(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click_label("Сводка дня");
    desk.orders();
    let silent = "Модель на этом компьютере молчит.";
    desk.hear(Update::Bot(Said::Trouble(silent.into())));
    assert!(desk.sees_label(silent));
    // Under a trouble there is nothing to take for a message.
    assert!(!desk.sees_label(say::ONLY_YOURS));

    // And the channel goes on living.
    desk.message(said(BORYA, 5, "а я и не заметил"));
    assert!(desk.sees_label("Боря: а я и не заметил"));
    desk.click_label("Сообщение");
    desk.write("ну и ладно");
    desk.press("enter");
    let orders = desk.orders();
    assert!(matches!(&orders[..], [Command::Send { text, .. }] if text == "ну и ладно"));
}

#[gpui_kit::test]
fn the_note_is_put_away_and_nothing_of_it_is_kept(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click_label("Сводка дня");
    desk.orders();
    desk.hear(Update::Bot(Said::Answer("Говорили про кино.".into())));
    desk.click_label("Убрать");
    assert!(!desk.sees_label("Говорили про кино."));
    assert!(matches!(desk.orders()[..], [Command::ForgetBot]));

    // Escape puts it away as well.
    desk.click_label("Сводка дня");
    desk.orders();
    desk.hear(Update::Bot(Said::Answer("И про палатку.".into())));
    desk.press("escape");
    assert!(!desk.sees_label("И про палатку."));
    assert!(matches!(desk.orders()[..], [Command::ForgetBot]));
}

/// The answer is about one channel, and in another it would only mislead.
#[gpui_kit::test]
fn the_answer_stays_in_its_own_channel(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.click_label("Сводка дня");
    desk.orders();
    desk.hear(Update::Bot(Said::Answer("Говорили про кино.".into())));
    assert!(desk.sees_label("Говорили про кино."));

    desk.hear(Update::Show(channel_id(2)));
    desk.page(2, vec![], true);
    assert!(
        !desk.sees_label("Говорили про кино."),
        "shown in another channel"
    );
    desk.hear(Update::Show(channel_id(1)));
    desk.page(1, vec![], true);
    assert!(desk.sees_label("Говорили про кино."), "lost at home");
}
