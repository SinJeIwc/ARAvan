//! The tab where admins make roles and give them to friends, and the role
//! beside the name.

mod common;

use aravan_protocol::{EventId, Right, Rights, Role, RoleCard, RoleId};
use aravan_ui::link::{Command, Group, RoleChange, Update};
use aravan_ui::look::{self, Talk};
use common::{BORYA, Desk, ME, VASYA, id, open, person, said, tab, user};
use gpui_kit::component::WindowExt as _;
use gpui_kit::{ElementId, TestAppContext};

const GUIDE: RoleId = RoleId(EventId([21; 32]));
const GUARD: RoleId = RoleId(EventId([22; 32]));
/// She has made the group.
const GALYA: u8 = 7;
/// He has been an admin for longer than Anya.
const ELDAR: u8 = 8;

/// As they stand in the list.
const FOUNDER_ROW: usize = 0;
const ADMIN_ROW: usize = 1;
const GUIDE_ROW: usize = 2;
const GUARD_ROW: usize = 3;
const NEW_ROW: usize = 4;

const UNSAVED: &str = "Роли изменены, у друзей пока всё по-старому";

fn guide() -> RoleCard {
    RoleCard {
        name: "Проводник".into(),
        colour: 1,
        rights: Rights::of(&[Right::Invite]),
    }
}

/// Borya is a guide, and Vasya has no role.
fn with_roles() -> Group {
    let mut group = common::led_by_me();
    group.founder = Some(user(GALYA));
    let guard = RoleCard {
        name: "Сторож".into(),
        colour: 6,
        rights: Rights::NONE,
    };
    group.roles = vec![(GUIDE, guide()), (GUARD, guard)];
    group.everyone = Rights::NONE;
    group.people[1].role = Role::Own(GUIDE);
    group.people[1].is_under_us = true;
    let mut add = |n, name, role, is_under_us| {
        group.people.push(aravan_ui::link::Person {
            role,
            is_under_us,
            ..person(n, name)
        });
    };
    add(VASYA, "Вася", Role::Member, true);
    add(GALYA, "Галя", Role::Admin, false);
    add(ELDAR, "Эльдар", Role::Admin, false);
    group
}

fn open_with(cx: &mut TestAppContext, group: Group) -> Desk<'_> {
    let mut desk = open(cx);
    desk.resize(1500., 1300.);
    desk.hear(Update::Group(group));
    desk.page(1, vec![], true);
    desk.open_tab(tab::ROLES);
    desk.orders();
    desk
}

fn choose(desk: &mut Desk, row: usize) {
    desk.click(("role", row));
    desk.settle();
}

fn holder(n: u8) -> ElementId {
    id("holder", [n; 32])
}

fn holds(desk: &mut Desk, n: u8) -> Option<bool> {
    desk.see(holder(n))?.checked()
}

fn is_on(desk: &mut Desk, switch: &'static str) -> bool {
    desk.see(switch).expect(switch).checked().unwrap()
}

fn name(desk: &mut Desk) -> String {
    let field = desk.see("role-name").expect("no field");
    field.value().unwrap_or_default().to_string()
}

fn bar(desk: &mut Desk) -> Option<String> {
    desk.label("save-bar")
}

/// The bar comes up from below.
fn save(desk: &mut Desk) {
    desk.settle();
    desk.click("save");
}

fn changed(orders: &[Command]) -> &[RoleChange] {
    match orders {
        [Command::ChangeRoles(changes)] => changes,
        [] => panic!("nothing was asked for"),
        _ => panic!("something else was asked for"),
    }
}

fn rename(desk: &mut Desk, name: &str) {
    desk.click("role-name");
    desk.press("secondary-a");
    desk.write(name);
}

