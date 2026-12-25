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
    }
}

fn role(user: &Actor, role: Role) -> Body {
    Body::MemberRole {
        user: user.user.id(),
        role,
        seen: user.seen(),
    }
}

fn suspend(user: &Actor, suspended: bool) -> Body {
    Body::MemberSuspend {
        user: user.user.id(),
        suspended,
        seen: user.seen(),
    }
}

/// By an admin, without the key of the owner.
fn revoke(device: &Actor, last_valid_seq: u64) -> Body {
    Body::DeviceRevoke {
        device: device.device.id(),
        last_valid_seq,
        owner_sig: None,
    }
}

/// By the owner: `signer` holds the user key.
fn revoke_own(group: GroupId, signer: &Actor, device: &Actor, last_valid_seq: u64) -> Body {
    let device = device.device.id();
    let sig = signer.user.sign_revocation(group, device, last_valid_seq);
    Body::DeviceRevoke {
        device,
        last_valid_seq,
        owner_sig: Some(sig),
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

fn ticket(admin: &Actor, group: GroupId, issued_ms: u64) -> Ticket {
    admin.invite(group, issued_ms, 5)
}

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
    events.push(anya.emit(g, None, remove(&anya), 5_000));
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
    let leave = borya.emit(g, None, remove(&borya), 4_000);
    events.push(leave.clone());
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &leave), Ok(()));
    assert!(!t.members().contains_key(&borya.user.id()));
}

#[test]
fn last_admin_cannot_be_removed_or_demoted() {
    let (g, mut anya, borya, mut events) = two_member_group();
    let leave = anya.emit(g, None, remove(&anya), 4_000);
    let demote = anya.emit(g, None, role(&anya, Role::Member), 4_000);
    events.extend([leave.clone(), demote.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &leave), Err(Reject::LastAdmin));
    assert_eq!(verdict(&t, &demote), Err(Reject::LastAdmin));

    let promote = anya.emit(g, None, role(&borya, Role::Admin), 5_000);
    let leave = anya.emit(g, None, remove(&anya), 6_000);
    events.extend([promote, leave.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &leave), Ok(()));
    assert_eq!(admins(&t), [borya.user.id()]);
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
        // There would be nobody to remove any more.
        role(&borya, Role::Member),
        remove(&borya),
    ];
    let hlc = |c| Hlc { ms: 50_000, c };
    let strikes = (0..).zip(strikes);
    let strikes: Vec<_> = strikes
        .map(|(c, body)| borya.emit_at(g, None, body, hlc(c)))
        .collect();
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

/// Borya removes Vasya, and only that keeps Anya from removing Vasya too. When
/// the removal by Borya falls, the one by Anya counts again, with all it cuts.
#[test]
fn a_decision_counts_again_when_another_one_falls() {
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
    assert_eq!(verdict(&t, &decided), Err(Reject::NotMember));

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
        seen: vec![],
    };
    events.extend([
        anya.emit(g, None, role(&anya, Role::Member), 6_000),
        borya.emit(g, None, nothing, 7_000),
    ]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &events[0]), Ok(()));
}

#[test]
fn invite_admits_only_once() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    let (vasya, gena) = (Actor::new(3, 3), Actor::new(4, 4));
    let ticket = ticket(&anya, g, 3_500);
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

#[test]
fn rejected_use_does_not_spend_the_invite() {
    let (g, mut anya, borya, mut events) = two_member_group();
    let ticket = ticket(&anya, g, 3_500);
    let wasted = anya.emit(g, None, join(&borya, &ticket), 4_000);
    let used = anya.emit(g, None, join(&Actor::new(3, 3), &ticket), 5_000);
    events.extend([wasted.clone(), used.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &wasted), Err(Reject::AlreadyMember));
    assert_eq!(verdict(&t, &used), Ok(()));
}

