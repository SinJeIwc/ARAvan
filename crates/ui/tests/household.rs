//! The panel where the group is looked after.

mod common;

use aravan_protocol::EventId;
use aravan_ui::link::{Command, Decision, Group, Invite, Question, Update};
use common::{BORYA, Desk, ME, VASYA, group, id, open, open_group, person, user};
use gpui_kit::{ElementId, TestAppContext};

const DAY: u64 = 24 * 3_600_000;

fn friend(n: u8) -> ElementId {
    id("friend", [n; 32])
}

fn card(n: u8) -> ElementId {
    id("card", [n; 32])
}

/// Anya and Borya are admins, and Anya has been one for longer.
fn with_admins() -> Group {
    let mut group = group();
    group.people.push(person(VASYA, "Вася"));
    for person in &mut group.people {
        person.admin = person.id != user(VASYA);
        person.is_under_us = person.id != user(ME);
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
    desk.click(friend(BORYA));
    desk.settle();
    assert!(desk.see("household-panel").is_some());
    assert!(desk.see(card(BORYA)).is_some());
    // The same friend once more closes nothing: they may have been clicked
    // twice.
    desk.click(friend(BORYA));
    desk.settle();
    assert!(desk.see(card(BORYA)).is_some());
    desk.click(id("person", [ME; 32]));
    assert!(desk.see(card(BORYA)).is_none(), "one at a time");
    assert!(desk.see(card(ME)).is_some());
    desk.click(id("person", [ME; 32]));
    assert!(desk.see(card(ME)).is_none());
    desk.press("escape");
    desk.settle();
    assert!(desk.see("household-panel").is_none());

    desk.click("household");
    desk.settle();
    assert!(desk.see("household-panel").is_some());
    assert!(desk.see(card(BORYA)).is_none(), "nobody was asked about");
}

#[gpui_kit::test]
fn admin_decides_about_a_friend(cx: &mut TestAppContext) {
    let mut desk = open_card(cx, with_admins(), VASYA);
    desk.click("make-admin");
    let orders = desk.orders();
    let made = |user, admin| matches!(orders[..], [Command::SetAdmin { user: u, admin: a }] if (u, a) == (user, admin));
    assert!(made(user(VASYA), true));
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
    assert!(
        desk.see("make-admin").is_none(),
        "the group would not accept it"
    );
    desk.click("suspend");
    let orders = desk.orders();
    assert!(matches!(
        orders[..],
        [Command::Suspend {
            suspended: false,
            ..
        }]
    ));

    desk.click(friend(BORYA));
    desk.settle();
    desk.orders();
    desk.click("make-admin");
    let orders = desk.orders();
    assert!(
        matches!(orders[..], [Command::SetAdmin { user: u, admin: false }] if u == user(BORYA))
    );
}

#[gpui_kit::test]
fn buttons_are_there_only_if_they_work(cx: &mut TestAppContext) {
    const BUTTONS: [&str; 4] = ["make-admin", "suspend", "remove", "ask-decisions"];
    let mut elder = with_admins();
    elder.people[1].is_under_us = false;
    let mut desk = open_card(cx, elder, BORYA);
    let none = |desk: &mut Desk| BUTTONS.iter().all(|button| desk.see(*button).is_none());
    assert!(none(&mut desk), "Borya has been an admin for longer");
    let why = desk.label("who-decides").unwrap();
    assert!(why.contains("раньше"), "{why}");

    desk.click(id("person", [ME; 32]));
    assert!(
        none(&mut desk),
        "it takes the words to decide about oneself"
    );

    let mut member = with_admins();
    member.people[0].admin = false;
    for person in &mut member.people {
        person.is_under_us = false;
    }
    desk.hear(Update::Group(member));
    desk.click(friend(VASYA));
    desk.settle();
    assert!(none(&mut desk));
    let why = desk.label("who-decides").unwrap();
    assert!(why.contains("Боря"), "{why}");
    assert!(desk.see("new-invite").is_none());
}

#[gpui_kit::test]
fn card_follows_the_group(cx: &mut TestAppContext) {
    let mut desk = open_card(cx, with_admins(), VASYA);
    let mut demoted = with_admins();
    demoted.people[0].admin = false;
    for person in &mut demoted.people {
        person.is_under_us = false;
    }
    desk.hear(Update::Group(demoted));
    assert!(desk.see(card(VASYA)).is_some() && desk.see("remove").is_none());

    let mut without = with_admins();
    without.people.pop();
    without.gone = vec![(user(VASYA), "Вася".into())];
    desk.hear(Update::Group(without));
    assert!(desk.see(card(VASYA)).is_none());
    assert!(desk.see("household-panel").is_some());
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
    desk.click("household");
    desk.settle();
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