#[gpui_kit::test]
fn switches_wait_for_the_button(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, with_roles());
    choose(&mut desk, GUIDE_ROW);
    assert_eq!(name(&mut desk), "Проводник");
    assert!(is_on(&mut desk, "may-invite"));
    assert!(!is_on(&mut desk, "may-clean"));
    desk.click("may-clean");
    assert!(is_on(&mut desk, "may-clean"));
    assert!(
        desk.orders().is_empty(),
        "nobody may lose a right by a slip"
    );
    assert_eq!(bar(&mut desk).as_deref(), Some(UNSAVED));
    desk.click("may-clean");
    assert_eq!(bar(&mut desk), None, "it is as it was");

    desk.click("may-clean");
    save(&mut desk);
    let orders = desk.orders();
    let card = RoleCard {
        rights: Rights::of(&[Right::Invite, Right::Clean]),
        ..guide()
    };
    let edit = RoleChange::Edit {
        role: Some(GUIDE),
        card: card.clone(),
    };
    assert_eq!(changed(&orders), [edit]);
    save(&mut desk);
    assert!(desk.orders().is_empty(), "once is enough");

    let mut group = with_roles();
    group.roles[0].1 = card;
    desk.hear(Update::Group(group));
    desk.hear(Update::RolesSaved);
    assert_eq!(bar(&mut desk), None);
    assert!(is_on(&mut desk, "may-clean"));
}

#[gpui_kit::test]
fn one_role_for_one_person(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, with_roles());
    choose(&mut desk, GUARD_ROW);
    assert_eq!(holds(&mut desk, BORYA), Some(false));
    desk.click(holder(BORYA));
    assert_eq!(holds(&mut desk, BORYA), Some(true));
    choose(&mut desk, GUIDE_ROW);
    assert_eq!(holds(&mut desk, BORYA), Some(false), "it was taken there");
    save(&mut desk);
    let give = RoleChange::Give {
        user: user(BORYA),
        role: Role::Own(GUARD),
    };
    assert_eq!(changed(&desk.orders()), [give]);
}

/// Somebody was pressed by mistake and pressed again.
#[gpui_kit::test]
fn second_press_gives_the_former_role_back(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, with_roles());
    choose(&mut desk, GUARD_ROW);
    desk.click(holder(BORYA));
    desk.click(holder(BORYA));
    assert_eq!(holds(&mut desk, BORYA), Some(false));
    assert_eq!(bar(&mut desk), None, "it is as it was");
    choose(&mut desk, GUIDE_ROW);
    assert_eq!(holds(&mut desk, BORYA), Some(true));

    desk.click(holder(BORYA));
    save(&mut desk);
    let give = RoleChange::Give {
        user: user(BORYA),
        role: Role::Member,
    };
    assert_eq!(changed(&desk.orders()), [give]);
}

#[gpui_kit::test]
fn new_role_begins_with_nothing_but_a_name(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, with_roles());
    desk.click("new-role");
    desk.settle();
    assert_eq!(desk.is_chosen(("role", NEW_ROW)), Some(true));
    assert_eq!(name(&mut desk), "Новая роль");
    for switch in [
        "may-make",
        "may-drop",
        "may-invite",
        "may-clean",
        "may-block",
        "may-make-stories",
    ] {
        assert!(!is_on(&mut desk, switch), "{switch}");
    }
    desk.click("role-name");
    desk.press("secondary-a");
    desk.press("backspace");
    assert_eq!(desk.see("save").unwrap().disabled(), Some(true));
    let why = bar(&mut desk).unwrap();
    assert!(why.contains("имя"), "{why}");
    rename(&mut desk, "Летописец");
    assert_eq!(desk.label(("role", NEW_ROW)).as_deref(), Some("Летописец"));
    desk.click(("role-tone", 2usize));
    desk.click(holder(VASYA));
    desk.click("may-clean");
    save(&mut desk);
    let card = RoleCard {
        name: "Летописец".into(),
        colour: 3,
        rights: Rights::of(&[Right::Clean]),
    };
    let create = RoleChange::Create {
        card: card.clone(),
        holders: vec![user(VASYA)],
    };
    assert_eq!(changed(&desk.orders()), [create]);

    // It is the same one when the group knows it, and it is still open.
    let mut group = with_roles();
    let scribe = RoleId(EventId([23; 32]));
    group.roles.push((scribe, card));
    group.people[2].role = Role::Own(scribe);
    desk.hear(Update::Group(group));
    desk.hear(Update::RolesSaved);
    assert_eq!(bar(&mut desk), None);
    assert_eq!(name(&mut desk), "Летописец");
    assert_eq!(desk.is_chosen(("role", NEW_ROW)), Some(true));
    assert_eq!(holds(&mut desk, VASYA), Some(true));
}