#[test]
fn expired_invite_is_rejected() {
    let (g, mut anya, _, mut events) = two_member_group();
    let ticket = ticket(&anya, g, 3_500);
    let expires = ticket.invite.invite.expires_ms;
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
    let (g, mut anya, borya, mut events) = two_member_group();
    let vasya = Actor::new(3, 3);
    let good = ticket(&anya, g, 3_500);
    let mut forged = good.clone();
    forged.invite.invite.expires_ms += 1;
    let mut wrong_secret = good.clone();
    wrong_secret.secret = [6; 32];
    let from_member = ticket(&borya, g, 3_500);
    let other_group = ticket(&anya, GroupId([0; 32]), 3_500);
    let mut under_her_name = from_member.clone();
    under_her_name.invite.invite.admin = anya.user.id();
    let mut signed_by_borya = from_member.clone();
    signed_by_borya.invite.invite = good.invite.invite.clone();
    let device_of_borya = Ticket::new(
        anya.user.id(),
        &borya.device,
        g,
        Hlc::default(),
        vec![],
        [5; 32],
    );
    let tickets = [
        forged,
        wrong_secret,
        from_member,
        other_group,
        under_her_name,
        signed_by_borya,
        device_of_borya.unwrap(),
    ];
    let joins = tickets.map(|t| anya.emit(g, None, join(&vasya, &t), 4_000));
    events.extend(joins.clone());
    let t = Timeline::build(g, &events);
    for join in &joins {
        assert_eq!(verdict(&t, join), Err(Reject::BadInvite));
    }
    assert_eq!(t.members().len(), 2);
}

#[test]
fn invite_from_demoted_admin_is_rejected() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    let ticket = ticket(&borya, g, 4_500);
    let promote = anya.emit(g, None, role(&borya, Role::Admin), 4_000);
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
    let used = old.invite(g, 3_500, 1);
    let unused = old.invite(g, 3_500, 2);
    let before = borya.emit(g, None, join(&guests[0], &used), 4_000);
    let last = old.seq();
    let mut anya = Actor::new(1, 5);
    events.extend([before.clone(), anya.add_device(g, 100_000)]);
    events.push(anya.emit(g, None, revoke_own(g, &anya, &old, last), 100_001));

    let after = borya.emit(g, None, join(&guests[1], &unused), 200_000);
    let stolen = old.invite(g, 3_500, 3);
    let hlc = Hlc { ms: 50_000, c: 0 };
    let by_thief = old.emit_at(g, None, join(&guests[2], &stolen), hlc);
    let fresh = anya.invite(g, 200_000, 4);
    let welcome = borya.emit(g, None, join(&guests[3], &fresh), 200_001);
    events.extend([after.clone(), by_thief.clone(), welcome.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &before), Ok(()));
    assert_eq!(verdict(&t, &after), Err(Reject::BadInvite));
    assert_eq!(verdict(&t, &by_thief), Err(Reject::BadInvite));
    assert_eq!(verdict(&t, &welcome), Ok(()));
}

#[test]
fn removed_admin_does_not_let_friends_in_from_the_past() {
    let (g, [mut anya, mut borya, _], mut events) = three_admins();
    let cancelled = anya.invite(g, 6_000, 1);
    let good = anya.invite(g, 6_000, 2);
    let own = borya.invite(g, 6_000, 3);
    events.extend([
        anya.emit(g, None, cancel(&cancelled), 55_000),
        anya.emit(g, None, remove(&borya), 60_000),
    ]);
    let friends = [4, 5, 6].map(|seed| Actor::new(seed, seed));
    let hlc = |c| Hlc { ms: 50_000, c };
    let by_own = borya.emit_at(g, None, join(&friends[0], &own), hlc(0));
    let by_cancelled = borya.emit_at(g, None, join(&friends[1], &cancelled), hlc(1));
    // An invite is a right of its own, whoever opens the door.
    let by_good = borya.emit_at(g, None, join(&friends[2], &good), hlc(2));
    events.extend([by_own.clone(), by_cancelled.clone(), by_good.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &by_own), Err(Reject::BadInvite));
    assert_eq!(verdict(&t, &by_cancelled), Err(Reject::InviteRevoked));
    assert_eq!(verdict(&t, &by_good), Ok(()));
}

