//! Who is in the group: every rule of the membership table in docs/protocol.

use std::sync::LazyLock;

use aravan_protocol::testkit::{Actor, two_member_group};
use aravan_protocol::*;
use proptest::prelude::*;

fn verdict(t: &Timeline, event: &VerifiedEvent) -> Result<(), Reject> {
    t.control_verdict(&event.id).expect("a control event")
}

fn add(user: &Actor) -> Body {
    Body::MemberAdd {
        user: user.user.id(),
        via: Admission::ByAdmin,
    }
}

fn remove(user: &Actor) -> Body {
    Body::MemberRemove {
        user: user.user.id(),
        seen: user.seen(),
        owner_sig: None,
    }
}

fn role(user: &Actor, role: Role) -> Body {
    Body::MemberRole {
        user: user.user.id(),
        role,
        seen: user.seen(),
        owner_sig: None,
    }
}

fn suspend(user: &Actor, suspended: bool) -> Body {
    Body::MemberSuspend {
        user: user.user.id(),
        suspended,
        seen: user.seen(),
    }
}

fn revoke(device: &Actor, last_valid_seq: u64) -> Body {
    revoke_but(device, last_valid_seq, vec![])
}

/// Those who have come in with invites of the device stay.
fn revoke_but(device: &Actor, last_valid_seq: u64, guests: Guests) -> Body {
    Body::DeviceRevoke {
        device: device.device.id(),
        last_valid_seq,
        guests,
        owner_sig: None,
    }
}

fn message() -> Body {
    Body::MessageCreate {
        text: "привет".into(),
        reply_to: None,
        mentions: vec![],
        attachments: vec![],
    }
}

const SALT: [u8; SALT_BYTES] = [9; SALT_BYTES];
const CHANNEL: Option<ChannelId> = Some(ChannelId(EventId([7; 32])));

fn join(user: &Actor, ticket: &Ticket) -> Body {
    Body::MemberAdd {
        user: user.user.id(),
        via: Admission::Invite(ticket.pass(user.user.id())),
    }
}

fn admins(t: &Timeline) -> Vec<UserId> {
    let admins = t.members().iter().filter(|(_, m)| m.role == Role::Admin);
    admins.map(|(user, _)| *user).collect()
}

#[test]
fn creator_becomes_admin() {
    let mut anya = Actor::new(1, 1);
    let (g, created) = anya.create_group(1_000);
    let t = Timeline::build(g, std::slice::from_ref(&created));
    assert_eq!(verdict(&t, &created), Ok(()));
    let member = &t.members()[&anya.user.id()];
    assert_eq!((member.role, member.suspended), (Role::Admin, false));
    assert!(t.device_ok(&anya.user.id(), &anya.device.id(), 1));
}

#[test]
fn genesis_must_match_the_group_and_be_the_first_event() {
    let anya = Actor::new(1, 1);
    let start = Hlc { ms: 1_000, c: 0 };
    let g = GroupId::derive(anya.user.id(), anya.device.id(), start, [1; 16]);
    let create = |author: &Actor, nonce, cert_group, after, hlc| {
        let body = Body::GroupCreate {
            nonce,
            name: "test".into(),
            cert: author.user.certify(cert_group, author.device.id()),
        };
        let (user, device) = (author.user.id(), author.device.id());
        let body = body.seal(SALT).unwrap();
        let content = EventContent::new(g, user, device, after, hlc, None, &body);
        author.sign(content, body.bytes)
    };
    let good = create(&anya, [1; 16], g, None, start);
    let t = Timeline::build(g, std::slice::from_ref(&good));
    assert_eq!(verdict(&t, &good), Ok(()));
    let head = Head {
        seq: 1,
        id: EventId([0; 32]),
        hlc: Hlc::default(),
    };
    let earlier = Hlc { ms: 0, c: 0 };
    for bad in [
        create(&anya, [2; 16], g, None, start),
        create(&Actor::new(2, 2), [1; 16], g, None, start),
        create(&Actor::new(1, 5), [1; 16], g, None, start),
        create(&anya, [1; 16], GroupId([0; 32]), None, start),
        create(&anya, [1; 16], g, Some(head), start),
        create(&anya, [1; 16], g, None, earlier),
    ] {
        let t = Timeline::build(g, std::slice::from_ref(&bad));
        assert_eq!(verdict(&t, &bad), Err(Reject::BadGenesis));
        assert!(t.members().is_empty());
    }
}

/// The creator key is stolen, and its thief founds the group again at time 0.
#[test]
fn stolen_creator_key_cannot_found_the_group_again() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    events.push(anya.emit(g, None, role(&borya, Role::Admin), 4_000));
    events.push(anya.declare(g, remove(&anya), 5_000));
    let mut thief = Actor::new(1, 77);
    let body = Body::GroupCreate {
        nonce: [1; 16],
        name: "mine".into(),
        cert: thief.user.certify(g, thief.device.id()),
    };
    let again = thief.emit_at(g, None, body, Hlc { ms: 0, c: 0 });
    events.push(again.clone());
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &again), Err(Reject::BadGenesis));
    assert_eq!(admins(&t), [borya.user.id()]);
    let said = borya.emit(g, CHANNEL, message(), 6_000);
    assert_eq!(t.verdict(&said, None), Verdict::Accept);
}

/// Two foundings that differ only in the name.
#[test]
fn only_one_of_two_equal_foundings_counts() {
    let (g, anya, _, mut events) = two_member_group();
    let Body::GroupCreate { nonce, cert, .. } = events[0].body().unwrap() else {
        panic!("not a founding");
    };
    let name = "other".into();
    let twin = Body::GroupCreate { nonce, name, cert };
    let (user, device, hlc) = (anya.user.id(), anya.device.id(), events[0].content.hlc);
    let twin = twin.seal(SALT).unwrap();
    let content = EventContent::new(g, user, device, None, hlc, None, &twin);
    let twin = anya.sign(content, twin.bytes);
    events.push(twin.clone());
    let t = Timeline::build(g, &events);
    let mut verdicts = [verdict(&t, &events[0]), verdict(&t, &twin)];
    verdicts.sort_by_key(|v| v.is_err());
    assert_eq!(verdicts, [Ok(()), Err(Reject::BadGenesis)]);
    assert_eq!(t.members().len(), 2);
}

#[test]
fn events_before_the_group_or_for_another_group_are_rejected() {
    let (g, mut anya, borya, mut events) = two_member_group();
    let early = anya.emit_at(g, None, remove(&borya), Hlc { ms: 1, c: 0 });
    let foreign = anya.emit(GroupId([0; 32]), None, remove(&borya), 4_000);
    events.extend([early.clone(), foreign.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &early), Err(Reject::NoGroup));
    assert_eq!(verdict(&t, &foreign), Err(Reject::WrongGroup));
    assert_eq!(t.members().len(), 2);
}

#[test]
fn admin_adds_member_and_member_adds_device() {
    let (g, _, borya, events) = two_member_group();
    let t = Timeline::build(g, &events);
    let (user, device) = (borya.user.id(), borya.device.id());
    let at = |ms| t.status_at(&user, &(Hlc { ms, c: 0 }, EventId([0; 32])).into());
    assert_eq!(at(1_500), Status::NotMember);
    assert_eq!(at(9_000), Status::Active(Role::Member));
    assert!(t.device_ok(&user, &device, 1));
    assert_eq!(t.members()[&user].devices[&device], None);
}

