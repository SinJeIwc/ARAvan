//! The tab where the group is looked after.

mod common;

use aravan_protocol::{EventId, Right, Rights, Role};
use aravan_ui::link::{Command, Decision, Group, Invite, Question, Standing, Update};
use common::{BORYA, Desk, ME, VASYA, id, led_by_me, open, open_group, person, tab, user};
use gpui_kit::{ElementId, TestAppContext};

const DAY: u64 = 24 * 3_600_000;
/// On the card of a friend, in a group without roles of its own.
const NO_ROLE: (&str, usize) = ("friend-role", 0);
const ADMIN: (&str, usize) = ("friend-role", 1);

fn friend(n: u8) -> ElementId {
    id("friend", [n; 32])
}

fn card(n: u8) -> ElementId {
    id("card", [n; 32])
}

/// Anya and Borya are admins, and Anya has been one for longer.
fn with_admins() -> Group {
    let mut group = led_by_me();
    group.people[1].role = Role::Admin;
    group.people.push(person(VASYA, "Вася"));
    for person in &mut group.people {
        person.is_under_us = person.id != user(ME);
    }
    group
}

/// Somebody has taken it from Anya.
fn without_my_crown() -> Group {
    let mut group = with_admins();
    group.people[0].role = Role::Member;
    group.can = Rights::OF_EVERYONE;
    for person in &mut group.people {
        person.is_under_us = false;
    }
    group
}

/// Anya looks at the card of this person.
fn open_card(cx: &mut TestAppContext, group: Group, n: u8) -> Desk<'_> {
    let mut desk = open(cx);
    desk.resize(1500., 1200.);
    desk.hear(Update::Group(group));
    desk.page(1, vec![], true);
    desk.click(friend(n));
    desk.settle();
    assert!(desk.see(card(n)).is_some(), "the card is not open");
    desk.orders();
    desk
}

fn decision(n: u8, what: &str) -> Decision {
    Decision {
        id: EventId([n; 32]),
        ago_ms: u64::from(n) * DAY,
        what: what.into(),
    }
}

#[gpui_kit::test]
fn friend_opens_the_card(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    // Some click twice everywhere, and then there is a tab where the friend was.
    desk.double_click(friend(BORYA));
    desk.settle();
    assert!(desk.see("friends-tab").is_some());
    assert!(desk.see(card(BORYA)).is_some());
    desk.click(id("person", [ME; 32]));
    assert!(desk.see(card(BORYA)).is_none(), "one at a time");
    assert!(desk.see(card(ME)).is_some());
    desk.click(id("person", [ME; 32]));
    assert!(desk.see(card(ME)).is_none());
    desk.press("escape");
    desk.settle();
    assert!(desk.see("friends-tab").is_none());

    desk.open_tab(tab::FRIENDS);
    assert!(desk.see("friends-tab").is_some());
    assert!(desk.see(card(BORYA)).is_none(), "nobody was asked about");
}

#[gpui_kit::test]
fn admin_decides_about_a_friend(cx: &mut TestAppContext) {
    let mut desk = open_card(cx, with_admins(), VASYA);
    desk.click("suspend");
    let orders = desk.orders();
    assert!(
        matches!(orders[..], [Command::Suspend { user: u, suspended: true }] if u == user(VASYA))
    );

    desk.click("remove");
    assert!(desk.orders().is_empty(), "it asks first");
    desk.press("escape");
    assert!(desk.orders().is_empty());
    desk.click("remove");
    desk.click_label("Убрать");
    let orders = desk.orders();
    assert!(matches!(orders[..], [Command::Remove(u)] if u == user(VASYA)));

    let mut suspended = with_admins();
    suspended.people[2].suspended = true;
    desk.hear(Update::Group(suspended));
    desk.orders();
    // There is nothing but having no role.
    assert!(desk.see(NO_ROLE).is_some());
    assert!(desk.see(ADMIN).is_none(), "the group would not accept it");
    desk.click("suspend");
    let orders = desk.orders();
    assert!(matches!(
        orders[..],
        [Command::Suspend {
            suspended: false,
            ..
        }]
    ));

    desk.click(id("person", [BORYA; 32]));
    desk.settle();
    desk.orders();
    assert_eq!(desk.is_chosen(ADMIN), Some(true));
    desk.click(NO_ROLE);
    let orders = desk.orders();
    let is_given = matches!(orders[..], [Command::GiveRole { user: u, role: Role::Member }] if u == user(BORYA));
    assert!(is_given);
}

