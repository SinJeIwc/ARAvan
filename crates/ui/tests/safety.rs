//! The tab for a bad day: a stolen computer, a virus, leaving the group.

mod common;

use aravan_protocol::EventId;
use aravan_ui::link::{Command, Decision, Deed, Group, Standing, Update};
use common::{BORYA, Desk, ME, group, id, open, open_group, said, tab, user};
use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{ElementId, TestAppContext};

const WORDS: &str = "слово раз слово два";

fn nth(id: &'static str, n: usize) -> ElementId {
    (id, n).into()
}

/// Anya is an admin, and the tab is before her eyes.
fn open_tab(cx: &mut TestAppContext) -> Desk<'_> {
    let mut desk = open(cx);
    desk.resize(1500., 1200.);
    let mut group = group();
    group.people[0].admin = true;
    desk.hear(Update::Group(group));
    desk.page(1, vec![], true);
    desk.orders();
    desk.open_tab(tab::SAFETY);
    desk
}

/// What the question about the words has in its field.
fn written(desk: &mut Desk) -> Option<String> {
    desk.at(|window, _| {
        let found = window.try_find_by_label("Твои 24 слова")?;
        found.value().map(ToString::to_string)
    })
}

fn sworn(desk: &mut Desk) -> Option<(Deed, String)> {
    let orders = desk.orders().into_iter();
    let mut sworn = orders.filter_map(|order| match order {
        Command::Swear { deed, words } => Some((deed, words)),
        _ => None,
    });
    sworn.next()
}

#[gpui_kit::test]
fn wrong_words_can_be_corrected(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    desk.click("leave");
    desk.click("swear");
    assert!(sworn(&mut desk).is_none(), "nothing is written there");
    desk.write(WORDS);
    desk.click("swear");
    let (deed, words) = sworn(&mut desk).unwrap();
    assert!(deed == Deed::Leave && words == WORDS);
    desk.click("swear");
    assert!(sworn(&mut desk).is_none(), "once is enough");

    let trouble = Some("Это не твои слова".into());
    desk.hear(Update::Sworn { trouble });
    assert_eq!(desk.label("oath-trouble").unwrap(), "Это не твои слова");
    assert_eq!(written(&mut desk).as_deref(), Some(WORDS));
    desk.click("swear");
    assert!(sworn(&mut desk).is_some(), "one more try");
    desk.hear(Update::Sworn { trouble: None });
    assert_eq!(written(&mut desk), None, "it is done");

    desk.click("step-down");
    assert_eq!(written(&mut desk).as_deref(), Some(""));
    assert!(desk.see("oath-trouble").is_none());
}

#[gpui_kit::test]
fn every_deed_has_its_own_button(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    for (button, expected) in [
        ("step-down", Deed::StepDown),
        ("cut-off", Deed::CutOffThisComputer),
        ("leave", Deed::Leave),
    ] {
        desk.click(button);
        desk.write(WORDS);
        desk.click("swear");
        assert!(sworn(&mut desk).unwrap().0 == expected, "{button}");
        desk.hear(Update::Sworn { trouble: None });
    }
    // Nobody can stop being what they are not.
    desk.hear(Update::Group(group()));
    assert!(desk.see("step-down").is_none());
    assert!(desk.see("leave").is_some());
}

/// A virus sees the words that are typed here.
#[gpui_kit::test]
fn infected_computer_is_advised_first(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    let advice = desk.see("infected").unwrap();
    assert!(advice.label().unwrap().contains("чистого"));
    let button = desk.see("cut-off").unwrap().bounds();
    assert!(advice.bounds().bottom() <= button.top());
}

#[gpui_kit::test]
fn own_decisions_are_shown_if_there_are_any(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    let mut orders = desk.orders();
    orders.retain(|order| !matches!(order, Command::Look(_)));
    assert!(matches!(orders[..], [Command::AskDecisions(u)] if u == user(ME)));
    let told = |decisions| Update::Decisions {
        by: user(ME),
        decisions,
    };
    desk.hear(told(vec![]));
    assert!(desk.see("own-decisions").is_none());
    let id = EventId([5; 32]);
    desk.hear(told(vec![Decision {
        id,
        ago_ms: 3_600_000,
        what: "удаление: Галя".into(),
    }]));
    assert!(desk.see("own-decisions").is_some());
    let label = desk.label(nth("decision", 0)).unwrap();
    assert!(label.contains("удаление: Галя"), "{label}");
    desk.click(nth("disown", 0));
    desk.write(WORDS);
    desk.click("swear");
    assert!(sworn(&mut desk).unwrap().0 == Deed::Disown(id));
}

fn as_(standing: Standing) -> Group {
    Group {
        standing,
        ..group()
    }
}

