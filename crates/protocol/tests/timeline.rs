//! Who is in the group: every rule of the membership table in docs/protocol.md.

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
    }
}

fn role(user: &Actor, role: Role) -> Body {
    Body::MemberRole {
        user: user.user.id(),
        role,
    }
}

fn suspend(user: &Actor, suspended: bool) -> Body {
    Body::MemberSuspend {
        user: user.user.id(),
        suspended,
    }
}

fn revoke(device: &Actor, last_valid_seq: u64) -> Body {
    Body::DeviceRevoke {
        device: device.device.id(),
        last_valid_seq,
    }
}

fn ticket(admin: &Actor, group: GroupId, issued_ms: u64) -> Ticket {
    let issued = Hlc {
        ms: issued_ms,
        c: 0,
    };
    Ticket::new(&admin.user, group, issued, vec![], [5; 32]).unwrap()
}

fn join(user: &Actor, ticket: &Ticket) -> Body {
    Body::MemberAdd {
        user: user.user.id(),
        via: Admission::Invite {
            invite: ticket.invite.clone(),
            secret: ticket.secret,
        },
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
    let g = GroupId::derive(anya.user.id(), [1; 16]);
    let create = |author: &Actor, nonce, cert_group, seq| {
        let body = Body::GroupCreate {
            nonce,
            name: "test".into(),
            cert: author.user.certify(cert_group, author.device.id()),
        };
        let hlc = Hlc { ms: 1_000, c: 0 };
        let (user, device) = (author.user.id(), author.device.id());
        author.sign(&EventContent::new(g, user, device, seq, hlc, None, &body).unwrap())
    };
    let good = create(&anya, [1; 16], g, 1);
    assert_eq!(
        verdict(&Timeline::build(g, std::slice::from_ref(&good)), &good),
        Ok(())
    );
    for bad in [
        create(&anya, [2; 16], g, 1),
        create(&Actor::new(2, 2), [1; 16], g, 1),
        create(&anya, [1; 16], GroupId([0; 32]), 1),
        create(&anya, [1; 16], g, 2),
    ] {
        let t = Timeline::build(g, std::slice::from_ref(&bad));
        assert_eq!(verdict(&t, &bad), Err(Reject::BadGenesis));
        assert!(t.members().is_empty());
    }
}

#[test]
fn second_genesis_is_rejected() {
    let (g, mut anya, _, mut events) = two_member_group();
    anya.seq = 0;
    let (_, again) = anya.create_group(4_000);
    events.push(again.clone());
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &again), Err(Reject::BadGenesis));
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
    let at = |ms| t.status_at(&user, &(Hlc { ms, c: 0 }, EventId([0; 32])));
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
    assert_eq!(t.status_at(&borya.user.id(), &added), Status::NotMember);
    let next = (Hlc { c: 1, ..added.0 }, added.1);
    let status = t.status_at(&borya.user.id(), &next);
    assert_eq!(status, Status::Active(Role::Member));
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
    let mut broken = anya.emit(g, None, remove(&borya), 4_000).content;
    broken.body.truncate(5);
    let broken = anya.sign(&broken);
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
fn concurrent_mutual_removal_keeps_exactly_one_admin() {
    let (g, mut anya, mut borya, mut events) = two_member_group();
    events.push(anya.emit(g, None, role(&borya, Role::Admin), 4_000));
    let hlc = Hlc { ms: 5_000, c: 0 };
    let removals = [
        anya.emit_at(g, None, remove(&borya), hlc),
        borya.emit_at(g, None, remove(&anya), hlc),
    ];
    events.extend(removals.clone());
    let t = Timeline::build(g, &events);

    let first = removals.iter().min_by_key(|e| e.order_key()).unwrap();
    let second = removals.iter().max_by_key(|e| e.order_key()).unwrap();
    assert_eq!(admins(&t), [first.content.author]);
    assert_eq!(verdict(&t, first), Ok(()));
    assert_eq!(verdict(&t, second), Err(Reject::NotMember));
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
    let tickets = [forged, wrong_secret, from_member, other_group];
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
    let ticket = ticket(&anya, g, 3_500);
    let promote = anya.emit(g, None, role(&borya, Role::Admin), 4_000);
    let demote = borya.emit(g, None, role(&anya, Role::Member), 5_000);
    let late = borya.emit(g, None, join(&Actor::new(3, 3), &ticket), 6_000);
    events.extend([promote, demote, late.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &late), Err(Reject::BadInvite));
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
    let revoked = new.emit(g, None, revoke(&old, 1), 5_000);
    events.extend([added.clone(), revoked.clone()]);
    let t = Timeline::build(g, &events);
    assert_eq!(verdict(&t, &added), Ok(()));
    assert_eq!(verdict(&t, &revoked), Ok(()));
    let user = new.user.id();
    assert!(t.device_ok(&user, &new.device.id(), 3));
    assert!(!t.device_ok(&user, &old.device.id(), 2));
}

#[test]
fn device_needs_a_valid_certificate_and_its_first_event() {
    let (g, _, borya, events) = two_member_group();
    let borya_id = borya.user.id();
    let vasya = Actor::new(3, 3);
    let attempt = |seq, cert| {
        let new = Actor::new(2, 5);
        let hlc = Hlc { ms: 4_000, c: 0 };
        let body = Body::DeviceAdd { cert };
        let content = EventContent::new(g, borya_id, new.device.id(), seq, hlc, None, &body);
        let event = new.sign(&content.unwrap());
        let events = [events.clone(), vec![event.clone()]].concat();
        verdict(&Timeline::build(g, &events), &event)
    };
    let new = Actor::new(2, 5).device.id();
    let good = borya.user.certify(g, new);
    assert_eq!(attempt(1, good.clone()), Ok(()));
    assert_eq!(attempt(2, good.clone()), Err(Reject::BadDevice));
    let mut forged = good;
    forged.sig = vasya.user.certify(g, new).sig;
    for cert in [
        forged,
        vasya.user.certify(g, new),
        borya.user.certify(g, vasya.device.id()),
        borya.user.certify(GroupId([0; 32]), new),
    ] {
        assert_eq!(attempt(1, cert), Err(Reject::BadDevice));
    }
}

#[test]
fn returning_member_keeps_devices_and_revocations() {
    let (g, mut anya, borya, mut events) = two_member_group();
    let mut second = Actor::new(2, 5);
    events.extend([
        second.add_device(g, 4_000),
        anya.emit(g, None, revoke(&borya, 1), 5_000),
        anya.emit(g, None, remove(&borya), 6_000),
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
    let own = second.emit(g, None, revoke(&borya, 9), 5_000);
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
    let status = forward.status_at(&borya.user.id(), &now);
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
            prop_assert!(a.control_verdict(&e.id).is_some());
            prop_assert_eq!(a.control_verdict(&e.id), b.control_verdict(&e.id));
        }
    }
}