#[test]
fn status_changes_only_after_the_event_itself() {
    let (g, _, borya, events) = two_member_group();
    let t = Timeline::build(g, &events);
    let added = events[1].order_key();
    assert_eq!(
        t.status_at(&borya.user.id(), &added.into()),
        Status::NotMember
    );
    let next = (Hlc { c: 1, ..added.0 }, added.1);
    let status = t.status_at(&borya.user.id(), &next.into());
    assert_eq!(status, Status::Active(Role::Member));
}

/// Borya has been suspended, and nobody else has to be looked at again.
#[test]
fn only_what_a_change_concerns_is_judged_again() {
    let (g, mut anya, borya, mut events) = two_member_group();
    let before = Timeline::build(g, &events);
    let suspended = anya.emit(g, None, suspend(&borya, true), 5_000);
    events.push(suspended.clone());
    let after = Timeline::build(g, &events);

    let mut again = Rejudge::default();
    after.compare(&before, &mut again);
    assert_eq!(again.authors, [borya.user.id()].into());
    assert_eq!(again.events, [suspended.id].into());

    let mut nothing = Rejudge::default();
    after.compare(&after, &mut nothing);
    assert_eq!(nothing, Rejudge::default());
}

#[test]
fn content_events_are_not_judged_here() {
    let (g, mut anya, _, mut events) = two_member_group();
    let body = Body::ProfileUpdate {
        name: "Аня".into(),
        avatar: None,
    };
    let profile = anya.emit(g, None, body, 4_000);
    events.push(profile.clone());
    assert_eq!(
        Timeline::build(g, &events).control_verdict(&profile.id),
        None
    );
}

#[test]
fn undecodable_control_event_is_rejected() {
    let (g, mut anya, borya, mut events) = two_member_group();
    let broken = anya.emit(g, None, remove(&borya), 4_000);
    let broken = anya.alter(&broken, |_, body| body.truncate(20));
    events.push(broken.clone());
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &broken), Err(Reject::BadBody));
    assert_eq!(t.members().len(), 2);
}

#[test]
fn non_admin_cannot_manage_members() {
    let (g, anya, mut borya, mut events) = two_member_group();
    let vasya = Actor::new(3, 3);
    let bodies = [
        add(&vasya),
        remove(&anya),
        role(&borya, Role::Admin),
        suspend(&anya, true),
        revoke(&anya, 0),
    ];
    let attempts = bodies.map(|body| borya.emit(g, None, body, 4_000));
    events.extend(attempts.clone());
    let t = Timeline::build(g, &events);
    for attempt in &attempts {
        assert_eq!(verdict(&t, attempt), Err(Reject::NotAdmin));
    }
    assert_eq!(admins(&t), [anya.user.id()]);
}

#[test]
fn outsider_can_do_nothing() {
    let (g, anya, _, mut events) = two_member_group();
    let mut vasya = Actor::new(3, 3);
    let attempts = [
        vasya.add_device(g, 4_000),
        vasya.emit(g, None, remove(&anya), 4_000),
    ];
    events.extend(attempts.clone());
    let t = Timeline::build(g, &events);
    for attempt in &attempts {
        assert_eq!(verdict(&t, attempt), Err(Reject::NotMember));
    }
}

#[test]
fn adding_a_member_twice_is_rejected() {
    let (g, mut anya, borya, mut events) = two_member_group();
    let again = anya.emit(g, None, add(&borya), 4_000);
    events.push(again.clone());
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &again), Err(Reject::AlreadyMember));
}

#[test]
fn managing_someone_who_is_not_a_member_is_rejected() {
    let (g, mut anya, _, mut events) = two_member_group();
    let vasya = Actor::new(3, 3);
    let bodies = [
        remove(&vasya),
        role(&vasya, Role::Admin),
        suspend(&vasya, true),
    ];
    let attempts = bodies.map(|body| anya.emit(g, None, body, 4_000));
    events.extend(attempts.clone());
    let t = Timeline::build(g, &events);
    for attempt in &attempts {
        assert_eq!(verdict(&t, attempt), Err(Reject::NotMember));
    }
}

#[test]
fn member_can_leave() {
    let (g, _, mut borya, mut events) = two_member_group();
    let leave = borya.declare(g, remove(&borya), 4_000);
    events.push(leave.clone());
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &leave), Ok(()));
    assert!(!t.members().contains_key(&borya.user.id()));
}

/// Otherwise the owner would never get back what the thief has thrown away.
#[test]
fn thief_of_a_computer_cannot_give_up_the_rights_of_its_owner() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    events.push(anya.emit(g, None, role(&borya, Role::Admin), 4_000));
    let last = anya.seq();
    let strikes = [
        anya.emit(g, None, remove(&anya), 5_000),
        anya.emit(g, None, role(&anya, Role::Member), 5_001),
        borya.emit(g, None, remove(&borya), 5_002),
    ];
    let not_the_owner = Actor::new(9, 9);
    let hlc = Hlc { ms: 5_003, c: 0 };
    let body = remove(&anya).sign_by_owner(&not_the_owner.user, g, anya.device.id(), hlc);
    let forged = anya.emit_at(g, None, body, hlc);
    events.extend(strikes.clone());
    events.push(forged.clone());
    let t = Timeline::build(g, &events);
    for strike in strikes.iter().chain([&forged]) {
        assert_eq!(verdict(&t, strike), Err(Reject::NeedsOwnerKey));
    }
    assert_eq!(admins(&t).len(), 2);

    // The thief can remove everyone else. With the 24 words that is undone.
    let removed = anya.emit(g, None, remove(&borya), 6_000);
    events.push(removed.clone());
    assert_eq!(Timeline::build(g, &events).members().len(), 1);
    let mut new = Actor::new(1, 5);
    events.push(new.add_device(g, 7_000));
    events.push(new.declare(g, revoke(&anya, last), 7_001));
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &removed), Err(Reject::BadDevice));
    assert_eq!(admins(&t).len(), 2);
}

/// The owner has signed it for one event, and everyone can read it there.
#[test]
fn what_the_owner_has_signed_cannot_be_used_again() {
    let (g, mut anya, borya, mut events) = two_member_group();
    let guest = Actor::new(3, 3);
    let (ticket, created) = anya.invite(g, 3_500, 1);
    let mut thief = Actor::new(1, 1);
    let joined = anya.emit(g, None, join(&guest, &ticket), 4_000);
    let mut new = Actor::new(1, 5);
    let guests = vec![(created.id, guest.user.id())];
    let revoked = |last| revoke_but(&anya, last, guests.clone());
    let body = revoked(anya.seq());
    events.extend([created, joined.clone(), new.add_device(g, 100_000)]);
    let genuine = new.declare(g, body, 100_001);
    thief.head = Some(joined.head());
    let copy = thief.emit(g, None, genuine.body().unwrap(), 3_000);
    events.extend([genuine.clone(), copy.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &genuine), Ok(()));
    assert_eq!(verdict(&t, &copy), Err(Reject::NeedsOwnerKey));
    assert_eq!(verdict(&t, &joined), Ok(()));
    assert!(t.members().contains_key(&borya.user.id()));
}

#[test]
fn of_two_admins_who_remove_each_other_the_senior_one_stays() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    events.push(anya.emit(g, None, role(&borya, Role::Admin), 4_000));
    let hlc = Hlc { ms: 5_000, c: 0 };
    let removals = [
        anya.emit_at(g, None, remove(&borya), hlc),
        borya.emit_at(g, None, remove(&anya), hlc),
    ];
    events.extend(removals.clone());
    let t = Timeline::build(g, &events);

    assert_eq!(admins(&t), [anya.user.id()]);
    assert_eq!(verdict(&t, &removals[0]), Ok(()));
    assert!(verdict(&t, &removals[1]).is_err());
}

