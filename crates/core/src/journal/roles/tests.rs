use super::*;
use crate::identity::Founding;
use crate::store::{Store, Stored};
use aravan_protocol::testkit::Actor;
use aravan_protocol::{
    Admission, Body, ChannelId, ChannelKind, EventId, Right, Timeline, VersionVector,
};

const NOW: u64 = 1_000_000;

/// Anya has founded the group. Borya and Vera are her friends.
struct Friends {
    dir: tempfile::TempDir,
    journal: Journal,
    anya: Identity,
    borya: Actor,
    vera: Actor,
    now: u64,
}

impl Friends {
    fn new() -> Friends {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("history.db")).unwrap();
        let founding = Founding::new(NOW).unwrap();
        let mut friends = Friends {
            journal: Journal::create(store, &founding, "Друзья").unwrap(),
            dir,
            anya: founding.keys.identity,
            borya: Actor::new(2, 2),
            vera: Actor::new(3, 3),
            now: NOW,
        };
        let group = friends.journal.group();
        for user in [friends.borya.user.id(), friends.vera.user.id()] {
            let via = Admission::ByAdmin;
            friends.write(None, Body::MemberAdd { user, via });
        }
        let last = friends.journal.store().last_own(&friends.anya.device.id());
        let last = last.unwrap().unwrap().content.hlc;
        for friend in [&mut friends.borya, &mut friends.vera] {
            friend.clock.follow(last);
            let device = friend.add_device(group, friends.now);
            friends.journal.receive(vec![device.raw], NOW).unwrap();
        }
        friends
    }

    fn write(&mut self, channel: Option<ChannelId>, body: Body) -> VerifiedEvent {
        self.now += 10;
        let written = self.journal.write(&self.anya, channel, body, self.now);
        written.unwrap()
    }

    fn change(&mut self, changes: Vec<RoleChange>) -> Vec<VerifiedEvent> {
        self.now += 10;
        let changed = self.journal.change_roles(&self.anya, changes, self.now);
        changed.unwrap()
    }

    fn create(&mut self, rights: &[Right], holders: &[UserId]) -> RoleId {
        let (card, holders) = (card(rights), holders.to_vec());
        let written = self.change(vec![RoleChange::Create { card, holders }]);
        RoleId(written[0].id)
    }

    fn channel(&self) -> Option<ChannelId> {
        Some(self.journal.channels().unwrap()[0].id)
    }

    /// Something that Borya has written at that time and that comes only now.
    fn hear_borya(&mut self, channel: Option<ChannelId>, body: Body, at: u64) -> Option<Stored> {
        let group = self.journal.group();
        let event = self.borya.emit(group, channel, body, at);
        self.journal.receive(vec![event.raw], self.now).unwrap();
        let found = self.journal.store().event(&event.id).unwrap();
        found.map(|(_, status)| status)
    }

    /// What everybody may do after each of the events that have come after
    /// `from`, one by one.
    fn rights_on_the_way(&self, from: usize) -> Vec<Vec<Rights>> {
        let events = self.journal.store().control_events().unwrap();
        let after = |count| {
            let timeline = Timeline::build(self.journal.group(), &events[..count]);
            let people = [self.borya.user.id(), self.vera.user.id()];
            people.map(|user| timeline.rights(&user)).to_vec()
        };
        (from..=events.len()).map(after).collect()
    }

    fn count(&self) -> usize {
        self.journal.store().control_events().unwrap().len()
    }
}

fn card(rights: &[Right]) -> RoleCard {
    RoleCard {
        name: "Помощник".into(),
        colour: 3,
        rights: Rights::of(rights),
    }
}

fn everyone(rights: &[Right]) -> RoleChange {
    RoleChange::Edit {
        role: None,
        card: card(rights),
    }
}

fn kinds(events: &[VerifiedEvent]) -> Vec<&str> {
    events.iter().map(|e| e.content.kind.as_str()).collect()
}

fn message(text: &str) -> Body {
    Body::MessageCreate {
        text: text.into(),
        reply_to: None,
        mentions: vec![],
        attachments: vec![],
    }
}

fn new_channel(name: &str) -> Body {
    Body::ChannelCreate {
        name: name.into(),
        kind: ChannelKind::Text,
    }
}

#[test]
fn new_group_keeps_channels_for_admins() {
    let mut friends = Friends::new();
    let roles = friends.journal.roles();
    assert_eq!(roles.everyone, Rights::of(&[Right::MakeStories]));
    assert_eq!(roles.founder, Some(friends.anya.user()));
    assert_eq!(roles.own, []);

    let refused = friends.hear_borya(None, new_channel("игры"), NOW + 100);
    assert_eq!(refused, Some(Stored::Rejected));
    friends.write(None, new_channel("кино"));
    friends.change(vec![everyone(&[Right::MakePlaces])]);
    let made = friends.hear_borya(None, new_channel("музыка"), NOW + 200);
    assert_eq!(made, Some(Stored::Accepted));
    let channels = friends.journal.channels().unwrap().into_iter();
    let names: Vec<_> = channels.map(|channel| channel.name).collect();
    assert_eq!(names, ["общий", "кино", "музыка"]);
}

