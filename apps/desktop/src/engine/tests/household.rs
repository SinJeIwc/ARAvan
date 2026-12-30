//! What an admin does with the group.

use aravan_protocol::{Right, Rights, RoleCard, RoleId};
use aravan_ui::link::{Decision, Deed, Invite, Others, RoleChange, Standing};

use super::*;

/// Borya has the group, Anya is an admin after him, and there are others.
async fn admin_and<const N: usize>(
    home: &Home,
    names: [&str; N],
) -> (Program, Link, Core, [Core; N]) {
    let (program, mut link, borya, _) = two_friends(home).await;
    // Her name may still be on its way.
    let people = borya.people().await.unwrap();
    let anya = people.iter().find(|person| person.user != borya.user());
    let set = borya.set_role(anya.unwrap().user, Role::Admin);
    set.await.unwrap();
    let mut others = vec![];
    for name in names {
        let home = Home::new();
        let invite = borya.invite().await.unwrap();
        let other = Core::join(home.config(&[&borya]), &invite, name);
        others.push(other.await.unwrap());
        std::mem::forget(home);
    }
    let is_ready = |group: &Group| {
        let me = group.people.iter().find(|person| person.id == group.me);
        // The names come a little later than the people.
        let known = names
            .iter()
            .all(|name| group.people.iter().any(|person| person.name == *name));
        me.is_some_and(Person::is_admin) && known
    };
    until(&mut link, is_ready).await;
    let others = others.try_into().ok().unwrap();
    (program, link, borya, others)
}

async fn until(link: &mut Link, is_it: impl Fn(&Group) -> bool) -> Group {
    hear(link, |update| match update {
        Update::Group(group) if is_it(&group) => Some(group),
        _ => None,
    })
    .await
}

fn find(group: &Group, user: UserId) -> Option<&Person> {
    group.people.iter().find(|person| person.id == user)
}

#[tokio::test(flavor = "multi_thread")]
async fn admin_manages_the_group() {
    let home = Home::new();
    let (_program, mut link, borya, [vasya]) = admin_and(&home, ["Вася"]).await;
    let (borya, vasya) = (borya.user(), vasya.user());
    order(
        &link,
        Command::GiveRole {
            user: vasya,
            role: Role::Admin,
        },
    );
    let now = until(&mut link, |group| {
        find(group, vasya).is_some_and(Person::is_admin)
    })
    .await;
    assert_eq!(now.standing, Standing::Member);
    assert!(find(&now, vasya).unwrap().is_under_us);
    assert!(!find(&now, borya).unwrap().is_under_us, "he was the first");

    order(
        &link,
        Command::Suspend {
            user: vasya,
            suspended: true,
        },
    );
    until(&mut link, |group| {
        find(group, vasya).is_some_and(|v| v.suspended && !v.is_admin())
    })
    .await;
    order(
        &link,
        Command::Suspend {
            user: vasya,
            suspended: false,
        },
    );
    until(&mut link, |group| {
        find(group, vasya).is_some_and(|v| !v.suspended)
    })
    .await;

    order(&link, Command::Remove(borya));
    let refused = hear(&mut link, |update| match update {
        Update::Failed { text, .. } => Some(text),
        _ => None,
    });
    assert!(refused.await.contains("раньше тебя"));
    order(&link, Command::Remove(vasya));
    let now = until(&mut link, |group| find(group, vasya).is_none()).await;
    assert_eq!(now.gone, [(vasya, "Вася".to_string())]);
}

/// Whether the change was accepted, and the group that was told before that.
async fn answer(link: &mut Link) -> (Option<Group>, Result<(), String>) {
    let mut last = None;
    let answer = hear(link, |update| match update {
        Update::Group(group) => {
            last = Some(group);
            None
        }
        Update::RolesSaved => Some(Ok(())),
        Update::RolesFailed(why) => Some(Err(why)),
        _ => None,
    });
    let answer = answer.await;
    (last, answer)
}