/// Everyone sees in the history how a guest has come in. A member who writes
/// that a friend came in the same way a moment earlier would throw the guest out.
#[test]
fn used_invite_lets_in_nobody_else() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    let (guest, friend) = (Actor::new(3, 3), Actor::new(4, 4));
    let ticket = anya.invite(g, 3_500, 1);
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
    let (first, second) = (anya.invite(g, 3_500, 1), anya.invite(g, 3_500, 2));
    events.extend([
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
    events.push(new.emit(g, None, revoke_own(g, &new, &anya, last), 6_501));
    for (who, ms) in [(&dima, 7_000), (&gena, 7_100)] {
        let doubt = Body::MemberRemove {
            user: who.user.id(),
            seen: vec![],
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
        invite: ticket.invite.id(),
    }
}

#[test]
fn nobody_comes_in_with_a_revoked_invite() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    let (lost, kept) = (ticket(&anya, g, 3_500), ticket(&anya, g, 3_600));
    let revoked = anya.emit(g, None, cancel(&lost), 4_000);
    // Borya has not heard of it.
    let late = borya.emit(g, None, join(&Actor::new(3, 3), &lost), 5_000);
    let other = borya.emit(g, None, join(&Actor::new(4, 4), &kept), 5_000);
    events.extend([revoked.clone(), late.clone(), other.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &revoked), Ok(()));
    assert_eq!(verdict(&t, &late), Err(Reject::InviteRevoked));
    assert_eq!(verdict(&t, &other), Ok(()));
}

/// Whoever has come in before stays: the invite was good.
#[test]
fn used_invite_cannot_be_revoked() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    let vasya = Actor::new(3, 3);
    let ticket = ticket(&anya, g, 3_500);
    let joined = borya.emit(g, None, join(&vasya, &ticket), 4_000);
    let revoked = anya.emit(g, None, cancel(&ticket), 5_000);
    events.extend([joined.clone(), revoked.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &joined), Ok(()));
    assert_eq!(verdict(&t, &revoked), Err(Reject::InviteUsed));
    assert!(t.members().contains_key(&vasya.user.id()));
}

#[test]
fn only_an_admin_revokes_invites_even_of_another_admin() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    let ticket = ticket(&anya, g, 3_500);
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
    let leave = borya.emit(g, None, remove(&borya), 5_000);
    events.push(leave.clone());
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &leave), Err(Reject::BadDevice));
}

#[test]
fn unknown_device_cannot_be_revoked() {
    let (g, mut anya, _, mut events) = two_member_group();
    let bad = anya.emit(g, None, revoke(&Actor::new(3, 3), 0), 4_000);
    events.push(bad.clone());
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &bad), Err(Reject::BadDevice));
}

#[test]
fn recovery_adds_new_device_and_revokes_old() {
    let (g, _, old, mut events) = two_member_group();
    let mut new = Actor::new(2, 5);
    let added = new.add_device(g, 4_000);
    let revoked = new.emit(g, None, revoke_own(g, &new, &old, 1), 5_000);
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
    let revoked = new.emit(g, None, revoke_own(g, &new, &anya, last), 200_001);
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
    let not_the_owner = Actor::new(9, 9);
    let other_device = Actor::new(2, 6);
    let group = GroupId([0; 32]);
    let strikes = [
        revoke(&new, 0),
        revoke_own(g, &not_the_owner, &new, 0),
        revoke_own(group, &thief, &new, 0),
        match revoke_own(g, &thief, &other_device, 0) {
            Body::DeviceRevoke { owner_sig, .. } => Body::DeviceRevoke {
                device: new.device.id(),
                last_valid_seq: 0,
                owner_sig,
            },
            _ => unreachable!(),
        },
    ];
    let hlc = Hlc { ms: 100_000, c: 1 };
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
    let early = Hlc { ms: 1, c: 0 };
    let revoked = new.emit_at(g, None, revoke_own(g, &new, &borya, 1), early);
    events.push(revoked.clone());
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &revoked), Ok(()));
    assert!(!t.device_ok(&borya.user.id(), &borya.device.id(), 2));
}

/// The right to join comes from the invite, not from the device that let them in.
#[test]
fn guest_stays_when_the_device_that_admitted_them_is_revoked() {
    let (g, anya, mut borya, mut events) = two_member_group();
    let vasya = Actor::new(3, 3);
    let joined = borya.emit(g, None, join(&vasya, &ticket(&anya, g, 3_500)), 4_000);
    let mut new = Actor::new(2, 5);
    events.extend([joined.clone(), new.add_device(g, 5_000)]);
    events.push(new.emit(g, None, revoke_own(g, &new, &borya, 1), 5_001));
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &joined), Ok(()));
    assert!(t.members().contains_key(&vasya.user.id()));
}

