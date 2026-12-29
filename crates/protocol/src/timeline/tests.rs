//! What must hold whatever people with modified programs write.

use std::ops::Range;

use proptest::prelude::*;

use super::*;
use crate::hlc::Hlc;
use crate::invite::Ticket;
use crate::rights::{Rights, RoleCard};
use crate::testkit::Actor;

/// Who, what, about whom, at what time, and how much of it they admit.
type Move = (usize, u8, usize, u64, u64);

/// Computers of people, by the seeds of their keys. The first is the founder,
/// the next two are admins, the others only have certificates. The last two are
/// second computers of the founder and of the next admin.
const PEOPLE: [(u8, u8); 8] = [
    (1, 1),
    (2, 2),
    (3, 3),
    (4, 4),
    (5, 5),
    (6, 6),
    (1, 7),
    (2, 8),
];

struct World {
    group: GroupId,
    people: Vec<Actor>,
    links: Vec<Ticket>,
    roles: Vec<RoleId>,
    /// Who has let someone in with what, whether that counts or not.
    doors: Vec<(EventId, EventId)>,
    events: Vec<VerifiedEvent>,
}

/// What those who act have in their hands.
struct Powers<'a> {
    /// Whether they have the 24 words of the person whose computer it is.
    keys: &'a dyn Fn(usize) -> bool,
    links: &'a dyn Fn(&Ticket) -> bool,
    /// They do not claim to have seen what has not happened yet.
    honest: bool,
}

const EVERYTHING: Powers = Powers {
    keys: &|_| true,
    links: &|_| true,
    honest: false,
};

fn moves(people: impl Into<Option<Range<usize>>>) -> impl Strategy<Value = Vec<Move>> {
    let people = people.into().unwrap_or(0..PEOPLE.len());
    let step = (people, 0u8..18, 0usize..PEOPLE.len(), 1u64..90, 0u64..12);
    proptest::collection::vec(step, 1..50)
}

impl World {
    /// Borya is an admin since the 4th second and Vasya since the 5th. Sometimes
    /// everybody may invite.
    fn new(all_invite: bool) -> World {
        let mut people = Vec::from(PEOPLE.map(|(user, device)| Actor::new(user, device)));
        let (group, founded) = people[0].create_group(1_000);
        let mut world = World {
            group,
            people: vec![],
            links: vec![],
            roles: vec![],
            doors: vec![],
            events: vec![founded],
        };
        for (n, who) in people.iter_mut().enumerate().skip(1) {
            world.events.push(who.add_device(group, 1_500 + n as u64));
        }
        for (n, ms) in [(1, 2_000), (2, 3_000)] {
            let user = people[n].user.id();
            let via = Admission::ByAdmin;
            let add = Body::MemberAdd { user, via };
            let promote = Body::MemberRole {
                user,
                role: Role::Admin,
                seen: Seen::default(),
                owner_sig: None,
            };
            world.events.push(people[0].emit(group, None, add, ms));
            world
                .events
                .push(people[0].emit(group, None, promote, ms + 2_000));
        }
        if all_invite {
            let card = RoleCard {
                name: String::new(),
                colour: 0,
                rights: Rights::ALL,
            };
            let edit = Body::RoleEdit { role: None, card };
            world.events.push(people[0].emit(group, None, edit, 5_500));
        }
        world.people = people;
        world
    }

    fn timeline(&self) -> Timeline {
        Timeline::build(self.group, &self.events)
    }

    /// The last events of all computers of a person.
    fn heads(&self, user: UserId) -> Vec<(DeviceId, u64)> {
        let own = self.people.iter().filter(|who| who.user.id() == user);
        own.map(|who| (who.device.id(), who.seq())).collect()
    }

    /// Does all that with a modified program: it writes at any time it likes and
    /// does not ask whether the others will accept it.
    fn act(&mut self, moves: &[Move], powers: &Powers) {
        for step in moves {
            self.step(*step, powers);
        }
    }