/// Anya founds the group, Borya is an admin since 4000 ms and Vasya since 5000.
fn three_admins() -> (GroupId, [Actor; 3], Vec<VerifiedEvent>) {
    let (g, mut anya, borya, mut events) = two_member_group();
    let mut vasya = Actor::new(3, 3);
    events.extend([
        anya.emit(g, None, add(&vasya), 3_100),
        vasya.add_device(g, 3_200),
        anya.emit(g, None, role(&borya, Role::Admin), 4_000),
        anya.emit(g, None, role(&vasya, Role::Admin), 5_000),
    ]);
    (g, [anya, borya, vasya], events)
}

#[test]
fn admin_decides_only_about_those_who_became_admins_later() {
    let (g, [mut anya, mut borya, mut vasya], events) = three_admins();
    let judge = |decision: VerifiedEvent| {
        let events = [&events[..], std::slice::from_ref(&decision)].concat();
        verdict(&Timeline::build(g, &events), &decision)
    };
    for about in [
        |who: &Actor| remove(who),
        |who: &Actor| role(who, Role::Member),
        |who: &Actor| revoke(who, 1),
    ] {
        let (senior, junior) = (about(&borya), about(&vasya));
        let up = vasya.emit(g, None, senior.clone(), 6_000);
        assert_eq!(judge(up), Err(Reject::NotSenior));
        assert_eq!(judge(borya.emit(g, None, junior, 6_000)), Ok(()));
        assert_eq!(judge(anya.emit(g, None, senior, 6_000)), Ok(()));
        let up = borya.emit(g, None, about(&anya), 6_000);
        assert_eq!(judge(up), Err(Reject::NotSenior));
    }
}

#[test]
fn an_admin_made_admin_again_does_not_become_junior() {
    let (g, [anya, mut borya, _], mut events) = three_admins();
    let again = borya.emit(g, None, role(&anya, Role::Admin), 6_000);
    let strike = borya.emit(g, None, remove(&anya), 7_000);
    events.extend([again.clone(), strike.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &again), Ok(()));
    assert_eq!(verdict(&t, &strike), Err(Reject::NotSenior));
}

/// Someone who was an admin once and is one again starts from the end.
#[test]
fn returned_admin_is_the_most_junior() {
    let (g, [mut anya, mut borya, mut vasya], mut events) = three_admins();
    events.extend([
        anya.emit(g, None, role(&borya, Role::Member), 6_000),
        anya.emit(g, None, role(&borya, Role::Admin), 7_000),
    ]);
    let up = borya.emit(g, None, remove(&vasya), 8_000);
    let down = vasya.emit(g, None, remove(&borya), 9_000);
    events.extend([up.clone(), down.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &up), Err(Reject::NotSenior));
    assert_eq!(verdict(&t, &down), Ok(()));
}

/// Borya was removed at 60 s and writes as if it were 50 s, when he was still
/// an admin. Anya had not seen any of that when she removed him.
#[test]
fn removed_admin_cannot_strike_back_from_the_past() {
    let (g, [mut anya, mut borya, vasya], mut events) = three_admins();
    events.push(anya.emit(g, None, remove(&borya), 60_000));
    let strikes = [
        remove(&anya),
        remove(&vasya),
        role(&vasya, Role::Member),
        revoke(&vasya, 0),
        add(&Actor::new(4, 4)),
    ];
    let hlc = |c| Hlc { ms: 50_000, c };
    let strikes = (0..).zip(strikes);
    let mut strikes: Vec<_> = strikes
        .map(|(c, body)| borya.emit_at(g, None, body, hlc(c)))
        .collect();
    // There would be nobody to remove any more.
    for body in [role(&borya, Role::Member), remove(&borya)] {
        strikes.push(borya.declare_at(g, body, hlc(10)));
    }
    events.extend(strikes.clone());
    let t = Timeline::build(g, &events);
    for strike in &strikes {
        assert_eq!(verdict(&t, strike), Err(Reject::NotMember));
    }
    let mut left = [anya.user.id(), vasya.user.id()];
    left.sort();
    assert_eq!(admins(&t), left);
    assert_eq!(t.members().len(), 2);
}

#[test]
fn demoted_admin_cannot_strike_back_from_the_past() {
    let (g, [mut anya, mut borya, vasya], mut events) = three_admins();
    events.push(anya.emit(g, None, role(&borya, Role::Member), 60_000));
    let hlc = |c| Hlc { ms: 50_000, c };
    let strike = borya.emit_at(g, None, remove(&vasya), hlc(0));
    let alibi = borya.emit_at(g, None, role(&borya, Role::Member), hlc(1));
    events.extend([strike.clone(), alibi.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &strike), Err(Reject::NotAdmin));
    assert_eq!(verdict(&t, &alibi), Err(Reject::NotAdmin));
    assert_eq!(t.members().len(), 3);
}

#[test]
fn device_revoked_by_an_admin_is_cut_whatever_its_time_says() {
    let (g, [mut anya, mut borya, vasya], mut events) = three_admins();
    let last = borya.seq();
    events.push(anya.emit(g, None, revoke(&borya, last), 60_000));
    let hlc = Hlc { ms: 50_000, c: 0 };
    let strike = borya.emit_at(g, None, remove(&vasya), hlc);
    events.push(strike.clone());
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &strike), Err(Reject::BadDevice));
    assert_eq!(t.members().len(), 3);
}

/// He leaves himself, says that everything he will ever write was written before
/// that, and goes on deciding with an early date. A senior admin removes him
/// once more, though he is not in the group.
#[test]
fn someone_who_has_left_can_still_be_removed() {
    let (g, [mut anya, mut borya, vasya], mut events) = three_admins();
    let real = remove(&borya);
    let mut lie = borya.seen();
    lie.devices[0].1 = u64::MAX;
    let leave = Body::MemberRemove {
        user: borya.user.id(),
        seen: lie,
        owner_sig: None,
    };
    events.push(borya.declare(g, leave, 60_000));
    let strike = borya.emit_at(g, None, remove(&vasya), Hlc { ms: 50_000, c: 0 });
    events.push(strike.clone());
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &strike), Ok(()));

    let again = anya.emit(g, None, real, 70_000);
    events.push(again.clone());
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &again), Ok(()));
    assert_eq!(verdict(&t, &strike), Err(Reject::NotMember));
    assert!(t.members().contains_key(&vasya.user.id()));
}

/// Borya removes Vasya, and Anya does it too, though there is nothing left to
/// do. When the removal by Borya falls, that of Anya still stands.
#[test]
fn a_decision_counts_even_if_another_one_was_first() {
    let (g, [mut anya, mut borya, mut vasya], mut events) = three_admins();
    let gena = Actor::new(4, 4);
    let (about_borya, about_vasya) = (remove(&borya), remove(&vasya));
    let fallen = borya.emit(g, None, remove(&vasya), 50_000);
    let strike = vasya.emit(g, None, remove(&gena), 49_000);
    let decided = anya.emit(g, None, about_vasya, 61_000);
    events.extend([
        anya.emit(g, None, add(&gena), 40_000),
        fallen.clone(),
        strike.clone(),
        decided.clone(),
    ]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &fallen), Ok(()));
    assert_eq!(verdict(&t, &decided), Ok(()));

    events.push(anya.emit_at(g, None, about_borya, Hlc { ms: 62_000, c: 0 }));
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &fallen), Err(Reject::NotMember));
    assert_eq!(verdict(&t, &decided), Ok(()));
    assert_eq!(verdict(&t, &strike), Err(Reject::NotMember));
    let mut left = [anya.user.id(), gena.user.id()];
    left.sort();
    assert!(t.members().keys().eq(&left));
}