/// Vasya and Gena use one invite at once. Gena loses, and a new invite helps.
#[test]
fn loser_of_an_invite_race_joins_with_the_next_invite() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    let (vasya, mut gena) = (Actor::new(3, 3), Actor::new(4, 4));
    let shared = ticket(&anya, g, 3_500);
    events.extend([
        anya.emit(g, None, join(&vasya, &shared), 4_000),
        borya.emit(g, None, join(&gena, &shared), 4_001),
    ]);
    let refused = gena.add_device(g, 4_101);
    let next = anya.invite(g, 10_000, 6);
    events.extend([
        refused.clone(),
        anya.emit(g, None, join(&gena, &next), 11_000),
        gena.add_device(g, 12_000),
    ]);
    let said = gena.emit(g, CHANNEL, message(), 13_000);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &refused), Err(Reject::NotMember));
    assert_eq!(t.verdict(&said, None), Verdict::Accept);
}

/// The clock of the newcomer is 5 minutes slow, so their first event is ordered
/// before their admission.
#[test]
fn newcomer_with_a_slow_clock_joins_after_correcting_it() {
    let (g, mut anya, _, mut events) = two_member_group();
    let mut vasya = Actor::new(3, 3);
    let (now, slow) = (10_000_000, 9_700_000);
    let added = anya.emit(g, None, add(&vasya), now);
    vasya.clock.observe(added.content.hlc, slow);
    let early = vasya.add_device(g, slow);
    let again = vasya.add_device(g, now + 60_000);
    events.extend([added, early.clone(), again.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &early), Err(Reject::NotMember));
    assert_eq!(verdict(&t, &again), Ok(()));
}

#[test]
fn events_of_a_refused_device_belong_to_the_history_of_a_known_person() {
    let (g, mut anya, _, mut events) = two_member_group();
    let mut gena = Actor::new(4, 4);
    let (user, device) = (gena.user.id(), gena.device.id());
    events.push(gena.add_device(g, 4_000));
    let t = Timeline::build(g, &events);
    assert!(!t.belongs(&user, &device), "nobody has let them in");
    events.push(anya.emit(g, None, add(&gena), 5_000));
    let t = Timeline::build(g, &events);
    assert!(!t.has_device(&user, &device) && t.belongs(&user, &device));
    // Under the name of Gena, but without a certificate.
    let mut liar = Actor::new(3, 9);
    let cert = liar.user.certify(g, liar.device.id());
    let hlc = Hlc { ms: 6_000, c: 0 };
    let body = Body::DeviceAdd { cert }.seal(SALT).unwrap();
    let content = EventContent::new(g, user, liar.device.id(), None, hlc, None, &body);
    events.push(liar.sign(content, body.bytes));
    liar.head = None;
    let t = Timeline::build(g, &events);
    assert!(!t.belongs(&user, &liar.device.id()));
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
        assert_eq!(t.belongs(&user, &device), fits);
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
        seen: [borya.seen(), second.seen()].concat(),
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
    let own = second.emit(g, None, revoke_own(g, &second, &borya, 9), 5_000);
    let foreign = borya.emit(g, None, revoke(&anya, 0), 5_000);
    let leave = borya.emit(g, None, remove(&borya), 5_000);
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
fn an_admin_is_never_suspended() {
    let (g, mut anya, borya, mut events) = two_member_group();
    let itself = anya.emit(g, None, suspend(&anya, true), 4_000);
    let member = anya.emit(g, None, suspend(&borya, true), 4_000);
    let promote = anya.emit(g, None, role(&borya, Role::Admin), 5_000);
    events.extend([itself.clone(), member, promote.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &itself), Err(Reject::AdminCannotBeSuspended));
    assert_eq!(verdict(&t, &promote), Err(Reject::AdminCannotBeSuspended));
}

#[test]
fn future_hlc_orders_the_same_everywhere() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    let far = Hlc {
        ms: 10_000_000_000_000,
        c: 0,
    };
    events.push(borya.emit_at(g, None, remove(&borya), far));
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
    let ticket = ticket(&anya, g, 3_500);
    let same = Hlc { ms: 9_000, c: 0 };
    events.extend([
        borya.emit(g, None, join(&vasya, &ticket), 4_000),
        anya.emit(g, None, join(&gena, &ticket), 4_000),
        vasya.add_device(g, 5_000),
        anya.emit(g, None, suspend(&vasya, true), 5_500),
        vasya.emit(g, None, remove(&vasya), 5_600),
        anya.emit(g, None, suspend(&vasya, false), 6_000),
        anya.emit(g, None, role(&borya, Role::Admin), 7_000),
        borya.emit(g, None, revoke(&vasya, 1), 8_000),
        vasya.emit(g, None, remove(&vasya), 8_500),
        borya.emit(g, None, remove(&vasya), 8_600),
        anya.emit_at(g, None, remove(&borya), same),
        borya.emit_at(g, None, remove(&anya), same),
    ]);
    let mut new = Actor::new(2, 5);
    events.extend([
        new.add_device(g, 9_500),
        new.emit(g, None, revoke_own(g, &new, &borya, borya.seq() - 1), 9_600),
    ]);
    (g, events)
}