#[tokio::test(flavor = "multi_thread")]
async fn admin_makes_a_role_and_gives_it() {
    let home = Home::new();
    let (_program, mut link, borya, [vasya]) = admin_and(&home, ["Вася"]).await;
    let (borya, vasya) = (borya.user(), vasya.user());
    let guide = RoleCard {
        name: "Проводник".into(),
        colour: 1,
        rights: Rights::of(&[Right::Invite]),
    };
    let create = RoleChange::Create {
        card: guide.clone(),
        holders: vec![vasya],
    };
    order(&link, Command::ChangeRoles(vec![create]));
    let (group, answer_) = answer(&mut link).await;
    assert_eq!(answer_, Ok(()));
    let group = group.expect("the group comes first, the answer after it");
    let [(role, card)] = &group.roles[..] else {
        panic!("there must be one: {:?}", group.roles);
    };
    assert_eq!(*card, guide);
    assert_eq!(find(&group, vasya).unwrap().role, Role::Own(*role));

    // Borya has made her an admin, so she decides nothing about him.
    let give = RoleChange::Give {
        user: borya,
        role: Role::Own(*role),
    };
    order(
        &link,
        Command::ChangeRoles(vec![RoleChange::Delete(*role), give]),
    );
    let (_, answer_) = answer(&mut link).await;
    assert!(answer_.is_err());
    // All of it or nothing.
    let unknown = RoleChange::Delete(RoleId(EventId([9; 32])));
    order(&link, Command::ChangeRoles(vec![unknown]));
    let (_, answer_) = answer(&mut link).await;
    assert!(answer_.is_err());
    order(
        &link,
        Command::GiveRole {
            user: vasya,
            role: Role::Member,
        },
    );
    let now = until(&mut link, |group| {
        find(group, vasya).is_some_and(|vasya| vasya.role == Role::Member)
    })
    .await;
    assert_eq!(now.roles.len(), 1, "the refused change has done nothing");
}