#[gpui_kit::test]
fn who_is_out_sees_it_instead_of_the_field(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    assert!(desk.see("send").is_some());
    assert!(desk.see("standing").is_none());
    for (standing, word, starts_over) in [
        (Standing::Suspended, "приостановил", false),
        (Standing::CutOff, "24 словам", true),
        (Standing::Out, "больше нет в группе", true),
    ] {
        desk.hear(Update::Group(as_(standing)));
        desk.orders();
        assert!(desk.see("send").is_none(), "{word}");
        let label = desk.label("standing").unwrap();
        assert!(label.contains(word), "{label}");
        assert_eq!(desk.see("start-over").is_some(), starts_over, "{word}");
        if starts_over {
            desk.click("start-over");
            let orders = desk.orders();
            assert!(matches!(orders[..], [Command::StartOver]), "{word}");
        }
    }
    desk.hear(Update::Group(group()));
    assert!(desk.see("send").is_some());
}

/// Friends who have not heard of a newcomer yet refuse them just as they refuse
/// somebody who was removed.
#[gpui_kit::test]
fn unwelcome_can_still_write(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    desk.hear(Update::Group(as_(Standing::Unwelcome)));
    let label = desk.label("standing").unwrap();
    assert!(label.contains("подожди"), "{label}");
    desk.write("привет");
    desk.press("enter");
    let orders = desk.orders();
    let sent = orders
        .iter()
        .any(|order| matches!(order, Command::Send { .. }));
    assert!(sent, "it will come to them later");
    desk.click("start-over");
    assert!(matches!(desk.orders()[..], [Command::StartOver]));
}

/// The answer may come when the question is gone, and it is not about others.
#[gpui_kit::test]
fn late_answer_closes_nothing_else(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    let ways: [fn(&mut Desk); 3] = [
        |desk| desk.click("cancel"),
        |desk| desk.hear(Update::Sworn { trouble: None }),
        |desk| desk.press("escape"),
    ];
    for way in ways {
        desk.click("leave");
        desk.write(WORDS);
        desk.click("swear");
        way(&mut desk);
        desk.settle();
        assert_eq!(written(&mut desk), None);
        if desk.see("options").is_some() {
            desk.click("close-options");
        }
        desk.click("new-channel");
        desk.settle();
        assert!(desk.see("name-field").is_some());
        desk.hear(Update::Sworn { trouble: None });
        desk.settle();
        assert!(desk.see("name-field").is_some());
        desk.press("escape");
        desk.settle();
        desk.open_tab(tab::SAFETY);
    }
}

/// Closing a group takes a while, and the first screen is there at once.
#[gpui_kit::test]
fn nothing_of_the_group_stays_on_the_first_screen(cx: &mut TestAppContext) {
    let mut desk = open_tab(cx);
    let outside = Update::Outside {
        trouble: None,
        has_group: true,
    };
    for way_out in [Update::Busy, outside] {
        desk.hear(Update::Group(group()));
        if desk.see("leave").is_none() {
            desk.open_tab(tab::SAFETY);
        }
        desk.click("leave");
        desk.write(WORDS);
        desk.settle();
        assert_eq!(written(&mut desk).as_deref(), Some(WORDS));
        desk.hear(way_out);
        desk.settle();
        assert_eq!(written(&mut desk), None);
        assert!(desk.see("create").is_some() && desk.see("send").is_none());
    }
}

#[gpui_kit::test]
fn one_can_go_back_from_the_first_screen(cx: &mut TestAppContext) {
    let mut desk = open(cx);
    let outside = |has_group| Update::Outside {
        trouble: None,
        has_group,
    };
    desk.hear(outside(false));
    assert!(desk.see("go-back").is_none());
    desk.click("create");
    assert!(desk.see("gives-up").is_none());
    desk.click("back");
    desk.hear(outside(true));
    // Whoever goes elsewhere is told what that means.
    for way in ["create", "join"] {
        desk.click(way);
        assert!(desk.label("gives-up").unwrap().contains("по 24 словам"));
        desk.click("back");
    }
    desk.click("go-back");
    assert!(matches!(desk.orders()[..], [Command::GoBack]));
    desk.hear(Update::Group(group()));
    assert!(desk.see("send").is_some());
}

#[gpui_kit::test]
fn who_may_not_write_can_only_copy(cx: &mut TestAppContext) {
    let mut desk = open_group(cx);
    let theirs = said(BORYA, 5, "привет");
    desk.page(1, vec![theirs.clone()], true);
    let reply = || id("reply", theirs.id.0);
    desk.hover(id("message", theirs.id.0));
    assert!(desk.see(reply()).is_some());
    desk.hear(Update::Group(as_(Standing::Suspended)));
    desk.hover(id("message", theirs.id.0));
    assert!(desk.see(reply()).is_none());
    assert!(desk.see(id("more", theirs.id.0)).is_some());
    // The shortcuts work without the field.
    desk.press("secondary-f");
    assert!(desk.see("search-panel").is_some());
}