static SCENARIO: LazyLock<(GroupId, Vec<VerifiedEvent>)> = LazyLock::new(scenario);

/// Who, what, about whom, at what time and how much of it they have seen.
type Move = (usize, u8, usize, u64, u64);

fn moves(people: std::ops::Range<usize>) -> impl Strategy<Value = Vec<Move>> {
    let step = (people, 0u8..9, 0usize..5, 1u64..90, 0u64..12);
    proptest::collection::vec(step, 1..40)
}

/// Does all that with a modified program: it writes at any time it likes and
/// does not ask whether the others will accept it.
fn act(g: GroupId, people: &mut [Actor; 5], moves: &[Move]) -> Vec<VerifiedEvent> {
    let mut events = vec![];
    for &(who, what, whom, second, number) in moves {
        let target = &people[whom];
        let (user, device) = (target.user.id(), target.device.id());
        let seen = match number % 3 {
            0 => vec![],
            _ => vec![(device, number)],
        };
        let role = |role, seen| Body::MemberRole { user, role, seen };
        let via = |maker: usize, secret| {
            let ticket = people[maker].invite(g, 1_000, secret);
            Admission::Invite(ticket.pass(user))
        };
        let body = match what {
            0 => Body::MemberRemove { user, seen },
            1 => role(Role::Admin, seen),
            2 => role(Role::Member, seen),
            3 => revoke(target, number),
            4 => add(target),
            5 => Body::DeviceAdd {
                cert: people[who].user.certify(g, people[who].device.id()),
            },
            6 => Body::MemberSuspend {
                user,
                suspended: number % 2 == 0,
                seen,
            },
            7 => Body::MemberAdd {
                user,
                via: via(who, number as u8 % 3),
            },
            _ => Body::InviteRevoke {
                invite: people[0].invite(g, 1_000, 1).invite.id(),
            },
        };
        let hlc = Hlc {
            ms: second * 1_000,
            c: 0,
        };
        events.push(people[who].emit_at(g, None, body, hlc));
    }
    events
}