/// A modified program may claim that it has seen nothing at all.
#[test]
fn group_does_not_vanish_with_its_founder() {
    let (g, [mut anya, mut borya, _], mut events) = three_admins();
    let nothing = Body::MemberRemove {
        user: anya.user.id(),
        seen: Seen::default(),
        owner_sig: None,
    };
    events.extend([
        anya.declare(g, role(&anya, Role::Member), 6_000),
        borya.emit(g, None, nothing, 7_000),
    ]);
    let t = Timeline::build(g, &events);
    for event in &events {
        assert_eq!(verdict(&t, event), Ok(()));
    }
    assert!(!t.members().contains_key(&anya.user.id()));
}

/// Vasya opened the door for Gena. By saying that he left before that, or that
/// nobody has seen it, he throws nobody out: he is not an admin.
#[test]
fn a_member_who_leaves_takes_nobody_along() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    let guest = Actor::new(4, 4);
    let (ticket, created) = anya.invite(g, 3_500, 1);
    let door = borya.emit(g, None, join(&guest, &ticket), 5_000);
    let nothing = Body::MemberRemove {
        user: borya.user.id(),
        seen: Seen::default(),
        owner_sig: None,
    };
    let leave = borya.declare(g, nothing, 4_000);
    events.extend([created, door.clone(), leave.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &leave), Ok(()));
    assert_eq!(verdict(&t, &door), Ok(()));
    assert!(t.members().contains_key(&guest.user.id()));
}

#[test]
fn invite_admits_only_once() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    let (vasya, gena) = (Actor::new(3, 3), Actor::new(4, 4));
    let (ticket, created) = anya.invite(g, 3_500, 5);
    events.push(created);
    let hlc = Hlc { ms: 4_000, c: 0 };
    let joins = [
        anya.emit_at(g, None, join(&vasya, &ticket), hlc),
        borya.emit_at(g, None, join(&gena, &ticket), hlc),
    ];
    events.extend(joins.clone());
    let t = Timeline::build(g, &events);

    let first = joins.iter().min_by_key(|e| e.order_key()).unwrap();
    let second = joins.iter().max_by_key(|e| e.order_key()).unwrap();
    assert_eq!(verdict(&t, first), Ok(()));
    assert_eq!(verdict(&t, second), Err(Reject::InviteUsed));
    assert_eq!(t.members().len(), 3);
}

/// The program of a member does not write that. If somebody does, nobody can say
/// afterwards whom the invite was for, and leaving "before that" changes nothing.
#[test]
fn a_member_who_uses_an_invite_spends_it() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    let (ticket, created) = anya.invite(g, 3_500, 5);
    let wasted = anya.emit(g, None, join(&borya, &ticket), 4_000);
    let late = anya.emit(g, None, join(&Actor::new(3, 3), &ticket), 5_000);
    events.extend([created, wasted.clone(), late.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &wasted), Err(Reject::AlreadyMember));
    assert_eq!(verdict(&t, &late), Err(Reject::InviteUsed));

    events.push(borya.declare(g, remove(&borya), 3_600));
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &wasted), Ok(()));
    assert_eq!(verdict(&t, &late), Err(Reject::InviteUsed));
}

#[test]
fn expired_invite_is_rejected() {
    let (g, mut anya, _, mut events) = two_member_group();
    let (ticket, created) = anya.invite(g, 3_500, 5);
    events.push(created);
    let expires = 3_500 + INVITE_TTL_MS;
    let late = anya.emit(g, None, join(&Actor::new(3, 3), &ticket), expires + 1);
    let mut on_time = events.clone();
    events.push(late.clone());
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &late), Err(Reject::InviteExpired));

    let hlc = Hlc { ms: expires, c: 0 };
    let last = anya.emit_at(g, None, join(&Actor::new(3, 3), &ticket), hlc);
    on_time.push(last.clone());
    assert_eq!(verdict(&Timeline::build(g, &on_time), &last), Ok(()));
}

#[test]
fn bad_invites_are_rejected() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    let vasya = Actor::new(3, 3);
    let (good, created) = anya.invite(g, 3_500, 5);
    let mut wrong_secret = good.clone();
    wrong_secret.secret = [6; 32];
    let (from_member, by_member) = borya.invite(g, 3_500, 7);
    let (other_group, elsewhere) = anya.invite(GroupId([0; 32]), 3_500, 8);
    let (too_early, later) = anya.invite(g, 5_000, 9);
    let mut not_an_invite = good.clone();
    not_an_invite.invite = events[0].id;
    events.extend([created, by_member.clone(), elsewhere, later]);
    let cases = [
        (wrong_secret, Reject::BadInvite),
        (from_member, Reject::UnknownInvite),
        (other_group, Reject::UnknownInvite),
        (too_early, Reject::UnknownInvite),
        (not_an_invite, Reject::UnknownInvite),
    ];
    let joins = cases.map(|(ticket, why)| {
        let hlc = Hlc { ms: 4_000, c: 0 };
        (anya.emit_at(g, None, join(&vasya, &ticket), hlc), why)
    });
    events.extend(joins.iter().map(|(join, _)| join.clone()));
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &by_member), Err(Reject::NotAdmin));
    for (join, why) in &joins {
        assert_eq!(verdict(&t, join), Err(*why));
    }
    assert_eq!(t.members().len(), 2);
}

#[test]
fn invite_from_demoted_admin_is_rejected() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    let promote = anya.emit(g, None, role(&borya, Role::Admin), 4_000);
    let (ticket, created) = borya.invite(g, 4_500, 5);
    events.push(created);
    let demote = anya.emit(g, None, role(&borya, Role::Member), 5_000);
    let late = borya.emit(g, None, join(&Actor::new(3, 3), &ticket), 6_000);
    events.extend([promote, demote, late.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &late), Err(Reject::BadInvite));
}

/// Anya has lost her old computer and is back on a new one. Whoever has come in
/// with an invite made on the old one stays, but nobody else comes in with it,
/// least of all with the help of the thief.
#[test]
fn invites_of_a_revoked_device_die_with_it() {
    let (g, mut old, mut borya, mut events) = two_member_group();
    let guests = [3, 4, 5, 6].map(|seed| Actor::new(seed, seed));
    let (used, first) = old.invite(g, 3_500, 1);
    let (unused, second) = old.invite(g, 3_500, 2);
    let before = borya.emit(g, None, join(&guests[0], &used), 4_000);
    let last = old.seq();
    let mut anya = Actor::new(1, 5);
    events.extend([first, second, before.clone()]);
    let known = Timeline::build(g, &events).guests(&old.user.id(), Some((old.device.id(), last)));
    assert_eq!(known, [(used.invite, guests[0].user.id())]);
    events.push(anya.add_device(g, 100_000));
    events.push(anya.declare(g, revoke_but(&old, last, known), 100_001));

    let after = borya.emit(g, None, join(&guests[1], &unused), 200_000);
    let hlc = |c| Hlc { ms: 50_000, c };
    let again = old.emit_at(g, None, join(&guests[1], &unused), hlc(0));
    let (stolen, third) = old.invite(g, 3_500, 3);
    let by_thief = old.emit_at(g, None, join(&guests[2], &stolen), hlc(1));
    let (fresh, fourth) = anya.invite(g, 200_000, 4);
    let welcome = borya.emit(g, None, join(&guests[3], &fresh), 200_001);
    events.extend([after.clone(), again.clone(), by_thief.clone()]);
    events.extend([third.clone(), fourth, welcome.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &before), Ok(()));
    assert_eq!(verdict(&t, &after), Err(Reject::InviteRevoked));
    assert_eq!(verdict(&t, &again), Err(Reject::InviteRevoked));
    assert_eq!(verdict(&t, &third), Err(Reject::BadDevice));
    assert_eq!(verdict(&t, &by_thief), Err(Reject::UnknownInvite));
    assert_eq!(verdict(&t, &welcome), Ok(()));
}

