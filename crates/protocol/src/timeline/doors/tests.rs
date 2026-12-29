//! Links of those who may invite without being an admin.

use super::*;
use crate::body::Seen;
use crate::hlc::Hlc;
use crate::ids::{GroupId, RoleId};
use crate::invite::Ticket;
use crate::rights::{Rights, RoleCard};
use crate::testkit::{Actor, two_member_group};
use crate::timeline::cuts::Turn;

const INVITER: Rights = Rights::of(&[Right::Invite]);

/// Anya is the founder, and Borya has a role that lets him invite.
struct Party {
    group: GroupId,
    anya: Actor,
    borya: Actor,
    role: RoleId,
    events: Vec<VerifiedEvent>,
}

fn card(rights: Rights) -> RoleCard {
    RoleCard {
        name: "зазывала".into(),
        colour: 0,
        rights,
    }
}

fn edit(role: Option<RoleId>, rights: Rights) -> Body {
    let card = card(rights);
    Body::RoleEdit { role, card }
}

fn give(user: &Actor, role: Role) -> Body {
    Body::MemberRole {
        user: user.user.id(),
        role,
        seen: user.seen(),
        owner_sig: None,
    }
}

fn remove(user: &Actor) -> Body {
    Body::MemberRemove {
        user: user.user.id(),
        seen: user.seen(),
        owner_sig: None,
    }
}

fn stolen(device: &Actor, last_valid_seq: u64) -> Body {
    Body::DeviceRevoke {
        user: device.user.id(),
        device: device.device.id(),
        last_valid_seq,
        owner_sig: None,
    }
}

fn guest(seed: u8) -> Actor {
    Actor::new(seed, seed)
}

fn saw(link: &Ticket, door: Option<&VerifiedEvent>) -> Body {
    Body::InviteSeen {
        invites: vec![(link.invite, door.map(|door| door.id))],
    }
}

fn close(link: &Ticket, door: Option<&VerifiedEvent>) -> Body {
    Body::InviteClose {
        invites: vec![(link.invite, door.map(|door| door.id))],
    }
}

/// `door` lets the user in.
fn join(user: &Actor, link: &Ticket, door: &Actor) -> Body {
    let user = user.user.id();
    let pass = link.pass(user, door.device.id());
    Body::MemberAdd {
        user,
        via: Admission::Invite(pass),
    }
}

impl Party {
    fn new() -> Party {
        let (group, mut anya, borya, mut events) = two_member_group();
        let made = anya.emit(group, None, Body::RoleCreate(card(INVITER)), 4_000);
        let role = RoleId(made.id);
        let given = anya.emit(group, None, give(&borya, Role::Own(role)), 5_000);
        events.extend([made, given]);
        Party {
            group,
            anya,
            borya,
            role,
            events,
        }
    }

    fn timeline(&self) -> Timeline {
        Timeline::build(self.group, &self.events)
    }

    fn by_anya(&mut self, body: Body, ms: u64) -> VerifiedEvent {
        let event = self.anya.emit(self.group, None, body, ms);
        self.events.push(event.clone());
        event
    }

    fn by_borya(&mut self, body: Body, ms: u64) -> VerifiedEvent {
        let event = self.borya.emit(self.group, None, body, ms);
        self.events.push(event.clone());
        event
    }

    fn link_of_borya(&mut self, ms: u64, secret: u8) -> Ticket {
        let (link, created) = self.borya.invite(self.group, ms, secret);
        self.events.push(created);
        link
    }

    fn lets_in(&mut self, user: &Actor, link: &Ticket, ms: u64) -> VerifiedEvent {
        let body = join(user, link, &self.anya);
        self.by_anya(body, ms)
    }

    fn verdict(&self, event: &VerifiedEvent) -> Result<(), Reject> {
        let t = self.timeline();
        t.control_verdict(&event.id).expect("a control event")
    }