#[gpui_kit::test]
fn buttons_are_there_only_if_they_work(cx: &mut TestAppContext) {
    const BUTTONS: [&str; 3] = ["suspend", "remove", "ask-decisions"];
    let mut elder = with_admins();
    elder.people[1].is_under_us = false;
    let mut desk = open_card(cx, elder, BORYA);
    let none = |desk: &mut Desk| {
        let has_no_buttons = BUTTONS.iter().all(|button| desk.see(*button).is_none());
        has_no_buttons && desk.see(NO_ROLE).is_none()
    };
    assert!(none(&mut desk), "Borya has been an admin for longer");
    let why = desk.label("who-decides").unwrap();
    assert!(why.contains("раньше"), "{why}");

    desk.click(id("person", [ME; 32]));
    assert!(
        none(&mut desk),
        "it takes the words to decide about oneself"
    );

    desk.hear(Update::Group(without_my_crown()));
    desk.click(id("person", [VASYA; 32]));
    desk.settle();
    assert!(none(&mut desk));
    let why = desk.label("who-decides").unwrap();
    assert!(why.contains("Боря"), "{why}");
    assert!(desk.see("new-invite").is_none());
}

#[gpui_kit::test]
fn card_follows_the_group(cx: &mut TestAppContext) {
    let mut desk = open_card(cx, with_admins(), VASYA);
    desk.hear(Update::Group(without_my_crown()));
    assert!(desk.see(card(VASYA)).is_some() && desk.see("remove").is_none());

    let mut without = with_admins();
    without.people.pop();
    without.gone = vec![(user(VASYA), "Вася".into())];
    desk.hear(Update::Group(without));
    assert!(desk.see(card(VASYA)).is_none());
    assert!(desk.see("friends-tab").is_some());
}

#[gpui_kit::test]
fn invites_are_listed_and_cancelled(cx: &mut TestAppContext) {
    let mut desk = open(cx);
    desk.resize(1500., 1200.);
    desk.hear(Update::Group(with_admins()));
    desk.page(1, vec![], true);
    desk.orders();
    desk.hear(Update::Group(with_admins()));
    let asked = |desk: &mut Desk| {
        let orders = desk.orders();
        orders.iter().any(|o| matches!(o, Command::AskInvites))
    };
    assert!(!asked(&mut desk), "nobody is looking");
    desk.open_tab(tab::FRIENDS);
    assert!(asked(&mut desk));
    let invite = |n, by, left_ms| Invite {
        id: EventId([n; 32]),
        by: user(by),
        left_ms,
    };
    desk.hear(Update::Invites(vec![
        invite(1, ME, 6 * DAY + 5),
        invite(2, BORYA, 3_600_000),
    ]));
    let label = desk.label(("invite", 0usize)).unwrap();
    assert!(
        label.contains("6 дней") && label.contains("тебя"),
        "{label}"
    );
    let label = desk.label(("invite", 1usize)).unwrap();
    assert!(label.contains("1 час") && label.contains("Боря"), "{label}");
    desk.click(("cancel-invite", 1usize));
    let orders = desk.orders();
    assert!(matches!(orders[..], [Command::CancelInvite(id)] if id == EventId([2; 32])));
    desk.hear(Update::Invites(vec![]));
    assert!(desk.see(("invite", 0usize)).is_none());

    // Somebody has come in, so an invite may be gone.
    desk.hear(Update::Group(with_admins()));
    assert!(asked(&mut desk));
    desk.click("new-invite");
    let orders = desk.orders();
    assert!(matches!(orders[..], [Command::Ask(Question::Invite)]));
}