#[test]
fn removed_admin_does_not_let_friends_in_from_the_past() {
    let (g, [mut anya, mut borya, _], mut events) = three_admins();
    let (cancelled, first) = anya.invite(g, 6_000, 1);
    let (good, second) = anya.invite(g, 6_000, 2);
    let (own, third) = borya.invite(g, 6_000, 3);
    events.extend([
        first,
        second,
        third,
        anya.emit(g, None, cancel(&cancelled), 55_000),
        anya.emit(g, None, remove(&borya), 60_000),
    ]);
    let friends = [4, 5, 6].map(|seed| Actor::new(seed, seed));
    let hlc = |c| Hlc { ms: 50_000, c };
    let by_own = borya.emit_at(g, None, join(&friends[0], &own), hlc(0));
    let (new, fourth) = borya.invite(g, 6_000, 4);
    let by_new = borya.emit_at(g, None, join(&friends[0], &new), hlc(0));
    let by_cancelled = borya.emit_at(g, None, join(&friends[1], &cancelled), hlc(1));
    // An invite is a right of its own, whoever opens the door.
    let by_good = borya.emit_at(g, None, join(&friends[2], &good), hlc(2));
    events.extend([by_own.clone(), by_cancelled.clone(), by_good.clone()]);
    events.extend([fourth.clone(), by_new.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &by_own), Err(Reject::InviteRevoked));
    assert_eq!(verdict(&t, &fourth), Err(Reject::NotMember));
    assert_eq!(verdict(&t, &by_new), Err(Reject::UnknownInvite));
    assert_eq!(verdict(&t, &by_cancelled), Err(Reject::InviteRevoked));
    assert_eq!(verdict(&t, &by_good), Ok(()));
}

/// Everyone sees in the history how a guest has come in. A member who writes
/// that a friend came in the same way a moment earlier would throw the guest out.
#[test]
fn used_invite_lets_in_nobody_else() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    let (guest, friend) = (Actor::new(3, 3), Actor::new(4, 4));
    let (ticket, created) = anya.invite(g, 3_500, 1);
    events.push(created);
    let welcome = anya.emit(g, None, join(&guest, &ticket), 5_000);
    let Ok(Body::MemberAdd { via, .. }) = welcome.body() else {
        panic!("not an admission");
    };
    let user = friend.user.id();
    let trick = borya.emit(g, None, Body::MemberAdd { user, via }, 4_000);
    events.extend([welcome.clone(), trick.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &trick), Err(Reject::BadInvite));
    assert_eq!(verdict(&t, &welcome), Ok(()));
}

/// Dima let Gena in, Gena let in Borya, who is an admin now. Vasya, a junior
/// admin with a modified program, casts doubt on everything Dima and Gena did
/// and cancels the invites, as if none of them had ever come in.
#[test]
fn junior_admin_does_not_undo_the_way_a_senior_one_has_come_in() {
    let (g, mut anya, mut dima, mut events) = two_member_group();
    let (mut borya, mut vasya) = (Actor::new(3, 3), Actor::new(4, 4));
    let mut gena = Actor::new(5, 5);
    let ((first, made), (second, too)) = (anya.invite(g, 3_500, 1), anya.invite(g, 3_500, 2));
    events.extend([
        made,
        too,
        dima.emit(g, None, join(&gena, &first), 3_600),
        gena.add_device(g, 3_700),
        gena.emit(g, None, join(&borya, &second), 4_000),
        borya.add_device(g, 4_100),
        anya.emit(g, None, add(&vasya), 4_200),
        vasya.add_device(g, 4_300),
        anya.emit(g, None, role(&borya, Role::Admin), 5_000),
        anya.emit(g, None, role(&vasya, Role::Admin), 6_000),
    ]);
    // The device that has made the invites was lost and revoked since then.
    let last = anya.seq();
    let mut new = Actor::new(1, 6);
    events.push(new.add_device(g, 6_500));
    let guests = [(&first, &gena), (&second, &borya)];
    let guests = guests.map(|(ticket, guest)| (ticket.invite, guest.user.id()));
    events.push(new.declare(g, revoke_but(&anya, last, guests.to_vec()), 6_501));
    for (who, ms) in [(&dima, 7_000), (&gena, 7_100)] {
        let doubt = Body::MemberRemove {
            user: who.user.id(),
            seen: Seen::default(),
            owner_sig: None,
        };
        events.push(vasya.emit(g, None, revoke(who, 0), ms));
        events.push(vasya.emit(g, None, doubt, ms + 1));
    }
    events.push(vasya.emit(g, None, cancel(&first), 8_000));
    events.push(vasya.emit(g, None, cancel(&second), 8_001));
    let t = Timeline::build(g, &events);
    assert!(admins(&t).contains(&borya.user.id()));
    assert_eq!(t.members().len(), 3);
}

fn cancel(ticket: &Ticket) -> Body {
    Body::InviteRevoke {
        invite: ticket.invite,
    }
}

#[test]
fn nobody_comes_in_with_a_revoked_invite() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    let ((lost, first), (kept, second)) = (anya.invite(g, 3_500, 1), anya.invite(g, 3_600, 2));
    events.extend([first, second]);
    let revoked = anya.emit(g, None, cancel(&lost), 4_000);
    // Borya has not heard of it.
    let late = borya.emit(g, None, join(&Actor::new(3, 3), &lost), 5_000);
    let other = borya.emit(g, None, join(&Actor::new(4, 4), &kept), 5_000);
    events.extend([revoked.clone(), late.clone(), other.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &revoked), Ok(()));
    assert_eq!(verdict(&t, &late), Err(Reject::InviteRevoked));
    assert_eq!(verdict(&t, &other), Ok(()));
    assert_eq!(t.check_invite(&lost.invite), Err(Reject::InviteRevoked));
    assert_eq!(t.check_invite(&kept.invite), Err(Reject::InviteUsed));
}

/// Anya cancels the invite because it has got into wrong hands. She has not
/// heard that somebody came in with it, or that is a lie told afterwards. Her
/// program does not let her cancel an invite that she knows to be used.
#[test]
fn whoever_came_in_unseen_with_a_revoked_invite_is_out() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    let vasya = Actor::new(3, 3);
    let (ticket, created) = anya.invite(g, 3_500, 5);
    let joined = borya.emit(g, None, join(&vasya, &ticket), 4_000);
    let revoked = anya.emit(g, None, cancel(&ticket), 5_000);
    events.extend([created, joined.clone()]);
    let before = Timeline::build(g, &events);
    assert_eq!(before.check_invite(&ticket.invite), Err(Reject::InviteUsed));
    assert_eq!(
        before.invites()[&ticket.invite].guest,
        Some(vasya.user.id())
    );
    events.push(revoked.clone());
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &revoked), Ok(()));
    assert_eq!(verdict(&t, &joined), Err(Reject::InviteRevoked));
    assert!(!t.members().contains_key(&vasya.user.id()));
}

