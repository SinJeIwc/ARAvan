//! What an admin does with the group.

use aravan_ui::link::{Decision, Invite, Standing};

use super::*;

/// Borya has the group, Anya is an admin after him, and there are others.
async fn admin_and<const N: usize>(
    home: &Home,
    names: [&str; N],
) -> (Program, Link, Core, [Core; N]) {
    let (program, mut link, borya, _) = two_friends(home).await;
    let people = borya.people().await.unwrap();
    let anya = people
        .iter()
        .find(|person| person.name == "Аня")
        .unwrap()
        .user;
    borya.set_role(anya, Role::Admin).await.unwrap();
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
        me.is_some_and(|me| me.admin) && known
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
        Command::SetAdmin {
            user: vasya,
            admin: true,
        },
    );
    let now = until(&mut link, |group| {
        find(group, vasya).is_some_and(|v| v.admin)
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
        find(group, vasya).is_some_and(|v| v.suspended && !v.admin)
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
        Command::SetAdmin {
            user: thief,
            admin: true,
        },
    );
    until(&mut link, |group| {
        find(group, thief).is_some_and(|v| v.admin)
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