    /// What the program of Anya has to say.
    fn to_say(&self, decision: Option<&Body>) -> Vec<Body> {
        let t = self.timeline();
        t.about_invites(&self.events, &self.anya.user.id(), decision)
    }
}

#[test]
fn invite_works_while_its_author_may_invite() {
    let mut party = Party::new();
    let links = [1, 2].map(|secret| party.link_of_borya(6_000, secret));
    let first = party.lets_in(&guest(3), &links[0], 7_000);
    assert_eq!(party.verdict(&first), Ok(()));
    assert_eq!(party.timeline().check_invite(&links[1].invite), Ok(()));

    party.by_anya(edit(Some(party.role), Rights::NONE), 8_000);
    let late = party.lets_in(&guest(4), &links[1], 9_000);
    let own = party.borya.invite(party.group, 9_000, 3).1;
    party.events.push(own.clone());
    assert_eq!(party.verdict(&first), Ok(()));
    assert_eq!(party.verdict(&late), Err(Reject::BadInvite));
    assert_eq!(party.verdict(&own), Err(Reject::NotAllowed));
    let check = party.timeline().check_invite(&links[1].invite);
    assert_eq!(check, Err(Reject::BadInvite));
}

/// Nobody knows how long such a link would be kept, and one day the right could
/// be given back.
#[test]
fn links_are_closed_with_the_right() {
    type Loss = fn(&mut Party);
    let losses: [Loss; 4] = [
        |party| {
            party.by_anya(edit(Some(party.role), Rights::NONE), 8_000);
        },
        |party| {
            party.by_anya(Body::RoleDelete { role: party.role }, 8_000);
        },
        |party| {
            party.by_anya(give(&party.borya, Role::Member), 8_000);
        },
        |party| {
            party.by_anya(edit(None, INVITER), 3_500);
            party.by_anya(Body::RoleDelete { role: party.role }, 8_000);
            assert_eq!(party.to_say(None), [], "everyone may invite");
            party.by_anya(edit(None, Rights::NONE), 8_000);
        },
    ];
    for lose in losses {
        let mut party = Party::new();
        let links = [1, 2].map(|secret| party.link_of_borya(6_000, secret));
        let (_, of_anya) = party.anya.invite(party.group, 6_000, 3);
        party.events.push(of_anya);
        let door = party.lets_in(&guest(3), &links[0], 7_000);
        party.by_anya(saw(&links[0], Some(&door)), 7_001);
        assert_eq!(party.to_say(None), []);

        lose(&mut party);
        assert_eq!(party.to_say(None), [saw(&links[1], None)]);
        party.by_anya(saw(&links[1], None), 9_000);
        assert_eq!(party.to_say(None), []);
        assert_eq!(party.verdict(&door), Ok(()));
    }
}

#[test]
fn links_stay_with_a_role_that_may_invite() {
    let mut party = Party::new();
    let link = party.link_of_borya(6_000, 1);
    let other = party.by_anya(Body::RoleCreate(card(INVITER)), 7_000);
    let same = give(&party.borya, Role::Own(RoleId(other.id)));
    assert_eq!(party.to_say(Some(&same)), []);
    let less = give(&party.borya, Role::Member);
    assert_eq!(party.to_say(Some(&less)), [saw(&link, None)]);
}

#[test]
fn own_links_can_be_cancelled_and_others_cannot() {
    let mut party = Party::new();
    let own = party.link_of_borya(6_000, 1);
    let (other, created) = party.anya.invite(party.group, 6_000, 2);
    party.events.push(created);
    let foreign = party.by_borya(close(&other, None), 7_000);
    assert_eq!(party.verdict(&foreign), Err(Reject::NotAdmin));
    assert_eq!(party.timeline().check_invite(&other.invite), Ok(()));

    let cancel = party.by_borya(close(&own, None), 7_000);
    let late = party.lets_in(&guest(3), &own, 8_000);
    assert_eq!(party.verdict(&cancel), Ok(()));
    assert_eq!(party.verdict(&late), Err(Reject::InviteRevoked));
    let check = party.timeline().check_invite(&own.invite);
    assert_eq!(check, Err(Reject::InviteRevoked));

    party.by_anya(edit(Some(party.role), Rights::NONE), 9_000);
    let without = party.by_borya(close(&own, None), 10_000);
    assert_eq!(party.verdict(&without), Err(Reject::NotAllowed));
}