#[gpui_kit::test]
fn deleted_role_asks_and_leaves_plain_friends(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, with_roles());
    choose(&mut desk, GUIDE_ROW);
    desk.click("delete-role");
    let question = desk.label("question").unwrap();
    assert!(question.contains("Проводник"), "{question}");
    desk.press("escape");
    desk.settle();
    assert_eq!(bar(&mut desk), None);
    desk.click("delete-role");
    desk.click("ok");
    desk.settle();
    assert_eq!(desk.label(("role", GUIDE_ROW)).as_deref(), Some("Сторож"));
    assert!(desk.orders().is_empty(), "it waits for the button");
    desk.click("take-back");
    assert_eq!(
        desk.label(("role", GUIDE_ROW)).as_deref(),
        Some("Проводник")
    );
    choose(&mut desk, GUIDE_ROW);
    desk.click("delete-role");
    desk.click("ok");
    desk.settle();
    save(&mut desk);
    assert_eq!(changed(&desk.orders()), [RoleChange::Delete(GUIDE)]);
}

#[gpui_kit::test]
fn draft_of_roles_survives_the_news_of_another_admin(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, with_roles());
    choose(&mut desk, GUIDE_ROW);
    desk.click("may-clean");
    let mut group = with_roles();
    group.roles[0].1.name = "Погонщик".into();
    group.roles[0].1.rights = Rights::of(&[Right::DropPlaces]);
    desk.hear(Update::Group(group.clone()));
    assert_eq!(name(&mut desk), "Погонщик", "it was not touched here");
    let on = ["may-clean", "may-drop", "may-invite"].map(|switch| is_on(&mut desk, switch));
    assert_eq!(on, [true, true, false]);
    assert_eq!(bar(&mut desk).as_deref(), Some(UNSAVED));

    group.roles.remove(0);
    group.people[1].role = Role::Member;
    desk.hear(Update::Group(group));
    assert_eq!(bar(&mut desk), None, "there is nothing to change any more");
    assert_eq!(desk.is_chosen(("role", ADMIN_ROW)), Some(true));
}

#[gpui_kit::test]
fn refused_change_stays_on_the_screen(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, with_roles());
    choose(&mut desk, GUIDE_ROW);
    desk.click("may-clean");
    save(&mut desk);
    desk.orders();
    desk.hear(Update::RolesFailed("Диск полон.".into()));
    let notices = desk.at(|window, cx| window.notifications(cx).len());
    assert_eq!(notices, 1);
    assert!(is_on(&mut desk, "may-clean"));
    assert_eq!(bar(&mut desk).as_deref(), Some(UNSAVED));
    save(&mut desk);
    assert_eq!(changed(&desk.orders()).len(), 1, "one may try again");
}

#[gpui_kit::test]
fn founder_and_senior_admins_cannot_be_unchecked(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, with_roles());
    choose(&mut desk, FOUNDER_ROW);
    assert_eq!(holds(&mut desk, GALYA), Some(true));
    assert_eq!(holds(&mut desk, VASYA), None, "there is only one");
    desk.click(holder(GALYA));
    assert!(desk.see("role-name").is_none() && desk.see("delete-role").is_none());

    choose(&mut desk, ADMIN_ROW);
    assert_eq!(holds(&mut desk, GALYA), None);
    for admin in [ELDAR, ME] {
        desk.click(holder(admin));
        assert_eq!(holds(&mut desk, admin), Some(true));
    }
    desk.click("may-clean");
    assert!(is_on(&mut desk, "may-clean"), "an admin may do everything");
    assert_eq!(bar(&mut desk), None);
    choose(&mut desk, GUIDE_ROW);
    for admin in [ELDAR, ME, GALYA] {
        assert_eq!(holds(&mut desk, admin), None);
    }
}