/// The clock of whoever has lost the right may say anything.
#[test]
fn what_was_taken_away_does_not_work_yesterday() {
    for by_edit in [true, false] {
        let mut friends = Friends::new();
        let channel = friends.channel();
        let target = friends.write(channel, message("Собираемся в семь")).id;
        let role = friends.create(&[Right::Clean], &[friends.borya.user.id()]);
        let yesterday = friends.now + 1_000;
        friends.now += 100_000;
        friends.change(vec![match by_edit {
            true => RoleChange::Edit {
                role: Some(role),
                card: card(&[]),
            },
            false => RoleChange::Delete(role),
        }]);

        let delete = Body::MessageDelete { target };
        let deleted = friends.hear_borya(channel, delete, yesterday);
        assert_eq!(deleted, Some(Stored::Rejected));
        // On a train there was no connection, and nobody has to be sorry.
        let late = friends.hear_borya(channel, message("Я в поезде"), yesterday + 10);
        assert_eq!(late, Some(Stored::Accepted));
    }
}

#[test]
fn what_everyone_has_lost_does_not_work_yesterday() {
    let mut friends = Friends::new();
    friends.change(vec![everyone(&[Right::MakePlaces])]);
    let yesterday = friends.now + 1_000;
    let games = friends.hear_borya(None, new_channel("игры"), yesterday);
    assert_eq!(games, Some(Stored::Accepted));
    friends.now += 100_000;
    friends.change(vec![everyone(&[])]);

    let late = friends.hear_borya(None, new_channel("ещё игры"), yesterday + 10);
    assert_eq!(late, Some(Stored::Rejected));
    assert_eq!(friends.journal.channels().unwrap().len(), 2);
}

#[test]
fn roles_change_in_one_step() {
    let mut friends = Friends::new();
    let (borya, vera) = (friends.borya.user.id(), friends.vera.user.id());
    let old = friends.create(&[Right::Invite, Right::Clean], &[borya]);
    let other = friends.create(&[Right::DropPlaces], &[vera]);
    let from = friends.count();

    let edited = RoleCard {
        name: "Старший".into(),
        ..card(&[Right::Clean])
    };
    friends.change(vec![
        RoleChange::Delete(old),
        RoleChange::Edit {
            role: Some(other),
            card: edited.clone(),
        },
        RoleChange::Create {
            card: card(&[Right::DropPlaces]),
            holders: vec![vera],
        },
        RoleChange::Give {
            user: borya,
            role: Role::Own(other),
        },
    ]);
    let roles = friends.journal.roles().own;
    assert_eq!(roles.len(), 2);
    assert_eq!(roles[0], (other, edited));
    let people = friends.journal.people().unwrap();
    let role = |user| people.iter().find(|p| p.user == user).unwrap().role;
    assert_eq!(role(borya), Role::Own(other));
    assert_eq!(role(vera), Role::Own(roles[1].0));

    // Whoever hears of it in parts must not refuse what was allowed before and
    // is allowed after.
    let way = friends.rights_on_the_way(from);
    let (before, after) = (&way[0], &way[way.len() - 1]);
    assert!(before[0].has(Right::Clean) && after[0].has(Right::Clean));
    assert!(before[1].has(Right::DropPlaces) && after[1].has(Right::DropPlaces));
    for (step, now) in way.iter().enumerate() {
        assert!(now[0].has(Right::Clean), "Borya after {step}");
        assert!(now[1].has(Right::DropPlaces), "Vera after {step}");
    }
}

/// Friends keep the number of the role, but it says nothing any more.
#[test]
fn whoever_had_a_deleted_role_is_a_friend_like_any_other() {
    let mut friends = Friends::new();
    let borya = friends.borya.user.id();
    let role = friends.create(&[Right::Clean], &[borya]);
    friends.change(vec![RoleChange::Delete(role)]);
    let people = friends.journal.people().unwrap();
    let person = people.iter().find(|p| p.user == borya).unwrap();
    assert_eq!(person.role, Role::Member);
    let give = RoleChange::Give {
        user: borya,
        role: Role::Member,
    };
    assert_eq!(kinds(&friends.change(vec![give])), [""; 0]);
}

