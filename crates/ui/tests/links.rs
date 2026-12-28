//! How the friends are connected, how the internet is doing, and the log.

mod common;

use aravan_ui::link::{Check, Command, Path, Space, Update};
use common::{BORYA, Desk, VASYA, group, id, open, person, user};
use gpui_kit::TestAppContext;

fn open_tab(cx: &mut TestAppContext) -> Desk<'_> {
    let mut desk = open(cx);
    desk.resize(1500., 1200.);
    let mut group = group();
    group.people.push(person(VASYA, "Вася"));
    desk.hear(Update::Group(group));
    desk.page(1, vec![], true);
    desk.click("household");
    desk.settle();
    desk.orders();
    desk.click(("tab", 2usize));
    desk
}

fn asked(desk: &mut Desk) -> usize {
    let orders = desk.orders().into_iter();
    orders.filter(|it| matches!(it, Command::AskPaths)).count()
}

#[gpui_kit::test]
fn paths_are_asked_only_while_they_are_seen(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    assert_eq!(asked(&mut desk), 1, "at once");
    desk.wait(5_000);
    assert_eq!(asked(&mut desk), 2, "every two seconds");
    desk.click(("tab", 0usize));
    asked(&mut desk);
    desk.wait(5_000);
    assert_eq!(asked(&mut desk), 0, "another tab");

    desk.click(("tab", 2usize));
    assert_eq!(asked(&mut desk), 1);
    desk.click("close-household");
    asked(&mut desk);
    desk.wait(5_000);
    assert_eq!(asked(&mut desk), 0, "the panel is closed");
    desk.click("household");
    assert_eq!(asked(&mut desk), 1, "the tab is the same");
}

#[gpui_kit::test]
fn way_to_a_friend_is_shown(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    let way = |n| id("way", user(n).0);
    assert!(desk.see("nobody").is_none(), "it is not known yet");
    desk.hear(Update::Paths(vec![]));
    assert!(desk.see("nobody").is_some());
    let path = |n, direct, rtt_ms| Path {
        user: user(n),
        direct,
        rtt_ms,
    };
    let paths = vec![path(BORYA, true, Some(24)), path(VASYA, false, None)];
    desk.hear(Update::Paths(paths));
    assert!(desk.see("nobody").is_none());
    assert_eq!(desk.label(way(BORYA)).unwrap(), "Боря, напрямую, 24 мс");
    assert_eq!(desk.label(way(VASYA)).unwrap(), "Вася, через ретранслятор");
    desk.hear(Update::Paths(vec![path(BORYA, false, Some(180))]));
    let label = desk.label(way(BORYA)).unwrap();
    assert_eq!(label, "Боря, через ретранслятор, 180 мс");
    assert!(desk.see(way(VASYA)).is_none());
}

#[gpui_kit::test]
fn verdict_is_told(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    let checks = |desk: &mut Desk| {
        let orders = desk.orders().into_iter();
        let checks = orders.filter(|it| matches!(it, Command::CheckNetwork));
        checks.count()
    };
    assert_eq!(checks(&mut desk), 0, "only when the person wants it");
    desk.click("check-network");
    assert_eq!(checks(&mut desk), 1);
    desk.click("check-network");
    assert_eq!(checks(&mut desk), 0, "it is being checked already");
    assert!(desk.see("verdict").is_none());
    let check = |fits_a_node| Check {
        verdict: "Роутер строгий".into(),
        about: "Напрямую получится не со всеми.".into(),
        fits_a_node,
        details: vec![("IPv6".into(), "нет".into())],
    };
    desk.hear(Update::Network(check(false)));
    let label = desk.label("verdict").unwrap();
    assert_eq!(label, "Роутер строгий. Напрямую получится не со всеми.");
    assert_eq!(desk.label(("detail", 0usize)).unwrap(), "IPv6: нет");
    assert!(desk.see("fits-a-node").is_none());
    desk.click("check-network");
    assert_eq!(checks(&mut desk), 1, "once more");
    desk.hear(Update::Network(check(true)));
    assert!(desk.see("fits-a-node").is_some());
}

#[gpui_kit::test]
fn place_for_files_is_chosen(cx: &mut TestAppContext) {
    const GB: u64 = 1 << 30;
    let mut desk = open_tab(cx);
    let asks = |desk: &mut Desk| {
        let orders = desk.orders().into_iter();
        orders.filter(|it| matches!(it, Command::AskSpace)).count()
    };
    assert_eq!(asks(&mut desk), 1);
    assert!(desk.see("taken").is_none(), "it is not known yet");
    let space = |taken, limit| Update::Space(Space { taken, limit });
    desk.hear(space(GB * 3 / 2, 10 * GB));
    assert_eq!(desk.label("taken").unwrap(), "Сейчас занято 1,5 ГБ.");
    let given = |desk: &mut Desk| {
        let orders = desk.orders().into_iter();
        let given = orders.filter_map(|order| match order {
            Command::GiveSpace(bytes) => Some(bytes / GB),
            _ => None,
        });
        given.collect::<Vec<_>>()
    };
    desk.click(("space", 2usize));
    assert!(given(&mut desk).is_empty(), "it is ten already");
    desk.click(("space", 3usize));
    assert_eq!(given(&mut desk), [25]);
    // Somebody has chosen it in another way.
    desk.hear(space(0, 7 * GB));
    desk.click(("space", 2usize));
    assert_eq!(given(&mut desk), [10]);
}

#[gpui_kit::test]
fn log_is_saved(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    desk.orders();
    desk.click("save-log");
    let saved = |desk: &mut Desk| {
        let mut orders = desk.orders().into_iter();
        orders.any(|order| matches!(order, Command::SaveDiary))
    };
    assert!(saved(&mut desk));
}