#[gpui_kit::test]
fn making_an_admin_asks_once_more(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, with_roles());
    choose(&mut desk, ADMIN_ROW);
    desk.click(holder(VASYA));
    let question = desk.label("question").unwrap();
    assert!(question.contains("Вася"), "{question}");
    desk.press("escape");
    desk.settle();
    assert_eq!(holds(&mut desk, VASYA), Some(false));
    desk.click(holder(VASYA));
    desk.click("ok");
    desk.settle();
    assert_eq!(holds(&mut desk, VASYA), Some(true));
    save(&mut desk);
    let give = RoleChange::Give {
        user: user(VASYA),
        role: Role::Admin,
    };
    assert_eq!(changed(&desk.orders()), [give]);
}

/// Whoever is suspended keeps the role, but cannot become an admin.
#[gpui_kit::test]
fn suspended_friend_cannot_become_an_admin(cx: &mut TestAppContext) {
    let mut group = with_roles();
    group.people[2].suspended = true;
    let mut desk = open_with(cx, group);
    choose(&mut desk, ADMIN_ROW);
    assert_eq!(holds(&mut desk, VASYA), None);
    choose(&mut desk, GUIDE_ROW);
    assert_eq!(holds(&mut desk, VASYA), Some(false));
}

/// Otherwise the switch would lie: a role cannot take away what everybody may.
#[gpui_kit::test]
fn what_everybody_may_is_on_in_every_role(cx: &mut TestAppContext) {
    let mut group = with_roles();
    group.everyone = Rights::of(&[Right::MakePlaces]);
    let mut desk = open_with(cx, group);
    choose(&mut desk, GUARD_ROW);
    desk.click("may-make");
    assert!(is_on(&mut desk, "may-make"));
    assert_eq!(bar(&mut desk), None);
    choose(&mut desk, NEW_ROW);
    assert!(desk.see("delete-role").is_none(), "everybody has this one");
    desk.click("may-make");
    choose(&mut desk, GUARD_ROW);
    assert!(!is_on(&mut desk, "may-make"));
    save(&mut desk);
    let edit = RoleChange::Edit {
        role: None,
        card: RoleCard::default(),
    };
    assert_eq!(changed(&desk.orders()), [edit]);
}

#[gpui_kit::test]
fn member_without_rights_sees_no_tab(cx: &mut TestAppContext) {
    let mut group = with_roles();
    group.can = Rights::of(&[Right::Invite]);
    let mut desk = open(cx);
    desk.resize(1500., 1300.);
    desk.hear(Update::Group(group.clone()));
    desk.page(1, vec![], true);
    desk.click("settings");
    desk.settle();
    assert!(!desk.sees_label("Роли"));

    desk.hear(Update::Group(with_roles()));
    desk.open_tab(tab::ROLES);
    assert!(desk.see("roles-tab").is_some());
    choose(&mut desk, GUIDE_ROW);
    desk.click("may-clean");
    // Another admin has just taken it away.
    desk.hear(Update::Group(group));
    assert!(desk.see("roles-tab").is_none());
    assert!(desk.see("friends-tab").is_some());
    assert!(!desk.sees_label("Роли"));
    assert_eq!(bar(&mut desk), None);
}

#[gpui_kit::test]
fn role_is_chosen_on_the_card_of_a_friend(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, with_roles());
    desk.open_tab(tab::FRIENDS);
    desk.click(id("person", [BORYA; 32]));
    desk.settle();
    desk.orders();
    // None, guide, guard and admin.
    assert_eq!(desk.is_chosen(("friend-role", 1usize)), Some(true));
    desk.click(("friend-role", 2usize));
    let orders = desk.orders();
    let given = |role| matches!(orders[..], [Command::GiveRole { user: u, role: r }] if u == user(BORYA) && r == role);
    assert!(given(Role::Own(GUARD)), "it changes at once");

    desk.click(("friend-role", 3usize));
    assert!(desk.orders().is_empty(), "it asks first");
    let question = desk.label("question").unwrap();
    assert!(question.contains("Боря"), "{question}");
    desk.click("ok");
    let orders = desk.orders();
    let given = |role| matches!(orders[..], [Command::GiveRole { user: u, role: r }] if u == user(BORYA) && r == role);
    assert!(given(Role::Admin));
}

fn badge(n: u8) -> ElementId {
    id("badge", [n; 32])
}