/// Vasya became an admin after Borya had come in, and cannot take that back.
#[test]
fn revoked_invite_does_not_reach_those_who_came_before_the_admin() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    let mut vasya = Actor::new(3, 3);
    let (ticket, created) = anya.invite(g, 3_500, 5);
    let guest = Actor::new(4, 4);
    let joined = borya.emit(g, None, join(&guest, &ticket), 4_000);
    events.extend([
        created,
        joined.clone(),
        anya.emit(g, None, add(&vasya), 5_000),
        vasya.add_device(g, 5_100),
        anya.emit(g, None, role(&vasya, Role::Admin), 6_000),
        vasya.emit(g, None, cancel(&ticket), 7_000),
    ]);
    assert_eq!(verdict(&Timeline::build(g, &events), &joined), Ok(()));
}

#[test]
fn invite_is_checked_before_anyone_comes_in_with_it() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    events.push(anya.emit(g, None, role(&borya, Role::Admin), 4_000));
    let (ticket, created) = borya.invite(g, 5_000, 5);
    let unknown = Timeline::build(g, &events);
    assert_eq!(
        unknown.check_invite(&ticket.invite),
        Err(Reject::UnknownInvite)
    );
    events.push(created);
    let t = Timeline::build(g, &events);
    assert_eq!(t.check_invite(&ticket.invite), Ok(()));
    let invite = &t.invites()[&ticket.invite];
    assert_eq!((invite.author, invite.issued_ms), (borya.user.id(), 5_000));
    events.push(anya.emit(g, None, role(&borya, Role::Member), 6_000));
    let t = Timeline::build(g, &events);
    assert_eq!(t.check_invite(&ticket.invite), Err(Reject::InviteRevoked));
}

#[test]
fn only_an_admin_revokes_invites_even_of_another_admin() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    let (ticket, created) = anya.invite(g, 3_500, 5);
    events.push(created);
    let as_member = borya.emit(g, None, cancel(&ticket), 4_000);
    let promoted = anya.emit(g, None, role(&borya, Role::Admin), 5_000);
    let as_admin = borya.emit(g, None, cancel(&ticket), 6_000);
    events.extend([as_member.clone(), promoted, as_admin.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &as_member), Err(Reject::NotAdmin));
    assert_eq!(verdict(&t, &as_admin), Ok(()));
}

#[test]
fn revoked_device_is_cut_after_last_valid_seq() {
    let (g, mut anya, borya, mut events) = two_member_group();
    events.push(anya.emit(g, None, revoke(&borya, 3), 4_000));
    let t = Timeline::build(g, &events);
    let (user, device) = (borya.user.id(), borya.device.id());
    assert!(t.device_ok(&user, &device, 3));
    assert!(!t.device_ok(&user, &device, 4));

    // A second revocation can only cut more.
    events.push(anya.emit(g, None, revoke(&borya, 9), 5_000));
    assert!(!Timeline::build(g, &events).device_ok(&user, &device, 4));
    events.push(anya.emit(g, None, revoke(&borya, 1), 6_000));
    assert!(!Timeline::build(g, &events).device_ok(&user, &device, 2));
}

#[test]
fn control_events_of_a_revoked_device_are_rejected() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    events.push(anya.emit(g, None, revoke(&borya, 1), 4_000));
    let by_thief = borya.emit(g, None, remove(&borya), 5_000);
    // It does not matter where the owner says it.
    let by_owner = borya.declare(g, remove(&borya), 5_001);
    events.extend([by_thief.clone(), by_owner.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &by_thief), Err(Reject::BadDevice));
    assert_eq!(verdict(&t, &by_owner), Ok(()));
}

#[test]
fn unknown_device_cannot_be_revoked() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    let bad = [
        anya.emit(g, None, revoke(&Actor::new(3, 3), 0), 4_000),
        borya.declare(g, revoke(&anya, 0), 4_000),
    ];
    events.extend(bad.clone());
    let t = Timeline::build(g, &events);
    for bad in &bad {
        assert_eq!(verdict(&t, bad), Err(Reject::BadDevice));
    }
    assert!(t.device_ok(&anya.user.id(), &anya.device.id(), 1));
}

#[test]
fn recovery_adds_new_device_and_revokes_old() {
    let (g, _, old, mut events) = two_member_group();
    let mut new = Actor::new(2, 5);
    let added = new.add_device(g, 4_000);
    let revoked = new.declare(g, revoke(&old, 1), 5_000);
    events.extend([added.clone(), revoked.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &added), Ok(()));
    assert_eq!(verdict(&t, &revoked), Ok(()));
    let user = new.user.id();
    assert!(t.device_ok(&user, &new.device.id(), 3));
    assert!(!t.device_ok(&user, &old.device.id(), 2));
}

/// The thief of the founder removes the other admin a moment before the
/// revocation. Nobody is senior to the founder, so only the owner can undo it.
#[test]
fn owner_undoes_what_the_thief_of_an_admin_device_backdated() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    events.push(anya.emit(g, None, role(&borya, Role::Admin), 4_000));
    let last = anya.seq();
    events.push(borya.emit(g, None, revoke(&anya, last), 100_000));
    let hlc = Hlc { ms: 99_999, c: 0 };
    let strike = anya.emit_at(g, None, remove(&borya), hlc);
    events.push(strike.clone());

    let mut new = Actor::new(1, 5);
    events.push(new.add_device(g, 200_000));
    let revoked = new.declare(g, revoke(&anya, last), 200_001);
    events.push(revoked.clone());
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &revoked), Ok(()));
    assert_eq!(verdict(&t, &strike), Err(Reject::BadDevice));
    let mut both = [anya.user.id(), borya.user.id()];
    both.sort();
    assert_eq!(admins(&t), both);
    assert!(!t.device_ok(&anya.user.id(), &anya.device.id(), last + 1));
    assert!(t.device_ok(&anya.user.id(), &new.device.id(), 2));
}

#[test]
fn thief_of_a_device_cannot_revoke_the_other_devices_of_its_owner() {
    let (g, mut anya, borya, mut events) = two_member_group();
    events.push(anya.emit(g, None, role(&borya, Role::Admin), 4_000));
    let mut new = Actor::new(2, 5);
    events.push(new.add_device(g, 100_000));
    // The thief has the device key, but not the user key.
    let mut thief = borya;
    let hlc = Hlc { ms: 100_000, c: 1 };
    let sign =
        |body: Body, by: &Actor, group, device, at| body.sign_by_owner(&by.user, group, device, at);
    let (owner, device) = (Actor::new(2, 2), thief.device.id());
    let strikes = [
        revoke(&new, 0),
        sign(revoke(&new, 0), &Actor::new(9, 9), g, device, hlc),
        sign(revoke(&new, 0), &owner, GroupId([0; 32]), device, hlc),
        sign(revoke(&new, 0), &owner, g, new.device.id(), hlc),
        sign(revoke(&new, 0), &owner, g, device, Hlc::default()),
        match sign(revoke(&Actor::new(2, 6), 0), &owner, g, device, hlc) {
            Body::DeviceRevoke { owner_sig, .. } => Body::DeviceRevoke {
                device: new.device.id(),
                last_valid_seq: 0,
                guests: vec![],
                owner_sig,
            },
            _ => unreachable!(),
        },
    ];
    let strikes = strikes.map(|body| thief.emit_at(g, None, body, hlc));
    events.extend(strikes.clone());
    let t = Timeline::build(g, &events);
    for strike in &strikes {
        assert_eq!(verdict(&t, strike), Err(Reject::NeedsOwnerKey));
    }
    assert!(t.device_ok(&new.user.id(), &new.device.id(), 2));
}