proptest! {
    /// Whatever admins with modified programs do, everyone sees the same group,
    /// and the founder is still an admin in it.
    #[test]
    fn nobody_takes_the_group_from_its_founder(moves in moves(1..5)) {
        let (g, [anya, borya, vasya], mut events) = three_admins();
        let (founder, device) = (anya.user.id(), anya.device.id());
        let mut people = [anya, borya, vasya, Actor::new(4, 4), Actor::new(5, 5)];
        events.extend(act(g, &mut people, &moves));
        let forward = Timeline::build(g, &events);
        events.reverse();
        let backward = Timeline::build(g, &events);
        prop_assert_eq!(forward.members(), backward.members());
        for event in &events {
            let (there, back) = (forward.control_verdict(&event.id), backward.control_verdict(&event.id));
            prop_assert_eq!(there, back);
        }
        prop_assert_eq!(forward.members().get(&founder).map(|m| m.role), Some(Role::Admin));
        prop_assert!(forward.device_ok(&founder, &device, u64::MAX));
    }

    /// Someone is removed, or the owner of a stolen device revokes it. Whatever
    /// they write after that, with any device and at any time, changes nothing.
    #[test]
    fn nobody_strikes_back_from_the_past(
        before in moves(1..5),
        (who, is_theft, has_new_device) in (0usize..5, any::<bool>(), any::<bool>()),
        after in moves(1..5),
    ) {
        let (g, [anya, borya, vasya], mut events) = three_admins();
        let mut people = [anya, borya, vasya, Actor::new(4, 4), Actor::new(5, 5)];
        // Not members yet, but the certificates of their devices are known.
        events.extend(people[3..].iter_mut().map(|who| who.add_device(g, 1_500)));
        events.extend(act(g, &mut people, &before));
        let seeds = [(1, 1), (2, 2), (3, 3), (4, 4), (5, 5)];
        let is_theft = is_theft || who == 0;
        if is_theft {
            let mut owner = Actor::new(seeds[who].0, 90);
            events.push(owner.add_device(g, 100_000));
            let last = people[who].seq();
            events.push(owner.emit(g, None, revoke_own(g, &owner, &people[who], last), 100_001));
        } else {
            let decision = remove(&people[who]);
            events.push(people[0].emit(g, None, decision, 100_000));
        }
        let decided = Timeline::build(g, &events);
        let known = events.len();

        // A thief does not have the key that certifies devices.
        if has_new_device && !is_theft {
            people[who] = Actor::new(seeds[who].0, 80);
            events.push(people[who].add_device(g, 500));
        }
        let after: Vec<_> = after.into_iter().map(|step| (who, step.1, step.2, step.3, step.4)).collect();
        let after = act(g, &mut people, &after);
        // Only the owner of the key can write such an event.
        let after = after.into_iter().filter(|e| !is_theft || e.content.kind != "device.add");
        events.extend(after);
        let t = Timeline::build(g, &events);
        prop_assert_eq!(t.members(), decided.members());
        for event in &events[..known] {
            prop_assert_eq!(t.control_verdict(&event.id), decided.control_verdict(&event.id));
        }
        for event in &events[known..] {
            prop_assert!(t.control_verdict(&event.id).unwrap().is_err(), "{}", event.content.kind);
        }
    }

    /// Anya has left, and Vasya is an admin since she has made him one on her
    /// second computer. That does not help him against Borya, who was first,
    /// even though he may say anything about the devices of Anya.
    #[test]
    fn a_junior_admin_does_not_overthrow_a_senior_one(moves in moves(2..5)) {
        let (g, mut anya, mut borya, _) = two_member_group();
        let (mut vasya, mut second) = (Actor::new(3, 3), Actor::new(1, 6));
        let founded = Actor::new(1, 1).create_group(1_000).1;
        anya.head = Some(founded.head());
        borya.head = None;
        let door = anya.invite(g, 1_500, 77);
        let mut events = vec![
            founded,
            second.add_device(g, 1_600),
            second.emit(g, None, join(&borya, &door), 2_000),
            borya.add_device(g, 3_000),
            anya.emit(g, None, role(&borya, Role::Admin), 4_000),
            second.emit(g, None, add(&vasya), 4_500),
            vasya.add_device(g, 4_600),
            second.emit(g, None, role(&vasya, Role::Admin), 5_000),
        ];
        let leave = Body::MemberRemove {
            user: anya.user.id(),
            seen: [anya.seen(), second.seen()].concat(),
        };
        events.push(anya.emit(g, None, leave, 6_000));
        let (senior, device) = (borya.user.id(), borya.device.id());
        let before = Timeline::build(g, &events);
        prop_assert_eq!(before.members().get(&senior).map(|m| m.role), Some(Role::Admin));

        let mut people = [anya, borya, vasya, second, Actor::new(4, 4)];
        // The second computer of Anya is in a drawer.
        let moves: Vec<_> = moves.into_iter().filter(|step| step.0 != 3).collect();
        events.extend(act(g, &mut people, &moves));
        let t = Timeline::build(g, &events);
        prop_assert_eq!(t.members().get(&senior).map(|m| m.role), Some(Role::Admin));
        prop_assert!(t.device_ok(&senior, &device, u64::MAX));
    }
}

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