/// The guest has come in before that, or an admin has seen them. Otherwise anyone
/// who may invite could throw out everybody they have ever invited.
#[test]
fn own_cancel_does_not_throw_out_a_confirmed_guest() {
    let mut party = Party::new();
    let links = [1, 2].map(|secret| party.link_of_borya(6_000, secret));
    let early = party.lets_in(&guest(3), &links[0], 7_000);
    let late = party.lets_in(&guest(4), &links[1], 9_000);
    for link in &links {
        party.by_borya(close(link, None), 8_000);
    }
    assert_eq!(party.verdict(&early), Ok(()));
    assert_eq!(party.verdict(&late), Err(Reject::InviteRevoked));

    party.by_anya(saw(&links[1], Some(&late)), 10_000);
    assert_eq!(party.verdict(&early), Ok(()));
    assert_eq!(party.verdict(&late), Ok(()));
}

/// The time on the event that lets someone in is up to its author, so an admin
/// has to say that nobody has come in with a cancelled link.
#[test]
fn program_of_an_admin_confirms_a_cancelled_link() {
    let mut party = Party::new();
    let link = party.link_of_borya(6_000, 1);
    party.by_borya(close(&link, None), 8_000);
    assert_eq!(party.to_say(None), [saw(&link, None)]);
    party.by_anya(saw(&link, None), 9_000);
    assert_eq!(party.to_say(None), []);
    let past = Hlc { ms: 7_000, c: 0 };
    let body = join(&guest(3), &link, &party.borya);
    let trick = party.borya.emit_at(party.group, None, body, past);
    party.events.push(trick.clone());
    assert_eq!(party.verdict(&trick), Err(Reject::InviteRevoked));
}

#[test]
fn only_admins_confirm_guests() {
    let mut party = Party::new();
    let link = party.link_of_borya(6_000, 1);
    let door = party.lets_in(&guest(3), &link, 7_000);
    let of_borya = party.borya.user.id();
    let t = party.timeline();
    assert_eq!(t.about_invites(&party.events, &of_borya, None), []);
    for body in [
        saw(&link, Some(&door)),
        saw(&link, None),
        close(&link, Some(&door)),
    ] {
        let word = party.by_borya(body, 8_000);
        assert_eq!(party.verdict(&word), Err(Reject::NotAdmin));
    }
    assert_eq!(party.verdict(&door), Ok(()));
}

