//! Looks that can be put on with one press: ready ones and one's own.

mod common;

use aravan_ui::link::{Command, Update};
use aravan_ui::look::{self, MOST_SETS, Set, Sheet, Talk, Taste, ready_sets};
use aravan_ui::motion::Motion;
use aravan_ui::scene::{Logo, Place};
use common::{Desk, notices, open_group};
use gpui_kit::{ElementId, TestAppContext};

fn open_panel(cx: &mut TestAppContext) -> Desk<'_> {
    let mut desk = open_group(cx);
    desk.resize(1200., 1900.);
    desk.click("tune");
    desk.settle();
    desk.orders();
    desk
}

fn nth(kind: &'static str, number: usize) -> ElementId {
    (kind, number).into()
}

fn taste(desk: &mut Desk) -> Taste {
    desk.at(|_, cx| look::taste(cx).clone())
}

fn kept(desk: &mut Desk) -> Option<Vec<Set>> {
    let orders = desk.orders().into_iter();
    let mut sets = orders.filter_map(|order| match order {
        Command::Sets(sets) => Some(sets),
        _ => None,
    });
    sets.next_back()
}

fn names(sets: &[Set]) -> Vec<&str> {
    sets.iter().map(|set| set.name.as_str()).collect()
}

fn save(desk: &mut Desk, name: &str) {
    desk.click("keep-set");
    desk.write(name);
    desk.press("enter");
    desk.settle();
}

fn evening() -> Taste {
    Taste {
        place: Some(Place::Sea),
        sheet: Sheet::Light,
        talk: Talk::Bubbles,
        motion: Motion::Calm,
        ..Taste::default()
    }
}

fn own(name: &str) -> Set {
    Set {
        name: name.into(),
        taste: evening(),
    }
}

#[gpui_kit::test]
fn own_set_is_kept_and_worn(cx: &mut TestAppContext) {
    let mut desk = open_panel(cx);
    let first = nth("set", ready_sets().len());
    assert!(desk.see(first.clone()).is_none());
    desk.at(|_, cx| look::change(cx, |taste| *taste = evening()));
    save(&mut desk, "  Тихий   вечер ");
    let sets = kept(&mut desk).unwrap();
    assert_eq!(names(&sets), ["Тихий вечер"]);
    assert_eq!(sets[0].taste, evening());
    assert_eq!(desk.is_chosen(first.clone()), Some(true));
    assert_eq!(desk.label(first.clone()).unwrap(), "Тихий вечер");

    desk.at(|_, cx| {
        look::change(cx, |taste| {
            *taste = Taste {
                motion: Motion::Still,
                logo: Logo::Loaf,
                ..Taste::default()
            }
        });
    });
    assert_eq!(desk.is_chosen(first.clone()), Some(false));
    desk.click(first.clone());
    // Neither of the two comes with a set.
    let (motion, logo) = (Motion::Still, Logo::Loaf);
    let worn = Taste {
        motion,
        logo,
        ..evening()
    };
    assert_eq!(taste(&mut desk), worn);
    assert_eq!(desk.is_chosen(first), Some(true));
    assert!(kept(&mut desk).is_none(), "the sets are the same");
}

#[gpui_kit::test]
fn set_with_the_same_name_is_replaced(cx: &mut TestAppContext) {
    let mut desk = open_panel(cx);
    desk.hear(Update::Sets(vec![own("Вечер"), own("Утро")]));
    save(&mut desk, "Вечер");
    let sets = kept(&mut desk).unwrap();
    assert_eq!(names(&sets), ["Вечер", "Утро"]);
    assert_eq!(sets[0].taste, Taste::default());
    save(&mut desk, &"ы".repeat(1000));
    let sets = kept(&mut desk).unwrap();
    assert_eq!(sets[2].name.chars().count(), 24);
}

#[gpui_kit::test]
fn set_is_deleted_after_a_question(cx: &mut TestAppContext) {
    let mut desk = open_panel(cx);
    desk.hear(Update::Sets(vec![own("Вечер"), own("Утро")]));
    let before = taste(&mut desk);
    desk.click(nth("delete-set", 0));
    desk.settle();
    assert_eq!(taste(&mut desk), before, "it is not put on");
    desk.press("escape");
    desk.settle();
    assert!(
        kept(&mut desk).is_none(),
        "the person has changed their mind"
    );
    desk.click(nth("delete-set", 0));
    desk.settle();
    desk.click_label("Удалить");
    let sets = kept(&mut desk).unwrap();
    assert_eq!(names(&sets), ["Утро"]);
    assert_eq!(desk.label(nth("set", ready_sets().len())).unwrap(), "Утро");
}

#[gpui_kit::test]
fn ready_sets_cannot_be_deleted(cx: &mut TestAppContext) {
    let mut desk = open_panel(cx);
    let ready = ready_sets();
    for (number, set) in ready.iter().enumerate() {
        desk.click(nth("set", number));
        assert_eq!(taste(&mut desk), set.taste, "{}", set.name);
        assert_eq!(desk.is_chosen(nth("set", number)), Some(true));
        for (other, _) in ready.iter().enumerate().filter(|(it, _)| *it != number) {
            assert_eq!(desk.is_chosen(nth("set", other)), Some(false));
        }
    }
    assert!(desk.see(nth("delete-set", 0)).is_none());
}

#[gpui_kit::test]
fn there_are_not_too_many_sets(cx: &mut TestAppContext) {
    let mut desk = open_panel(cx);
    desk.resize(1200., 2600.);
    let many = (1..=MOST_SETS).map(|number| own(&format!("Вид {number}")));
    desk.hear(Update::Sets(many.collect()));
    save(&mut desk, "Вид 3");
    let sets = kept(&mut desk).unwrap();
    assert_eq!((sets.len(), &sets[2].taste), (MOST_SETS, &Taste::default()));
    assert_eq!(notices(&mut desk), 0, "an old one needs no more room");
    save(&mut desk, "Двадцатый");
    assert!(kept(&mut desk).is_none());
    assert_eq!(notices(&mut desk), 1, "the person is told why");
    desk.click(nth("delete-set", 3));
    desk.settle();
    desk.click_label("Удалить");
    desk.settle();
    save(&mut desk, "Двадцатый");
    let sets = kept(&mut desk).unwrap();
    assert_eq!((sets.len(), &*sets[19].name), (MOST_SETS, "Двадцатый"));
}