async fn invites(link: &mut Link) -> Vec<Invite> {
    hear(link, |update| match update {
        Update::Invites(invites) => Some(invites),
        _ => None,
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn open_invites_are_told() {
    let home = Home::new();
    let program = start(&home, &[]);
    let mut link = program.engine.attach();
    create(&link);
    let me = group(&mut link).await.me;
    order(&link, Command::Ask(Question::Invite));
    order(&link, Command::AskInvites);
    let open = invites(&mut link).await;
    let [invite] = &open[..] else {
        panic!("there must be one");
    };
    const DAY: u64 = 24 * 3_600_000;
    assert_eq!(invite.by, me);
    assert!((6 * DAY..=7 * DAY).contains(&invite.left_ms));
    order(&link, Command::CancelInvite(invite.id));
    assert!(invites(&mut link).await.is_empty());
}

async fn decisions(link: &mut Link, of: UserId) -> Vec<Decision> {
    order(link, Command::AskDecisions(of));
    hear(link, |update| match update {
        Update::Decisions { by, decisions } if by == of => Some(decisions),
        _ => None,
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn decision_is_undone() {
    let home = Home::new();
    let (_program, mut link, _borya, [vasya, galya]) = admin_and(&home, ["Вася", "Галя"]).await;
    let (thief, galya) = (vasya.user(), galya.user());
    order(
        &link,
        Command::GiveRole {
            user: thief,
            role: Role::Admin,
        },
    );
    until(&mut link, |group| {
        find(group, thief).is_some_and(Person::is_admin)
    })
    .await;
    let is_admin = async || {
        let people = vasya.people().await.unwrap();
        people
            .iter()
            .any(|p| p.user == thief && p.role == Role::Admin)
    };
    while !is_admin().await {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    vasya.remove(galya).await.unwrap();
    until(&mut link, |group| {
        group.gone.iter().any(|(user, _)| *user == galya)
    })
    .await;
    let made = decisions(&mut link, thief).await;
    let removed = made
        .iter()
        .find(|decision| decision.what == "удаление: Галя");
    let decision = removed.expect("it is not told").id;
    order(
        &link,
        Command::Disown {
            by: thief,
            decision,
        },
    );
    until(&mut link, |group| find(group, galya).is_some()).await;
    let left = decisions(&mut link, thief).await;
    assert!(left.iter().all(|other| other.id != decision));
}

// ---------- what a person decides about themselves ----------

async fn swear(link: &mut Link, deed: Deed, words: &str) -> Option<String> {
    let words = words.into();
    order(link, Command::Swear { deed, words });
    hear(link, |update| match update {
        Update::Sworn { trouble } => Some(trouble),
        _ => None,
    })
    .await
}

async fn outside(link: &mut Link) -> (Option<String>, bool) {
    hear(link, |update| match update {
        Update::Outside { trouble, has_group } => Some((trouble, has_group)),
        _ => None,
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn last_admin_stays() {
    let home = Home::new();
    let program = start(&home, &[]);
    let mut link = program.engine.attach();
    create(&link);
    let phrase = words(&mut link).await.unwrap();
    let before = group(&mut link).await;
    for deed in [Deed::Leave, Deed::StepDown] {
        let trouble = swear(&mut link, deed, &phrase).await;
        assert!(trouble.unwrap().contains("админ"));
        let trouble = swear(&mut link, deed, "не те слова").await;
        assert!(trouble.unwrap().contains("слов"));
    }
    program.engine.stop();
    let mut link = start(&home, &[]).engine.attach();
    assert!(group(&mut link).await == before);
}

/// Anya has joined Borya, and these are her 24 words.
async fn newcomer(home: &Home) -> (Program, Link, Core, String, UserId) {
    let at_borya = Home::new();
    let borya = Core::create(at_borya.config(&[]), "Наши", "Боря").await;
    std::mem::forget(at_borya);
    let borya = borya.unwrap();
    let program = start(home, &[&borya]);
    let mut link = program.engine.attach();
    let (invite, name) = (borya.invite().await.unwrap(), "Аня".into());
    order(&link, Command::Join { link: invite, name });
    let phrase = words(&mut link).await.unwrap();
    let me = group(&mut link).await.me;
    (program, link, borya, phrase, me)
}

#[tokio::test(flavor = "multi_thread")]
async fn member_leaves_and_friends_hear() {
    let home = Home::new();
    let (_program, mut link, borya, phrase, me) = newcomer(&home).await;
    assert_eq!(swear(&mut link, Deed::Leave, &phrase).await, None);
    until(&mut link, |group| group.standing == Standing::Out).await;
    let is_there = async || {
        let people = borya.people().await.unwrap();
        people.iter().any(|person| person.user == me)
    };
    while is_there().await {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    order(&link, Command::StartOver);
    assert_eq!(
        outside(&mut link).await,
        (None, false),
        "nothing to go back to"
    );
    create(&link);
    let new = group(&mut link).await;
    assert!(new.me != me && new.standing == Standing::Member);
}

/// Anya already sits at one computer, and the program is the second one.
#[tokio::test(flavor = "multi_thread")]
async fn second_computer_comes_in_and_cuts_the_first_off() {
    let (at_borya, desk, home) = (Home::new(), Home::new(), Home::new());
    let borya = Core::create(at_borya.config(&[]), "Наши", "Боря").await;
    let borya = borya.unwrap();
    let invite = borya.invite().await.unwrap();
    let first = Core::join(desk.config(&[&borya]), &invite, "Аня").await;
    let first = first.unwrap();
    let phrase = first.phrase().unwrap().unwrap();
    let program = start(&home, &[&borya, &first]);
    let mut link = program.engine.attach();
    let recover = Command::Recover {
        phrase: phrase.clone(),
        link: borya.device_link().await.unwrap(),
        others: Others::Kept,
    };
    order(&link, recover);
    let both = |group: &Group| {
        group.computers.len() == 2 && group.computers.iter().all(|one| one.is_online)
    };
    let here = until(&mut link, both).await;
    assert_eq!((here.me, here.standing), (first.user(), Standing::Member));
    assert_eq!(here.people.len(), 2, "it is not one more friend");
    let [this, other] = &here.computers[..] else {
        unreachable!()
    };
    assert!(this.is_this && !other.is_this);
    assert_eq!(this.name.as_deref(), Some("Windows"));

    let other = Deed::CutOff(other.device);
    assert!(swear(&mut link, other, "не те слова").await.is_some());
    assert_eq!(swear(&mut link, other, &phrase).await, None);
    let left = until(&mut link, |group| group.computers.len() == 1).await;
    assert!(left.computers[0].is_this && left.standing == Standing::Member);
}

/// Borya sits at two computers.
#[tokio::test(flavor = "multi_thread")]
async fn friend_with_two_computers_is_one() {
    let (home, bag) = (Home::new(), Home::new());
    let (program, link, borya, _) = two_friends(&home).await;
    let words = borya.phrase().unwrap().unwrap();
    let way = borya.device_link().await.unwrap();
    let others = aravan_core::Others::Kept;
    let laptop = Core::recover(bag.config(&[&borya]), &words, &way, others);
    let laptop = laptop.await.unwrap();
    // Now Anya knows the way to both.
    drop(link);
    program.engine.stop();
    let program = start(&home, &[&borya, &laptop]);
    let mut link = program.engine.attach();
    until_online(&laptop, 2).await;
    until_online(&borya, 2).await;
    order(&link, Command::AskPaths);
    let paths = hear(&mut link, |update| match update {
        Update::Paths(paths) => Some(paths.len()),
        _ => None,
    });
    assert_eq!(paths.await, 1);

    let friend = borya.user();
    borya.stop().await;
    until_online(&laptop, 1).await;
    // A new window is told everything.
    let mut link = program.engine.attach();
    let now = group(&mut link).await;
    assert!(now.people.len() == 2 && find(&now, friend).unwrap().online);
}

async fn until_online(core: &Core, count: usize) {
    let wait = async {
        while core.peers().await.unwrap().len() != count {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    timeout(PATIENCE, wait).await.expect("it has not changed");
}

#[tokio::test(flavor = "multi_thread")]
async fn cut_off_computer_comes_back_with_words() {
    let home = Home::new();
    let (program, _, borya, phrase, me) = newcomer(&home).await;
    let mut link = program.engine.attach();
    let this = group(&mut link).await.computers[0].device;
    assert_eq!(swear(&mut link, Deed::CutOff(this), &phrase).await, None);
    until(&mut link, |group| group.standing == Standing::CutOff).await;
    order(&link, Command::StartOver);
    outside(&mut link).await;
    let link_to_us = borya.device_link().await.unwrap();
    order(
        &link,
        Command::Recover {
            phrase,
            link: link_to_us,
            others: Others::Gone,
        },
    );
    let back = until(&mut link, |group| group.standing == Standing::Member).await;
    assert_eq!(back.me, me);
}

/// Anya was removed while her program was closed. Otherwise she might have
/// heard of it before the connection broke, and then she would be `Out`.
async fn unwelcome(home: &Home) -> (Program, Link, Core, UserId) {
    let (program, link, borya, _) = two_friends(home).await;
    let me = borya.people().await.unwrap();
    let me = me.iter().find(|p| p.user != borya.user()).unwrap().user;
    drop(link);
    program.engine.stop();
    borya.remove(me).await.unwrap();
    let program = start(home, &[&borya]);
    let mut link = program.engine.attach();
    until(&mut link, |group| group.standing == Standing::Unwelcome).await;
    (program, link, borya, me)
}

#[tokio::test(flavor = "multi_thread")]
async fn unwelcome_can_come_in_again() {
    let home = Home::new();
    let (_program, mut link, borya, me) = unwelcome(&home).await;
    order(&link, Command::StartOver);
    assert_eq!(outside(&mut link).await, (None, true));

    // One can think again.
    order(&link, Command::GoBack);
    assert_eq!(group(&mut link).await.me, me);
    order(&link, Command::StartOver);
    outside(&mut link).await;
    let (bad, name) = ("aravan://join/???".into(), "Аня".into());
    order(&link, Command::Join { link: bad, name });
    let (trouble, has_group) = outside(&mut link).await;
    assert!(trouble.unwrap().contains("Ссылка") && has_group);

    let (invite, name) = (borya.invite().await.unwrap(), "Аня".into());
    order(&link, Command::Join { link: invite, name });
    let back = until(&mut link, |group| group.standing == Standing::Member).await;
    assert!(back.me == me && back.people.len() == 2);
}

/// Files that are being sent hold the group for up to a minute.
#[tokio::test(flavor = "multi_thread")]
async fn window_leaves_the_group_at_once() {
    let home = Home::new();
    let (_program, mut link, ..) = two_friends(&home).await;
    order(&link, Command::StartOver);
    let is_first = hear(&mut link, |update| match update {
        Update::Busy => Some(true),
        Update::Outside { .. } => Some(false),
        _ => None,
    });
    assert!(is_first.await, "it waited for the end");
    outside(&mut link).await;
}

/// The way to another group may take a while, and the program may be closed.
#[tokio::test(flavor = "multi_thread")]
async fn group_is_still_there_if_the_way_out_was_cut_short() {
    let home = Home::new();
    let (program, mut link, _borya, me) = unwelcome(&home).await;
    order(&link, Command::StartOver);
    outside(&mut link).await;
    let nobody = vec![aravan_protocol::DeviceKey::from_seed([8; 32]).id()];
    let (group_id, invite) = (aravan_protocol::GroupId([1; 32]), EventId([2; 32]));
    let ticket = aravan_protocol::Ticket::new(group_id, invite, [5; 32], nobody).unwrap();
    let (dead, name) = (ticket.to_link(), "Аня".into());
    order(&link, Command::Join { link: dead, name });
    tokio::time::sleep(Duration::from_millis(700)).await;
    drop(link);
    program.engine.stop();
    let mut link = start(&home, &[]).engine.attach();
    assert_eq!(group(&mut link).await.me, me);
}

/// They are still a member in their own history.
#[tokio::test(flavor = "multi_thread")]
async fn unwelcome_can_found_a_group() {
    let home = Home::new();
    let (_program, mut link, _borya, me) = unwelcome(&home).await;
    order(&link, Command::StartOver);
    outside(&mut link).await;
    create(&link);
    let new = group(&mut link).await;
    assert!(new.me != me && new.people.len() == 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn new_name_of_the_group_comes_to_the_window() {
    let home = Home::new();
    let (_program, mut link, borya, []) = admin_and(&home, []).await;
    order(&link, Command::RenameGroup(" Поход ".into()));
    until(&mut link, |group| group.name == "Поход").await;
    borya.rename_group("Горы").await.unwrap();
    until(&mut link, |group| group.name == "Горы").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn names_are_changed() {
    let home = Home::new();
    let (_program, mut link, borya, []) = admin_and(&home, []).await;
    order(&link, new_channel("игры", false));
    order(&link, new_channel("Костёр", true));
    let find = |group: &Group, name: &str| {
        let channels = group.channels.iter().map(|it| (it.id, it.name.clone()));
        let rooms = group.rooms.iter().map(|it| (it.id, it.name.clone()));
        let mut all = channels.chain(rooms);
        all.find(|(_, known)| known == name).map(|(id, _)| id)
    };
    let group = until(&mut link, |group| find(group, "Костёр").is_some()).await;
    let (games, fire) = (
        find(&group, "игры").unwrap(),
        find(&group, "Костёр").unwrap(),
    );
    let (name, look) = (
        String::from("Шахматы"),
        ChannelLook {
            icon: 9,
            colour: 3,
            place: 4,
        },
    );
    order(
        &link,
        Command::ChangeChannel {
            channel: games,
            name,
            look,
        },
    );
    let group = until(&mut link, |group| find(group, "Шахматы") == Some(games)).await;
    let mut channels = group.channels.iter();
    assert!(channels.any(|channel| channel.id == games && channel.look == look));
    order(&link, Command::DeleteChannel(fire));
    order(&link, Command::DeleteChannel(games));
    until(&mut link, |group| {
        find(group, "Шахматы").is_none() && find(group, "Костёр").is_none()
    })
    .await;

    order(&link, Command::SetName("Анна".into()));
    until(&mut link, |group| {
        group.people.iter().any(|person| person.name == "Анна")
    })
    .await;
    let me = group.me;
    let heard = async {
        loop {
            let people = borya.people().await.unwrap();
            if people.iter().any(|p| p.user == me && p.name == "Анна") {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), heard)
        .await
        .expect("Borya knows");
}