#[test]
fn owner_revocation_does_not_depend_on_time_or_membership() {
    let (g, mut anya, borya, mut events) = two_member_group();
    events.push(anya.emit(g, None, remove(&borya), 4_000));
    let mut new = Actor::new(2, 5);
    events.push(new.add_device(g, 5_000));
    let early = Hlc { ms: 1, c: 0 };
    let revoked = new.declare_at(g, revoke(&borya, 1), early);
    events.push(revoked.clone());
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &revoked), Ok(()));
    assert!(!t.device_ok(&borya.user.id(), &borya.device.id(), 2));
}

/// The right to join comes from the invite, not from the device that let them in.
#[test]
fn guest_stays_when_the_device_that_admitted_them_is_revoked() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    let vasya = Actor::new(3, 3);
    let (ticket, created) = anya.invite(g, 3_500, 5);
    let joined = borya.emit(g, None, join(&vasya, &ticket), 4_000);
    let mut new = Actor::new(2, 5);
    events.extend([created, joined.clone(), new.add_device(g, 5_000)]);
    events.push(new.declare(g, revoke(&borya, 1), 5_001));
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &joined), Ok(()));
    assert!(t.members().contains_key(&vasya.user.id()));
}

/// Vasya and Gena use one invite at once. Gena loses, and a new invite helps.
#[test]
fn loser_of_an_invite_race_joins_with_the_next_invite() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    let (vasya, mut gena) = (Actor::new(3, 3), Actor::new(4, 4));
    let (shared, first) = anya.invite(g, 3_500, 5);
    events.extend([
        first,
        anya.emit(g, None, join(&vasya, &shared), 4_000),
        borya.emit(g, None, join(&gena, &shared), 4_001),
    ]);
    let device = gena.add_device(g, 4_101);
    events.push(device.clone());
    let refused = Timeline::build(g, &events);
    assert_eq!(verdict(&refused, &device), Err(Reject::NotMember));
    let (next, second) = anya.invite(g, 10_000, 6);
    events.extend([second, anya.emit(g, None, join(&gena, &next), 11_000)]);
    let said = gena.emit(g, CHANNEL, message(), 13_000);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &device), Ok(()));
    assert_eq!(t.verdict(&said, None), Verdict::Accept);
}

/// The clock of the newcomer is 5 minutes slow, so their first event is ordered
/// before their admission. A certificate holds at any time.
#[test]
fn newcomer_with_a_slow_clock_does_not_lose_the_computer() {
    let (g, mut anya, _, mut events) = two_member_group();
    let mut vasya = Actor::new(3, 3);
    let (now, slow) = (10_000_000, 9_700_000);
    let added = anya.emit(g, None, add(&vasya), now);
    vasya.clock.observe(added.content.hlc, slow);
    let early = vasya.add_device(g, slow);
    let said = vasya.emit(g, CHANNEL, message(), now + 60_000);
    events.extend([added, early.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &early), Ok(()));
    assert_eq!(t.verdict(&said, None), Verdict::Accept);
}

#[test]
fn only_devices_of_members_belong_to_the_history() {
    let (g, mut anya, _, mut events) = two_member_group();
    let mut gena = Actor::new(4, 4);
    let (user, device) = (gena.user.id(), gena.device.id());
    events.push(gena.add_device(g, 4_000));
    let t = Timeline::build(g, &events);
    assert!(!t.has_device(&user, &device), "nobody has let them in");
    events.push(anya.emit(g, None, add(&gena), 5_000));
    let t = Timeline::build(g, &events);
    assert!(t.has_device(&user, &device));
    // Under the name of Gena, but without a certificate.
    let mut liar = Actor::new(3, 9);
    let cert = liar.user.certify(g, liar.device.id());
    let hlc = Hlc { ms: 6_000, c: 0 };
    let body = Body::DeviceAdd { cert }.seal(SALT).unwrap();
    let content = EventContent::new(g, user, liar.device.id(), None, hlc, None, &body);
    events.push(liar.sign(content, body.bytes));
    liar.head = None;
    let t = Timeline::build(g, &events);
    assert!(!t.has_device(&user, &liar.device.id()));
}

/// Otherwise one person could fill the vectors of everyone else.
#[test]
fn person_has_a_limit_on_devices() {
    let (g, mut anya, borya, mut events) = two_member_group();
    let user = borya.user.id();
    let hlc = |c| Hlc { ms: 4_000, c };
    let add = |n: usize, c: u32| {
        let mut seed = [0xAB; 32];
        seed[..8].copy_from_slice(&n.to_be_bytes());
        let device = DeviceKey::from_seed(seed);
        let cert = borya.user.certify(g, device.id());
        let body = Body::DeviceAdd { cert }.seal(SALT).unwrap();
        let content = EventContent::new(g, user, device.id(), None, hlc(c), None, &body);
        let raw = SignedEvent::sign(&content, body.bytes, &device).unwrap();
        raw.verify().unwrap()
    };
    // One is already there.
    let many: Vec<_> = (0..MAX_DEVICES + 3).map(|n| add(n, n as u32)).collect();
    events.extend(many.clone());
    let t = Timeline::build(g, &events);
    assert_eq!(t.members()[&user].devices.len(), MAX_DEVICES);
    for (n, event) in many.iter().enumerate() {
        let device = event.content.device;
        let fits = n < MAX_DEVICES - 1;
        let expected = if fits {
            Ok(())
        } else {
            Err(Reject::TooManyDevices)
        };
        assert_eq!(verdict(&t, event), expected);
        assert_eq!(t.has_device(&user, &device), fits);
        assert_eq!(t.knows_device(&device), fits);
    }
    // The others have their own limit.
    let mut new = Actor::new(1, 5);
    let device = new.add_device(g, 5_000);
    events.extend([device.clone(), anya.emit(g, None, message(), 5_000)]);
    assert_eq!(verdict(&Timeline::build(g, &events), &device), Ok(()));
}

#[test]
fn control_events_do_not_name_a_channel() {
    let (g, mut anya, borya, mut events) = two_member_group();
    let odd = anya.emit(g, CHANNEL, remove(&borya), 4_000);
    events.push(odd.clone());
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &odd), Err(Reject::ChannelNotAllowed));
    assert_eq!(t.members().len(), 2);
}

#[test]
fn device_needs_a_valid_certificate() {
    let (g, _, borya, events) = two_member_group();
    let borya_id = borya.user.id();
    let vasya = Actor::new(3, 3);
    let attempt = |cert| {
        let new = Actor::new(2, 5);
        let hlc = Hlc { ms: 4_000, c: 0 };
        let body = Body::DeviceAdd { cert }.seal(SALT).unwrap();
        let content = EventContent::new(g, borya_id, new.device.id(), None, hlc, None, &body);
        let event = new.sign(content, body.bytes);
        let events = [events.clone(), vec![event.clone()]].concat();
        verdict(&Timeline::build(g, &events), &event)
    };
    let new = Actor::new(2, 5).device.id();
    let good = borya.user.certify(g, new);
    assert_eq!(attempt(good.clone()), Ok(()));
    let mut forged = good;
    forged.sig = vasya.user.certify(g, new).sig;
    for cert in [
        forged,
        vasya.user.certify(g, new),
        borya.user.certify(g, vasya.device.id()),
        borya.user.certify(GroupId([0; 32]), new),
    ] {
        assert_eq!(attempt(cert), Err(Reject::BadDevice));
    }
}