    fn step(&mut self, (who, what, whom, second, number): Move, powers: &Powers) {
        let target = &self.people[whom];
        let (user, device) = (target.user.id(), target.device.id());
        let number = match powers.honest {
            true => number.min(target.seq()),
            false => number,
        };
        let seen = Seen {
            devices: match number % 4 {
                0 => vec![],
                1 => self.heads(user),
                _ => vec![(device, number)],
            },
        };
        let owner_sig = None;
        let has_key = (powers.keys)(who);
        let secret = self.links.len() as u8;
        // Sometimes one that nobody has made.
        let role = match self.roles.get(number as usize) {
            Some(role) => *role,
            None => RoleId(EventId([number as u8; 32])),
        };
        let card = RoleCard {
            name: "роль".into(),
            colour: 0,
            rights: match number % 3 {
                0 => Rights::NONE,
                1 => Rights::OF_EVERYONE,
                _ => Rights::ALL,
            },
        };
        let body = match what {
            0 => Body::MemberRemove {
                user,
                seen,
                owner_sig,
            },
            1 | 2 => Body::MemberRole {
                user,
                role: if what == 1 { Role::Admin } else { Role::Member },
                seen,
                owner_sig,
            },
            3 => Body::DeviceRevoke {
                user,
                device,
                last_valid_seq: number,
                owner_sig,
            },
            4 => Body::MemberAdd {
                user,
                via: Admission::ByAdmin,
            },
            5 if has_key => Body::DeviceAdd {
                cert: self.people[who]
                    .user
                    .certify(self.group, self.people[who].device.id()),
            },
            6 => Body::MemberSuspend {
                user,
                suspended: number % 3 != 0,
                seen,
            },
            7 | 8 => {
                let known = self.links.iter().filter(|link| (powers.links)(link));
                let known: Vec<_> = known.collect();
                let Some(link) = known.get(number as usize % known.len().max(1)) else {
                    return;
                };
                let door = self.people[who].device.id();
                Body::MemberAdd {
                    user,
                    via: Admission::Invite(link.pass(user, door)),
                }
            }
            9 | 10 => {
                let (link, created) = self.people[who].invite(self.group, second * 1_000, secret);
                self.links.push(link);
                self.events.push(created);
                return;
            }
            11 if !self.links.is_empty() => {
                let number = number as usize;
                let invite = self.links[number % self.links.len()].invite;
                let doors = self.doors.iter().filter(|(used, _)| *used == invite);
                let doors: Vec<_> = doors.map(|(_, door)| *door).collect();
                match (doors.get(number % (doors.len() + 1)), second % 2) {
                    (Some(door), 0) => Body::InviteSeen {
                        invites: vec![(invite, Some(*door))],
                    },
                    (door, _) => Body::InviteClose {
                        invites: vec![(invite, door.copied())],
                    },
                }
            }
            13 => Body::RoleCreate(card),
            14 => Body::RoleEdit {
                role: (number % 4 != 0).then_some(role),
                card,
            },
            15 => Body::RoleDelete { role },
            16 => Body::MemberRole {
                user,
                role: Role::Own(role),
                seen,
                owner_sig,
            },
            17 => Body::MemberSeen { user, seen },
            // Leaves, or says that a computer of theirs was stolen.
            _ => {
                let own = &self.people[who];
                let other = self.people.iter().find(|other| {
                    other.user.id() == own.user.id() && other.device.id() != own.device.id()
                });
                match other {
                    Some(other) if number % 3 != 0 => Body::DeviceRevoke {
                        user: own.user.id(),
                        device: other.device.id(),
                        last_valid_seq: number,
                        owner_sig,
                    },
                    _ => Body::MemberRemove {
                        user: own.user.id(),
                        seen,
                        owner_sig,
                    },
                }
            }
        };
        let hlc = |c| Hlc {
            ms: second * 1_000,
            c,
        };
        // The program has not been changed so much that it forgets the invites.
        let me = self.people[who].user.id();
        if powers.honest || second % 3 != 0 {
            let t = self.timeline();
            for body in t.about_invites(&self.events, &me, Some(&body)) {
                let who = &mut self.people[who];
                self.events
                    .push(who.emit_at(self.group, None, body, hlc(0)));
            }
        }
        let is_role = matches!(body, Body::RoleCreate(_));
        let used = match &body {
            Body::MemberAdd {
                via: Admission::Invite(pass),
                ..
            } => Some(pass.invite),
            _ => None,
        };
        let is_own = match &body {
            Body::DeviceRevoke { user, .. }
            | Body::MemberRemove { user, .. }
            | Body::MemberRole { user, .. } => *user == me,
            _ => false,
        };
        let who = &mut self.people[who];
        let event = match has_key && is_own {
            true => who.declare_at(self.group, body, hlc(1)),
            false => who.emit_at(self.group, None, body, hlc(1)),
        };
        self.doors.extend(used.map(|invite| (invite, event.id)));
        self.roles.extend(is_role.then_some(RoleId(event.id)));
        self.events.push(event);
    }