/// Vera, an admin too, was offline and knows nothing of the link when she
/// decides something about Borya. Whom the program of Anya has seen stays, and
/// nobody else comes in with that link.
#[test]
fn guest_whom_an_admin_has_seen_stays_whatever_another_one_has_missed() {
    let decisions: [fn(&Actor, RoleId, Seen) -> Body; 5] = [
        |borya, role, seen| Body::MemberRole {
            user: borya.user.id(),
            role: Role::Own(role),
            seen,
            owner_sig: None,
        },
        |borya, _, seen| Body::MemberRole {
            user: borya.user.id(),
            role: Role::Member,
            seen,
            owner_sig: None,
        },
        |borya, _, seen| Body::MemberSeen {
            user: borya.user.id(),
            seen,
        },
        |borya, _, seen| Body::MemberSuspend {
            user: borya.user.id(),
            suspended: true,
            seen,
        },
        |borya, _, seen| Body::MemberRemove {
            user: borya.user.id(),
            seen,
            owner_sig: None,
        },
    ];
    for (n, decide) in decisions.into_iter().enumerate() {
        let mut party = Party::new();
        let mut vera = guest(8);
        let user = vera.user.id();
        let via = Admission::ByAdmin;
        party.by_anya(Body::MemberAdd { user, via }, 5_100);
        party.events.push(vera.add_device(party.group, 5_200));
        party.by_anya(give(&vera, Role::Admin), 5_300);

        let (seen, last) = (party.borya.seen(), party.borya.seq());
        let link = party.link_of_borya(6_000, 1);
        let door = party.lets_in(&guest(3), &link, 7_000);
        party.by_anya(saw(&link, Some(&door)), 7_001);
        let decision = decide(&party.borya, party.role, seen);
        let decision = vera.emit(party.group, None, decision, 8_000);
        party.events.push(decision.clone());
        assert_eq!(party.verdict(&decision), Ok(()), "{n}");
        assert_eq!(party.verdict(&door), Ok(()), "{n}");
        assert_eq!(party.to_say(None), [], "{n}");

        let again = party.lets_in(&guest(4), &link, 9_000);
        assert!(party.verdict(&again).is_err(), "{n}");
        for invite in party.timeline().invites().values() {
            assert_eq!(invite.guest, Some(guest(3).user.id()), "{n}");
        }

        // It was not Borya at all.
        let revoke = stolen(&party.borya, last);
        party.by_anya(revoke, 10_000);
        assert_eq!(party.verdict(&door), Err(Reject::UnknownInvite), "{n}");
    }
}

/// Whoever has the computer has the links that were made on it.
#[test]
fn own_program_cancels_the_links_of_a_stolen_computer() {
    let mut party = Party::new();
    let link = party.link_of_borya(6_000, 1);
    let mut fresh = Actor::new(2, 9);
    party.events.push(fresh.add_device(party.group, 9_000));
    let (_, other) = fresh.invite(party.group, 9_001, 2);
    party.events.push(other);
    let revoke = stolen(&party.borya, party.borya.seq());
    let user = fresh.user.id();
    let t = party.timeline();
    let say = t.about_invites(&party.events, &user, Some(&revoke));
    assert_eq!(say, [close(&link, None)]);

    let leave = t.about_invites(&party.events, &user, Some(&remove(&fresh)));
    let closed = leave.iter().map(|body| match body {
        Body::InviteClose { invites } => invites.len(),
        other => panic!("{other:?}"),
    });
    assert_eq!(closed.collect::<Vec<_>>(), [2]);
}

/// Gena was invited by Borya, who says later that his computer had been stolen
/// before that.
#[test]
fn guest_goes_with_a_stolen_computer_unless_they_are_an_admin() {
    for is_admin in [false, true] {
        let mut party = Party::new();
        let before = party.borya.seq();
        let link = party.link_of_borya(6_000, 1);
        let mut gena = guest(3);
        let door = party.lets_in(&gena, &link, 7_000);
        party.events.push(gena.add_device(party.group, 7_500));
        if is_admin {
            let promote = give(&gena, Role::Admin);
            let group = party.group;
            party.anya.decide(group, &mut party.events, promote, 8_000);
        }
        let added = gena.emit(party.group, None, stolen(&guest(5), 0), 8_500);
        party.events.push(added);
        let mut fresh = Actor::new(2, 9);
        party.events.push(fresh.add_device(party.group, 9_000));
        let revoke = stolen(&party.borya, before);
        fresh.decide(party.group, &mut party.events, revoke, 9_001);
        let t = party.timeline();
        assert_eq!(party.verdict(&door).is_ok(), is_admin);
        let user = gena.user.id();
        assert_eq!(t.members().contains_key(&user), is_admin);
        assert_eq!(t.ranks.contains_key(&user), is_admin);
    }
}