#[gpui_kit::test]
fn decisions_of_a_thief_are_undone(cx: &mut TestAppContext) {
    let mut desk = open_card(cx, with_admins(), BORYA);
    desk.click("ask-decisions");
    let orders = desk.orders();
    assert!(matches!(orders[..], [Command::AskDecisions(u)] if u == user(BORYA)));
    let told = |by, decisions| Update::Decisions {
        by: user(by),
        decisions,
    };
    desk.hear(told(VASYA, vec![decision(9, "чужое")]));
    assert!(desk.see(("decision", 0usize)).is_none(), "of another one");
    let decisions = || {
        vec![
            decision(5, "новое приглашение"),
            decision(1, "удаление: Галя"),
        ]
    };
    desk.hear(told(BORYA, decisions()));
    let label = desk.label(("decision", 1usize)).unwrap();
    assert!(
        label.contains("удаление: Галя") && label.contains("1 день назад"),
        "{label}"
    );
    desk.click(("disown", 1usize));
    assert!(desk.orders().is_empty(), "it asks first");
    desk.click_label("Отменить решение");
    let orders = desk.orders();
    assert!(
        matches!(orders[..], [Command::Disown { by, decision }] if by == user(BORYA) && decision == EventId([1; 32]))
    );
    // The group has changed, so there may be fewer of them.
    desk.hear(Update::Group(with_admins()));
    let orders = desk.orders();
    let asked = orders
        .iter()
        .any(|o| matches!(o, Command::AskDecisions(u) if *u == user(BORYA)));
    assert!(asked);
    desk.hear(told(BORYA, vec![]));
    assert!(desk.see(("decision", 0usize)).is_none());
    assert!(desk.see("no-decisions").is_some());
}

/// What they decided still counts, and it may have been a thief.
#[gpui_kit::test]
fn one_can_look_at_what_the_gone_have_decided(cx: &mut TestAppContext) {
    let mut group = with_admins();
    let galya = [7; 32];
    group.gone = vec![(user(7), "Галя".into())];
    let mut desk = open_card(cx, group, BORYA);
    desk.click(id("person", galya));
    assert!(desk.see(card(7)).is_some());
    assert!(desk.see("remove").is_none());
    desk.click("ask-decisions");
    let orders = desk.orders();
    assert!(matches!(orders[..], [Command::AskDecisions(u)] if u == user(7)));
}

// ---------- what the group is called ----------

const RENAME: &str = "Переименовать группу";

fn new_names(desk: &mut Desk) -> Vec<String> {
    let orders = desk.orders().into_iter();
    let names = orders.filter_map(|order| match order {
        Command::RenameGroup(name) => Some(name),
        _ => None,
    });
    names.collect()
}

fn open_as(cx: &mut TestAppContext, group: Group) -> Desk<'_> {
    let mut desk = open(cx);
    desk.resize(1500., 1200.);
    desk.hear(Update::Group(group));
    desk.page(1, vec![], true);
    desk.orders();
    desk
}

#[gpui_kit::test]
fn founder_renames_the_group(cx: &mut TestAppContext) {
    let mut desk = open_as(cx, led_by_me());
    desk.click("group-name");
    desk.settle();
    let field = desk.see("name-field").unwrap();
    assert_eq!(field.value().unwrap(), "Наши", "the name is there already");
    desk.write("Поход ");
    desk.press("enter");
    desk.settle();
    assert_eq!(new_names(&mut desk), ["Поход"]);
    assert!(desk.see("name-field").is_none());

    // The same name is not worth telling the friends about.
    desk.open_tab(tab::FRIENDS);
    desk.click_label(RENAME);
    desk.settle();
    desk.click("done");
    desk.settle();
    assert!(new_names(&mut desk).is_empty());
}

#[gpui_kit::test]
fn friend_renames_the_group_if_they_may(cx: &mut TestAppContext) {
    let mut allowed = common::group();
    let mut desk = open_as(cx, allowed.clone());
    desk.open_tab(tab::FRIENDS);
    assert!(desk.see("group-name").is_none());
    assert!(!desk.sees_label(RENAME));

    allowed.can = Rights::of(&[Right::NameGroup]);
    desk.hear(Update::Group(allowed.clone()));
    desk.settle();
    assert!(desk.see("group-name").is_some());
    assert!(desk.sees_label(RENAME));

    allowed.standing = Standing::Suspended;
    desk.hear(Update::Group(allowed));
    desk.settle();
    assert!(desk.see("group-name").is_none());
    assert!(!desk.sees_label(RENAME));
}