    /// The program of the founder says who has come in, and the founder cancels
    /// all the invites that nobody has used. False if they have no computer left
    /// to say it from.
    fn close_all_invites(&mut self) -> bool {
        let t = self.timeline();
        let is_good = |who: &&mut Actor| {
            let (user, device) = (who.user.id(), who.device.id());
            t.ranks.contains_key(&user) && t.device_ok(&user, &device, u64::MAX)
        };
        let own = self
            .people
            .iter_mut()
            .filter(|who| who.user.id() == user(0));
        let Some(founder) = own.into_iter().find(is_good) else {
            return false;
        };
        let unused = t
            .invites
            .iter()
            .filter(|(_, invite)| invite.door().is_none());
        let cancel = Body::InviteClose {
            invites: unused.map(|(id, _)| (*id, None)).collect(),
        };
        let mut say = t.about_invites(&self.events, &founder.user.id(), None);
        say.push(cancel);
        for body in say {
            self.events
                .push(founder.emit(self.group, None, body, 90_000));
        }
        true
    }
}

/// Everything that follows from the rules.
type Outcome<'a> = (
    &'a BTreeMap<UserId, Member>,
    &'a BTreeMap<UserId, Vec<(Place, Status)>>,
    &'a BTreeMap<EventId, Invite>,
    &'a Roles,
    &'a BTreeMap<EventId, Result<(), Reject>>,
    &'a Vec<Decision>,
);

fn outcome(t: &Timeline) -> Outcome<'_> {
    (
        &t.members,
        &t.changes,
        &t.invites,
        &t.roles,
        &t.verdicts,
        &t.decisions,
    )
}

