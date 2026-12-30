use aravan_core::journal::RoleChange;
use aravan_protocol::{Right, Rights, RoleCard};

use super::*;

fn helper(rights: &[Right]) -> RoleCard {
    RoleCard {
        name: "Помощник".into(),
        colour: 3,
        rights: Rights::of(rights),
    }
}

fn everyone(rights: &[Right]) -> RoleChange {
    let card = helper(rights);
    RoleChange::Edit { role: None, card }
}

async fn may(core: &Core, right: Right) -> bool {
    core.rights().await.unwrap().has(right)
}

async fn knows(core: &Core, friends: usize) {
    eventually("all the friends", || async {
        let devices = core.node().journal(|j| j.active_devices());
        devices.await.unwrap().len() == friends
    })
    .await;
}

/// The admin is asleep, and the guest comes in all the same.
#[tokio::test(flavor = "multi_thread")]
async fn friend_with_a_role_invites_a_guest() {
    let (at_anya, at_borya, at_vera) = (Home::new(), Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    knows(&anya, 2).await;
    assert!(!may(&borya, Right::Invite).await);
    assert!(may(&anya, Right::Judge).await);
    let create = RoleChange::Create {
        card: helper(&[Right::Invite, Right::Judge]),
        holders: vec![borya.user()],
    };
    anya.change_roles(vec![create]).await.unwrap();
    eventually("the right", || may(&borya, Right::Invite)).await;
    assert!(!may(&borya, Right::Judge).await, "only admins judge");
    let role = borya.roles().await.unwrap().own[0].0;
    assert_eq!(role_of(&borya, borya.user()).await, Some(Role::Own(role)));

    anya.stop().await;
    let vera = at_vera.join(&borya, "Вера").await;
    assert_eq!(vera.people().await.unwrap().len(), 3);
    let anya = at_anya.open(&[&borya, &vera]).await;
    eventually("the news", || async {
        anya.people().await.unwrap().len() == 3
    })
    .await;

    // From now on the guest does not depend on whoever has invited them.
    eventually("the confirmation", || async {
        let decisions = borya.decisions_of(anya.user()).await.unwrap();
        decisions.iter().any(|d| d.about == ["Вера"])
    })
    .await;
    anya.remove(borya.user()).await.unwrap();
    eventually("the removal", || async {
        vera.people().await.unwrap().len() == 2
    })
    .await;
    assert_eq!(vera.standing().await.unwrap(), Standing::Member);
}

#[tokio::test(flavor = "multi_thread")]
async fn lost_right_closes_the_link_at_everyone() {
    let [at_anya, at_borya, at_vera, at_gena] = std::array::from_fn(|_| Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    let vera = at_vera.join(&anya, "Вера").await;
    knows(&anya, 3).await;
    let invites = &[Right::Invite, Right::MakeStories];
    anya.change_roles(vec![everyone(invites)]).await.unwrap();
    eventually("the right", || may(&borya, Right::Invite)).await;
    let link = borya.invite().await.unwrap();
    let id = Ticket::from_link(&link).unwrap().invite;
    for core in [&anya, &vera] {
        eventually("the invite", || async {
            core.invites().await.unwrap().iter().any(|i| i.id == id)
        })
        .await;
    }

    anya.change_roles(vec![everyone(&[])]).await.unwrap();
    for host in [&anya, &borya, &vera] {
        eventually("the end of it", || async {
            host.invites().await.unwrap().is_empty()
        })
        .await;
        let late = Core::join(at_gena.config(&[host]), &link, "Гена").await;
        assert!(
            matches!(&late, Err(CoreError::Join(JoinError::Refused(_)))),
            "{:?}",
            late.err()
        );
    }
    assert_eq!(anya.people().await.unwrap().len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn channels_are_renamed_by_those_who_may() {
    let usual = ChannelLook::default();
    let at_borya = Home::new();
    let anya = Home::new().create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    let games = anya
        .add_channel("ирги", ChannelKind::Text, usual)
        .await
        .unwrap();
    let names = async |core: &Core| {
        let channels = core.channels().await.unwrap().into_iter();
        channels.map(|channel| channel.name).collect::<Vec<_>>()
    };
    eventually("the channel", || async { names(&borya).await.len() == 2 }).await;
    let refused = borya.change_channel(games, "игры", usual).await;
    assert!(matches!(refused, Err(e) if is(&e, Reject::NotAllowed)));
    let places = everyone(&[Right::MakePlaces]);
    anya.change_roles(vec![places]).await.unwrap();
    eventually("the right", || may(&borya, Right::MakePlaces)).await;
    borya.change_channel(games, " игры ", usual).await.unwrap();
    eventually("the name", || async {
        names(&anya).await == ["общий", "игры"]
    })
    .await;
    let nameless = anya.change_channel(games, " ", usual).await;
    assert!(matches!(nameless, Err(CoreError::NoName)));
    let refused = borya.delete_channel(games).await;
    assert!(matches!(refused, Err(e) if is(&e, Reject::NotAllowed)));
}

/// Only admins change roles, whatever their program says.
#[tokio::test(flavor = "multi_thread")]
async fn others_do_not_change_roles() {
    let at_borya = Home::new();
    let anya = Home::new().create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    let before = borya.roles().await.unwrap();
    assert_eq!(before.founder, Some(anya.user()));
    let give = RoleChange::Give {
        user: borya.user(),
        role: Role::Admin,
    };
    for change in [everyone(&[Right::Clean]), give] {
        let refused = borya.change_roles(vec![change]).await;
        assert!(matches!(refused, Err(e) if is(&e, Reject::NotAdmin)));
    }
    assert_eq!(borya.roles().await.unwrap(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn group_is_renamed_by_the_founder_and_by_those_who_may() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    knows(&anya, 2).await;
    assert!(borya.rename_group("Поход").await.is_err());
    assert!(matches!(
        anya.rename_group(" ").await,
        Err(CoreError::NoName)
    ));

    anya.rename_group(" Поход ").await.unwrap();
    eventually("the new name", || async {
        borya.group_name().await.unwrap() == "Поход"
    })
    .await;

    let rights = everyone(&[Right::NameGroup]);
    anya.change_roles(vec![rights]).await.unwrap();
    eventually("the right", || may(&borya, Right::NameGroup)).await;
    borya.rename_group("Горы").await.unwrap();
    eventually("the name by a friend", || async {
        anya.group_name().await.unwrap() == "Горы"
    })
    .await;
}