/// All of it or nothing.
#[test]
fn step_with_something_impossible_changes_nothing() {
    let mut friends = Friends::new();
    let from = friends.count();
    let nobody = RoleId(EventId([9; 32]));
    let changes = vec![
        everyone(&[Right::MakePlaces]),
        RoleChange::Create {
            card: card(&[]),
            holders: vec![],
        },
        RoleChange::Delete(nobody),
    ];
    let changed = friends
        .journal
        .change_roles(&friends.anya, changes, friends.now);
    assert!(changed.is_err());
    assert_eq!(friends.count(), from);
}

#[test]
fn giving_a_right_writes_one_event() {
    let mut friends = Friends::new();
    let (borya, vera) = (friends.borya.user.id(), friends.vera.user.id());
    let role = friends.create(&[Right::Clean], &[borya]);
    let edit = |rights| RoleChange::Edit {
        role: Some(role),
        card: card(rights),
    };
    let more = [Right::Clean, Right::Invite];
    assert_eq!(kinds(&friends.change(vec![edit(&more)])), ["role.edit"]);
    // The same again is nothing at all.
    let give = |user| RoleChange::Give {
        user,
        role: Role::Own(role),
    };
    let same = vec![
        edit(&more),
        everyone(&[Right::MakeStories]),
        give(borya),
        RoleChange::Give {
            user: vera,
            role: Role::Member,
        },
    ];
    assert_eq!(kinds(&friends.change(same)), [""; 0]);
    assert_eq!(kinds(&friends.change(vec![give(vera)])), ["member.role"]);
    // Those who lose something are looked at, each of them once.
    let less = vec![edit(&[]), everyone(&[])];
    let expected = ["role.edit", "role.edit", "member.seen", "member.seen"];
    assert_eq!(kinds(&friends.change(less)), expected);
}

/// Their links must not close only because the right comes from another role now.
#[test]
fn links_stay_if_the_right_only_moves() {
    let mut friends = Friends::new();
    let borya = friends.borya.user.id();
    let old = friends.create(&[Right::Invite], &[borya]);
    let group = friends.journal.group();
    let (_, invite) = friends.borya.invite(group, friends.now, 5);
    friends
        .journal
        .receive(vec![invite.raw.clone()], NOW)
        .unwrap();
    let changes = vec![
        RoleChange::Create {
            card: card(&[Right::Invite]),
            holders: vec![borya],
        },
        RoleChange::Delete(old),
    ];
    let expected = ["role.create", "member.role", "role.delete"];
    assert_eq!(kinds(&friends.change(changes)), expected);
    let anya = friends.anya.clone();
    let now = friends.now;
    assert_eq!(friends.journal.confirm_guests(&anya, now).unwrap(), []);
    assert_eq!(friends.journal.timeline().check_invite(&invite.id), Ok(()));

    friends.change(vec![RoleChange::Give {
        user: borya,
        role: Role::Member,
    }]);
    assert!(friends.journal.timeline().check_invite(&invite.id).is_err());
}

#[test]
fn rights_come_back_after_a_restart() {
    let mut friends = Friends::new();
    let borya = friends.borya.user.id();
    friends.create(&[Right::Clean], &[borya]);
    let rights = |journal: &Journal| journal.timeline().rights(&borya);
    let (roles, before) = (friends.journal.roles(), rights(&friends.journal));
    assert!(before.has(Right::Clean));

    let (dir, own) = (friends.dir, friends.anya.device.id());
    drop(friends.journal);
    let store = Store::open(&dir.path().join("history.db")).unwrap();
    let journal = Journal::open(store, own, friends.now).unwrap().unwrap();
    assert_eq!(rights(&journal), before);
    assert_eq!(journal.roles(), roles);
}

#[test]
fn computer_that_was_cut_off_may_do_nothing() {
    let mut friends = Friends::new();
    let anya = friends.anya.user();
    assert_eq!(friends.journal.own_rights(&anya), Rights::ALL);
    let borya = friends.borya.user.id();
    let store = Store::open_in_memory().unwrap();
    let group = friends.journal.group();
    let mut at_borya = Journal::empty(store, group, friends.borya.device.id()).unwrap();
    let copy = |from: &Journal, to: &mut Journal| {
        let all = VersionVector::default().missing_from(from.have());
        let all = from.load(&from.outgoing(&all).unwrap()).unwrap();
        to.receive(all, NOW).unwrap();
    };
    copy(&friends.journal, &mut at_borya);
    let everyones = Rights::of(&[Right::MakeStories]);
    assert_eq!(at_borya.own_rights(&borya), everyones);
    friends.write(
        None,
        Body::DeviceRevoke {
            user: borya,
            device: friends.borya.device.id(),
            last_valid_seq: 1,
            owner_sig: None,
        },
    );
    copy(&friends.journal, &mut at_borya);
    assert_eq!(at_borya.own_rights(&borya), Rights::NONE);
}