fn config() -> ProptestConfig {
    ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

fn user(n: usize) -> UserId {
    Actor::new(PEOPLE[n].0, PEOPLE[n].1).user.id()
}

proptest! {
    #![proptest_config(config())]

    /// The cuts are found step by step. In the end they must be those of the
    /// decisions that are in force, or two peers could end up with different
    /// groups.
    #[test]
    fn what_is_cut_off_follows_from_decisions_in_force(all_invite: bool, moves in moves(None)) {
        let mut world = World::new(all_invite);
        world.act(&moves, &EVERYTHING);
        let t = world.timeline();
        let in_force: BTreeSet<_> = t.decisions.iter().map(|decision| decision.id).collect();
        prop_assert_eq!(&t.cuts.decisions, &in_force);

        let mut cuts = Cuts::default();
        for decision in t.decisions.iter().cloned() {
            cuts.add(decision);
        }
        let claims = Claim::all(world.group, world.events.iter().collect());
        let mut order = Order::new(&claims);
        order.update(&cuts, &world.events.iter().map(|event| event.content.author).collect());
        let again = Timeline::fold(world.group, &order, cuts);
        prop_assert_eq!(outcome(&t), outcome(&again));
    }

    /// Peers get events in any order, and do not keep those of strangers.
    #[test]
    fn everyone_comes_to_the_same_group(all_invite: bool, moves in moves(None)) {
        let mut world = World::new(all_invite);
        world.act(&moves, &EVERYTHING);
        let t = world.timeline();
        world.events.reverse();
        let backwards = world.timeline();
        prop_assert_eq!(outcome(&t), outcome(&backwards));

        let has_device = |event: &VerifiedEvent| {
            t.has_device(&event.content.author, &event.content.device)
        };
        world.events.retain(has_device);
        let without_strangers = world.timeline();
        prop_assert_eq!(&t.members, &without_strangers.members);
        prop_assert_eq!(&t.changes, &without_strangers.changes);
        prop_assert_eq!(&t.invites, &without_strangers.invites);
        prop_assert_eq!(&t.roles, &without_strangers.roles);
        for event in &world.events {
            let (with, without) = (t.verdicts.get(&event.id), without_strangers.verdicts.get(&event.id));
            prop_assert_eq!(with, without);
        }
    }

    #[test]
    fn nobody_takes_the_group_from_its_founder(all_invite: bool, moves in moves(1..6)) {
        let mut world = World::new(all_invite);
        world.act(&moves, &EVERYTHING);
        let t = world.timeline();
        prop_assert_eq!(t.members.get(&user(0)).map(|m| m.role), Some(Role::Admin));
        prop_assert!(t.device_ok(&user(0), &world.people[0].device.id(), u64::MAX));
    }

    /// Whoever has never been an admin decides only about themselves, even if
    /// they know all the links that have ever been used. Those who may invite
    /// also decide about their guests, but not about admins.
    #[test]
    fn a_member_changes_nothing_for_the_others(all_invite: bool, before in moves(None), after in moves(3..5)) {
        let mut world = World::new(all_invite);
        let is_promotion = |step: &Move| step.1 == 1 && (3..5).contains(&step.2);
        let before: Vec<_> = before.into_iter().filter(|step| !is_promotion(step)).collect();
        world.act(&before, &EVERYTHING);
        if !world.close_all_invites() {
            return Ok(());
        }
        let t = world.timeline();
        world.act(&after, &EVERYTHING);
        let after = world.timeline();
        prop_assert_eq!(&t.ranks, &after.ranks);
        prop_assert_eq!(&t.past_ranks, &after.past_ranks);
        prop_assert_eq!(&t.roles, &after.roles);
        let could_invite = |t: &Timeline| {
            let rights = [3, 4].map(|n| t.rights_over_time(&user(n)));
            rights.iter().flatten().any(|(_, rights)| rights.has(Right::Invite))
        };
        if could_invite(&t) || could_invite(&after) {
            return Ok(());
        }
        for n in [0, 1, 2, 5] {
            prop_assert_eq!(t.changes.get(&user(n)), after.changes.get(&user(n)));
            prop_assert_eq!(t.devices.get(&user(n)), after.devices.get(&user(n)));
        }
    }

    /// An admin decides only about those who became admins later, whatever they
    /// say about the time and about what they have seen.
    #[test]
    fn an_admin_changes_nothing_for_the_senior_ones(all_invite: bool, before in moves(None), after in moves(2..3)) {
        let mut world = World::new(all_invite);
        world.act(&before, &EVERYTHING);
        let t = world.timeline();
        let ranks = |user| {
            let past = t.past_ranks.get(&user).into_iter().flatten().map(|(since, _)| since);
            past.chain(t.ranks.get(&user)).min().cloned()
        };
        let Some(rank) = ranks(user(2)) else { return Ok(()) };
        world.act(&after, &EVERYTHING);
        let after = world.timeline();
        for (senior, since) in t.ranks.iter().filter(|(_, since)| **since < rank) {
            prop_assert_eq!(Some(since), after.ranks.get(senior));
            // Before that they may turn out to have been a member for longer.
            let since_then = |t: &Timeline| {
                let changes = t.changes[senior].iter().filter(|(at, _)| at >= since);
                changes.cloned().collect::<Vec<_>>()
            };
            prop_assert_eq!(since_then(&t), since_then(&after));
            prop_assert_eq!(t.devices.get(senior), after.devices.get(senior));
        }
    }

    /// Someone is removed, or the owner of a stolen computer revokes it. Whatever
    /// they write after that, with any device and at any time, changes nothing.
    #[test]
    fn nobody_strikes_back_from_the_past(
        all_invite: bool,
        before in moves(0..6),
        (who, is_theft, has_new_device) in (0usize..6, any::<bool>(), any::<bool>()),
        after in moves(0..1),
    ) {
        let mut world = World::new(all_invite);
        let is_theft = is_theft || who == 0;
        world.act(&before, &Powers { honest: is_theft, ..EVERYTHING });
        let (g, target) = (world.group, user(who));
        let known = world.timeline();
        let (seq, seed) = (world.people[who].seq(), PEOPLE[who].0);
        if is_theft {
            let mut owner = Actor::new(seed, 90);
            let revoke = Body::DeviceRevoke {
                user: target,
                device: world.people[who].device.id(),
                last_valid_seq: seq,
                owner_sig: None,
            };
            world.events.push(owner.add_device(g, 100_000));
            owner.decide(g, &mut world.events, revoke, 100_001);
        } else {
            // Someone who has once been above the founder keeps their own words.
            // See "What cannot be closed" in docs/protocol/group.md.
            if known.past_ranks.contains_key(&user(0)) {
                return Ok(());
            }
            let seen = Seen {
                devices: world.heads(target),
            };
            let remove = Body::MemberRemove { user: target, seen, owner_sig: None };
            world.people[0].decide(g, &mut world.events, remove, 100_000);
        }
        // The founder may have left. Then there is nobody to remove others.
        let decided = world.timeline();
        let last = world.events.last().unwrap().id;
        if decided.verdicts[&last].is_err() {
            return Ok(());
        }
        let count = world.events.len();
        // Nobody else than an admin can close an invite.
        let decider = if is_theft { target } else { user(0) };
        let is_closed = |id: &EventId| decided.cuts.closing(id).is_some();
        if decided.ranks.contains_key(&decider) {
            let device = world.people[who].device.id();
            let theirs = decided.invites.iter().filter(|(_, invite)| {
                invite.author == target && (!is_theft || invite.device == device)
            });
            for (id, _) in theirs {
                prop_assert!(is_closed(id));
            }
        }

        // A thief does not have the key that certifies devices.
        if has_new_device && !is_theft {
            world.people[who] = Actor::new(seed, 80);
            world.events.push(world.people[who].add_device(g, 500));
        }
        let after: Vec<_> = after.into_iter().map(|step| (who, step.1, step.2, step.3, step.4)).collect();
        // An invite that is still open lets in whoever has the link.
        let closed = |link: &Ticket| {
            !decided.invites.contains_key(&link.invite) || is_closed(&link.invite)
        };
        world.act(&after, &Powers { keys: &|_| !is_theft, links: &closed, honest: false });
        let t = world.timeline();
        prop_assert_eq!(&t.members, &decided.members);
        prop_assert_eq!(&t.changes, &decided.changes);
        prop_assert_eq!(&t.roles, &decided.roles);
        for event in &world.events[..count] {
            let (now, then) = (t.verdicts[&event.id], decided.verdicts[&event.id]);
            prop_assert_eq!(now.is_ok(), then.is_ok());
        }
        for event in &world.events[count..] {
            let is_about_devices = event.content.kind.starts_with("device.");
            let is_harmless = is_about_devices && !is_theft;
            prop_assert!(is_harmless || t.verdicts[&event.id].is_err(), "{}", event.content.kind);
        }
    }
}