#[test]
fn returning_member_keeps_devices_and_revocations() {
    let (g, mut anya, borya, mut events) = two_member_group();
    let mut second = Actor::new(2, 5);
    let new_device = second.add_device(g, 4_000);
    let removed = Body::MemberRemove {
        user: borya.user.id(),
        seen: Seen {
            devices: [borya.seen().devices, second.seen().devices].concat(),
            guests: vec![],
        },
        owner_sig: None,
    };
    events.extend([
        new_device,
        anya.emit(g, None, revoke(&borya, 1), 5_000),
        anya.emit(g, None, removed, 6_000),
        anya.emit(g, None, add(&borya), 7_000),
    ]);
    // A thief with the revoked device tries to register it as if it were new.
    let mut thief = Actor::new(2, 2);
    let again = thief.add_device(g, 8_000);
    events.push(again.clone());
    let t = Timeline::build(g, &events);
    let user = borya.user.id();
    assert_eq!(verdict(&t, &again), Err(Reject::BadDevice));
    assert!(!t.device_ok(&user, &borya.device.id(), 2));
    assert!(t.device_ok(&user, &second.device.id(), 2));
    assert_eq!(t.members()[&user].devices.len(), 2);
}

#[test]
fn suspended_member_can_only_manage_own_devices() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    let mut second = Actor::new(2, 5);
    let suspended = anya.emit(g, None, suspend(&borya, true), 4_000);
    let device = second.add_device(g, 5_000);
    let own = second.declare(g, revoke(&borya, 9), 5_000);
    let foreign = borya.emit(g, None, revoke(&anya, 0), 5_000);
    let leave = borya.declare(g, remove(&borya), 5_000);
    events.extend([&suspended, &device, &own, &foreign, &leave].map(Clone::clone));
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &suspended), Ok(()));
    assert_eq!(verdict(&t, &device), Ok(()));
    assert_eq!(verdict(&t, &own), Ok(()));
    assert_eq!(verdict(&t, &foreign), Err(Reject::Suspended));
    assert_eq!(verdict(&t, &leave), Err(Reject::Suspended));
    assert!(t.members()[&borya.user.id()].suspended);

    events.push(anya.emit(g, None, suspend(&borya, false), 6_000));
    let t = Timeline::build(g, &events);
    assert!(!t.members()[&borya.user.id()].suspended);
}

#[test]
fn role_change_keeps_a_suspension() {
    let (g, mut anya, borya, mut events) = two_member_group();
    events.push(anya.emit(g, None, suspend(&borya, true), 4_000));
    let same = anya.emit(g, None, role(&borya, Role::Member), 5_000);
    events.push(same.clone());
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &same), Ok(()));
    assert!(t.members()[&borya.user.id()].suspended);
}

#[test]
fn device_of_a_removed_member_can_be_revoked() {
    let (g, mut anya, borya, mut events) = two_member_group();
    events.push(anya.emit(g, None, remove(&borya), 4_000));
    let revoked = anya.emit(g, None, revoke(&borya, 1), 5_000);
    events.push(revoked.clone());
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &revoked), Ok(()));
    assert!(!t.device_ok(&borya.user.id(), &borya.device.id(), 2));
}

#[test]
fn someone_suspended_does_not_become_an_admin() {
    let (g, mut anya, borya, mut events) = two_member_group();
    let itself = anya.emit(g, None, suspend(&anya, true), 4_000);
    let member = anya.emit(g, None, suspend(&borya, true), 4_000);
    let promote = anya.emit(g, None, role(&borya, Role::Admin), 5_000);
    events.extend([itself.clone(), member, promote.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &itself), Err(Reject::AdminCannotBeSuspended));
    assert_eq!(verdict(&t, &promote), Err(Reject::AdminCannotBeSuspended));
}

/// In a hurry nobody remembers to take away the rights first.
#[test]
fn suspended_admin_is_not_an_admin_any_more() {
    let (g, [anya, mut borya, mut vasya], mut events) = three_admins();
    let up = vasya.emit(g, None, suspend(&borya, true), 6_000);
    let down = borya.emit(g, None, suspend(&vasya, true), 7_000);
    let strike = vasya.emit(g, None, remove(&Actor::new(4, 4)), 6_500);
    events.extend([up.clone(), down.clone(), strike.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &up), Err(Reject::NotSenior));
    assert_eq!(verdict(&t, &down), Ok(()));
    assert_eq!(verdict(&t, &strike), Err(Reject::Suspended));
    let member = &t.members()[&vasya.user.id()];
    assert_eq!((member.role, member.suspended), (Role::Member, true));
    let mut left = [anya.user.id(), borya.user.id()];
    left.sort();
    assert_eq!(admins(&t), left);
}

#[test]
fn future_hlc_orders_the_same_everywhere() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    let far = Hlc {
        ms: 10_000_000_000_000,
        c: 0,
    };
    events.push(borya.declare_at(g, remove(&borya), far));
    events.push(anya.emit(g, None, add(&Actor::new(3, 3)), 4_000));
    let forward = Timeline::build(g, &events);
    events.reverse();
    let backward = Timeline::build(g, &events);
    assert_eq!(forward.members(), backward.members());
    assert_eq!(forward.members().len(), 2);
    let now = (Hlc { ms: 5_000, c: 0 }, EventId([0; 32]));
    let status = forward.status_at(&borya.user.id(), &now.into());
    assert_eq!(status, Status::Active(Role::Member));
}

/// A busy group: joins, an invite used twice, role changes, a suspension, a
/// revoked device, removals, two of them at the same moment.
fn scenario() -> (GroupId, Vec<VerifiedEvent>) {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    let (mut vasya, gena) = (Actor::new(3, 3), Actor::new(4, 4));
    let (ticket, created) = anya.invite(g, 3_500, 5);
    let same = Hlc { ms: 9_000, c: 0 };
    events.extend([
        created,
        borya.emit(g, None, join(&vasya, &ticket), 4_000),
        anya.emit(g, None, join(&gena, &ticket), 4_000),
        vasya.add_device(g, 5_000),
        anya.emit(g, None, suspend(&vasya, true), 5_500),
        vasya.declare(g, remove(&vasya), 5_600),
        anya.emit(g, None, suspend(&vasya, false), 6_000),
        anya.emit(g, None, role(&borya, Role::Admin), 7_000),
        borya.emit(g, None, revoke(&vasya, 1), 8_000),
        vasya.declare(g, remove(&vasya), 8_500),
        borya.emit(g, None, remove(&vasya), 8_600),
        anya.emit_at(g, None, remove(&borya), same),
        borya.emit_at(g, None, remove(&anya), same),
    ]);
    let mut new = Actor::new(2, 5);
    events.extend([
        new.add_device(g, 9_500),
        new.declare(g, revoke(&borya, borya.seq() - 1), 9_600),
    ]);
    (g, events)
}

static SCENARIO: LazyLock<(GroupId, Vec<VerifiedEvent>)> = LazyLock::new(scenario);

proptest! {
    #[test]
    fn any_delivery_order_gives_same_timeline(
        shuffled in Just(SCENARIO.1.clone()).prop_shuffle(),
        dup in 0usize..5,
    ) {
        let (g, events) = &*SCENARIO;
        let mut delivered = shuffled;
        delivered.extend(events.iter().take(dup).cloned());
        let (a, b) = (Timeline::build(*g, events), Timeline::build(*g, &delivered));
        prop_assert_eq!(a.members(), b.members());
        for e in events {
            let (user, device) = (e.content.author, e.content.device);
            for seq in 0..12 {
                prop_assert_eq!(a.device_ok(&user, &device, seq), b.device_ok(&user, &device, seq));
            }
            for other in events {
                let at = other.order_key().into();
                prop_assert_eq!(a.status_at(&user, &at), b.status_at(&user, &at));
            }
            prop_assert!(a.control_verdict(&e.id).is_some());
            prop_assert_eq!(a.control_verdict(&e.id), b.control_verdict(&e.id));
        }
    }
}