/// Borya has invited Vasya and Vasya has invited Gena, who is an admin now. Then
/// it turns out that Vasya came in from a stolen computer and has never been one
/// of us. Peers do not keep events of strangers, but this link they need.
#[test]
fn link_of_a_stranger_stays_for_the_admin_who_has_come_in_with_it() {
    let mut party = Party::new();
    let group = party.group;
    party.by_anya(edit(None, INVITER), 5_500);
    let before = party.borya.seq();
    let link = party.link_of_borya(6_000, 1);
    let (mut vasya, mut gena) = (guest(3), guest(4));
    let first = party.lets_in(&vasya, &link, 7_000);
    party.events.push(vasya.add_device(group, 7_500));
    let (second_link, created) = vasya.invite(group, 8_000, 2);
    party.events.push(created.clone());
    let second = party.lets_in(&gena, &second_link, 9_000);
    party.events.push(gena.add_device(group, 9_500));
    let promote = give(&gena, Role::Admin);
    party
        .anya
        .decide(group, &mut party.events, promote.clone(), 10_000);

    let mut fresh = Actor::new(2, 9);
    party.events.push(fresh.add_device(group, 11_000));
    let revoke = stolen(&party.borya, before);
    fresh.decide(group, &mut party.events, revoke, 11_001);
    let t = party.timeline();
    assert_eq!(party.verdict(&first), Err(Reject::UnknownInvite));
    assert_eq!(party.verdict(&created), Err(Reject::NotMember));
    assert_eq!(party.verdict(&second), Ok(()));
    assert!(t.ranks.contains_key(&gena.user.id()));

    let known = |event: &VerifiedEvent| t.has_device(&event.content.author, &event.content.device);
    party.events.retain(known);
    let again = party.timeline();
    assert_eq!(t.members(), again.members());
    assert_eq!(t.changes, again.changes);

    // Another admin can still say that they know how Gena has come in.
    party.by_anya(give(&gena, Role::Member), 12_000);
    party.anya.decide(group, &mut party.events, promote, 13_000);
    let t = party.timeline();
    assert!(t.ranks.contains_key(&gena.user.id()));
}

/// For every turn the group is worked out once more, so it must not take
/// thousands of them to hear out one person with a modified program.
#[test]
fn whoever_is_out_has_one_turn() {
    let mut party = Party::new();
    party.by_anya(remove(&party.borya), 8_000);
    for n in 1..20 {
        let revoke = stolen(&party.borya, 100 - n);
        let event = party.borya.declare(party.group, revoke, 9_000 + n);
        party.events.push(event);
    }
    let t = party.timeline();
    let turns = t.decisions.iter().map(|decision| &decision.turn);
    let mut turns: Vec<_> = turns
        .filter(|turn| matches!(turn, Turn::Member { .. }))
        .collect();
    assert_eq!(turns.len(), 19);
    turns.sort();
    turns.dedup();
    assert_eq!(turns.len(), 1);
}

/// A friend who was removed in anger still has the 24 words.
#[test]
fn nobody_takes_back_what_they_did_before_they_were_removed() {
    let mut party = Party::new();
    let link = party.link_of_borya(6_000, 1);
    let door = party.lets_in(&guest(3), &link, 7_000);
    party.by_anya(remove(&party.borya), 8_000);
    for ms in [5_500, 9_000] {
        let revoke = stolen(&party.borya, 0);
        let mut fresh = Actor::new(2, ms as u8);
        party.events.push(fresh.add_device(party.group, ms));
        let event = fresh.declare(party.group, revoke, ms);
        party.events.push(event);
        assert_eq!(party.verdict(&door), Ok(()));
    }

    // Not even after coming back.
    let back = Body::MemberAdd {
        user: party.borya.user.id(),
        via: Admission::ByAdmin,
    };
    party.by_anya(back, 10_000);
    let mut fresh = Actor::new(2, 77);
    party.events.push(fresh.add_device(party.group, 11_000));
    for body in [
        stolen(&party.borya, 0),
        Body::MemberRemove {
            user: party.borya.user.id(),
            seen: Seen::default(),
            owner_sig: None,
        },
    ] {
        let event = fresh.declare(party.group, body, 11_001);
        party.events.push(event.clone());
        assert_eq!(party.verdict(&event), Ok(()));
        assert_eq!(party.verdict(&door), Ok(()));
    }
}
