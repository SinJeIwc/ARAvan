//! A new version of the program.

mod common;

use aravan_ui::link::{Command, News, Step, Update};
use aravan_ui::words::news as say;
use common::{Desk, ME, open, open_group, open_rooms, seat, tab, voice};
use gpui_kit::TestAppContext;

fn news(step: Step) -> Update {
    Update::News(News {
        version: "0.2.0".into(),
        about: "Верблюды научились петь.\n\n- Песни\n- Танцы".into(),
        step,
    })
}

fn orders(desk: &mut Desk) -> (usize, usize, usize) {
    let orders = desk.orders();
    let count = |is: fn(&Command) -> bool| orders.iter().filter(|order| is(order)).count();
    (
        count(|order| matches!(order, Command::FetchNews)),
        count(|order| matches!(order, Command::Restart)),
        count(|order| matches!(order, Command::ReleasePage)),
    )
}

#[gpui_kit::test]
fn news_waits_in_the_bar(cx: &mut TestAppContext) {
    let mut desk = open(cx);
    assert!(desk.see("news").is_none());
    desk.hear(news(Step::Offered));
    // Nothing jumps out at the person.
    assert_eq!(desk.label("news").as_deref(), Some("Вышла версия 0.2.0"));
    assert!(desk.see("fetch-news").is_none());
    assert!(!desk.sees_label("Песни"));
    desk.hear(Update::Outside {
        trouble: None,
        has_group: false,
    });
    desk.settle();
    assert!(desk.see("news").is_some());
}

#[gpui_kit::test]
fn person_decides(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.hear(news(Step::Offered));
    desk.click("news");
    desk.settle();
    for said in ["Верблюды научились петь.", "Песни", "Танцы"] {
        assert!(desk.sees_label(said), "{said}");
    }
    desk.click("not-now");
    desk.settle();
    assert!(desk.see("fetch-news").is_none());
    assert_eq!(orders(&mut desk), (0, 0, 0));
    // It is still there for whenever they like.
    desk.click("news");
    desk.settle();
    desk.click("fetch-news");
    desk.settle();
    assert!(desk.see("fetch-news").is_none());
    assert_eq!(orders(&mut desk), (1, 0, 0));

    desk.hear(news(Step::Coming(40)));
    assert_eq!(desk.label("news").as_deref(), Some("Скачиваю: 40 %"));
    desk.click("news");
    desk.settle();
    assert!(desk.see("fetch-news").is_none());
    assert_eq!(orders(&mut desk), (0, 0, 0));
    desk.press("escape");
    desk.settle();

    desk.hear(news(Step::Ready));
    assert_eq!(desk.label("news").as_deref(), Some(say::RESTART));
    desk.click("news");
    assert_eq!(orders(&mut desk), (0, 1, 0));
}

#[gpui_kit::test]
fn call_is_not_torn_without_a_word(cx: &mut TestAppContext) {
    let mut desk = open_rooms(cx);
    desk.hear(Update::Voice(voice(vec![seat(3, ME)])));
    desk.hear(news(Step::Ready));
    desk.click("news");
    desk.settle();
    assert_eq!(orders(&mut desk), (0, 0, 0));
    assert!(desk.sees_label(say::TEAR_THE_CALL));
    desk.click_label(say::NOT_NOW);
    desk.settle();
    assert_eq!(orders(&mut desk), (0, 0, 0));
    desk.click("news");
    desk.settle();
    desk.click("ok");
    assert_eq!(orders(&mut desk), (0, 1, 0));
}

/// Drafts live only in the window.
#[gpui_kit::test]
fn half_a_message_is_not_lost_without_a_word(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.hear(news(Step::Ready));
    desk.write("Приду в во");
    desk.click("news");
    desk.settle();
    assert_eq!(orders(&mut desk), (0, 0, 0));
    assert!(desk.sees_label(say::RESTART_NOW));
    desk.click_label(say::NOT_NOW);
    desk.settle();
    assert_eq!(desk.field(), "Приду в во");
    desk.press("enter");
    desk.settle();
    let sent = desk.orders().into_iter().find_map(|order| match order {
        Command::Send { draft, .. } => Some(draft),
        _ => None,
    });
    desk.hear(Update::Sent {
        draft: sent.unwrap(),
    });
    desk.click("news");
    assert_eq!(orders(&mut desk), (0, 1, 0));
}

#[gpui_kit::test]
fn nothing_can_be_pressed_while_it_changes(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.hear(news(Step::Changing));
    assert_eq!(desk.label("news").as_deref(), Some(say::CHANGING));
    desk.click("news");
    desk.settle();
    assert_eq!(orders(&mut desk), (0, 0, 0));
    assert!(!desk.sees_label("Песни"));
}

#[gpui_kit::test]
fn where_it_cannot_renew_itself_it_opens_the_page(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.hear(news(Step::ByHand));
    desk.click("news");
    desk.settle();
    assert!(desk.see("fetch-news").is_none());
    desk.click("release-page");
    assert_eq!(orders(&mut desk), (0, 0, 1));
}

#[gpui_kit::test]
fn version_can_be_told_to_whoever_repairs_it(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.hear(Update::Version("0.1.0".into()));
    desk.open_tab(tab::ABOUT);
    assert!(desk.sees_label("ARAvan 0.1.0"));
}

/// It lives only in the window too.
#[gpui_kit::test]
fn unsaved_profile_is_not_lost_without_a_word(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.hear(news(Step::Ready));
    desk.open_tab(tab::ME);
    desk.click("own-name");
    desk.write("!");
    desk.click("news");
    desk.settle();
    assert_eq!(orders(&mut desk), (0, 0, 0));
    assert!(desk.sees_label(say::RESTART_NOW));
}