#[gpui_kit::test]
fn role_is_written_beside_the_name(cx: &mut TestAppContext) {
    let mut desk = open(cx);
    desk.resize(1500., 1300.);
    desk.hear(Update::Group(with_roles()));
    let by = |n, minute| said(n, minute, "привет");
    desk.page(1, vec![by(BORYA, 0), by(VASYA, 1)], true);
    assert_eq!(desk.label(badge(BORYA)).as_deref(), Some("Проводник"));
    assert_eq!(desk.label(badge(VASYA)), None);
    desk.page(1, vec![by(GALYA, 0)], true);
    assert_eq!(desk.label(badge(GALYA)).as_deref(), Some("Создатель"));

    desk.open_tab(tab::FRIENDS);
    for (n, role) in [
        (BORYA, Some("Проводник")),
        (VASYA, None),
        (GALYA, Some("Создатель")),
        (ELDAR, Some("Админ")),
    ] {
        assert_eq!(desk.label(badge(n)).as_deref(), role);
    }
    let label = desk.label(id("person", [BORYA; 32])).unwrap();
    assert!(label.contains("Проводник"), "{label}");
    desk.open_tab(tab::ME);
    assert_eq!(desk.label(badge(ME)).as_deref(), Some("Админ"));
}

#[gpui_kit::test]
fn long_role_leaves_the_name_whole(cx: &mut TestAppContext) {
    let mut desk = open(cx);
    desk.resize(720., 480.);
    let mut group = with_roles();
    group.people[1].name = "Борислав Константинович".into();
    group.people[1].role = Role::Member;
    let message = said(BORYA, 0, "привет");
    let name = id("name", message.id.0);
    for talk in [Talk::Bubbles, Talk::Roomy, Talk::Dense] {
        desk.at(|_, cx| look::change(cx, |taste| taste.talk = talk));
        desk.hear(Update::Group(group.clone()));
        desk.page(1, vec![message.clone()], true);
        let before = desk.see(name.clone()).unwrap().bounds();
        let mut crowned = group.clone();
        crowned.roles[0].1.name = "Щ".repeat(32);
        crowned.people[1].role = Role::Own(GUIDE);
        desk.hear(Update::Group(crowned));
        let after = desk.see(name.clone()).unwrap().bounds();
        assert_eq!(before, after, "{talk:?}");
        let Some(badge) = desk.see(badge(BORYA)) else {
            assert_eq!(talk, Talk::Dense, "there is no room for it only there");
            continue;
        };
        let (badge, sheet) = (badge.bounds(), desk.see("chat").unwrap().bounds());
        assert!(badge.left() >= after.right(), "{badge:?} {after:?}");
        assert!(badge.right() <= sheet.right(), "{badge:?} {sheet:?}");
    }
}

#[gpui_kit::test]
fn everything_is_within_the_sheet_of_a_small_window(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, with_roles());
    for text in [15, *look::TEXT.end()] {
        desk.at(|_, cx| look::change(cx, |taste| taste.text = text));
        desk.resize(720., 480.);
        choose(&mut desk, GUIDE_ROW);
        let sheet = desk.see("options").unwrap().bounds();
        let all: [ElementId; 8] = [
            ("role", FOUNDER_ROW).into(),
            ("role", GUARD_ROW).into(),
            "new-role".into(),
            "role-name".into(),
            ("role-tone", 7usize).into(),
            holder(VASYA),
            "may-block".into(),
            "delete-role".into(),
        ];
        for one in all {
            let place = desk.see(one.clone()).expect("not drawn").bounds();
            assert!(
                place.left() >= sheet.left() && place.right() <= sheet.right(),
                "{one:?} {text}"
            );
        }
        let (name, list) = (
            desk.see("role-name").unwrap(),
            desk.see("new-role").unwrap(),
        );
        assert!(name.bounds().top() >= list.bounds().bottom(), "{text}");
        desk.resize(1500., 1300.);
        desk.settle();
        let (name, list) = (
            desk.see("role-name").unwrap(),
            desk.see("new-role").unwrap(),
        );
        assert!(name.bounds().left() >= list.bounds().right(), "{text}");
    }
}
