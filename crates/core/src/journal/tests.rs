use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

mod dropped_channels;
mod photos;

use super::*;
use aravan_protocol::testkit::{Actor, two_member_group};
use aravan_protocol::{
    Admission, BlobHash, ChannelKind, Cover, EventId, Hlc, Look, PROTOCOL_VERSION, ProtocolVersion,
    Reject, Role, StoryCard, Ticket, VerifiedEvent,
};
use proptest::prelude::*;

const CHANNEL: Option<ChannelId> = Some(ChannelId(EventId([7; 32])));
const NOW: u64 = 1_000_000;

fn message(text: &str) -> Body {
    Body::MessageCreate {
        text: text.into(),
        reply_to: None,
        mentions: vec![],
        attachments: vec![],
    }
}

fn remove(user: UserId, seen: Seen) -> Body {
    Body::MemberRemove {
        user,
        seen,
        owner_sig: None,
    }
}

fn identity(actor: &Actor, group: GroupId) -> Identity {
    Identity::new(&actor.user, actor.device.clone(), group)
}

/// A group and its founder.
fn founded(store: Store) -> (Journal, Identity) {
    let founding = Founding::new(NOW).unwrap();
    let journal = Journal::create(store, &founding, "Друзья").unwrap();
    (journal, founding.keys.identity)
}

fn watcher(group: GroupId) -> Journal {
    let store = Store::open_in_memory().unwrap();
    Journal::empty(store, group, DeviceId([0xEE; 32])).unwrap()
}

fn raws(events: &[VerifiedEvent]) -> Vec<SignedEvent> {
    events.iter().map(|e| e.raw.clone()).collect()
}

fn give(journal: &mut Journal, events: &[VerifiedEvent]) -> Received {
    journal.receive(raws(events), NOW).unwrap()
}

fn ids(events: &[VerifiedEvent]) -> Vec<EventId> {
    events.iter().map(|e| e.id).collect()
}

fn status(journal: &Journal, event: &VerifiedEvent) -> Option<Stored> {
    let found = journal.store().event(&event.id).unwrap();
    found.map(|(_, status)| status)
}

fn statuses(journal: &Journal) -> Vec<(EventId, Stored)> {
    let mut all = vec![];
    let store = journal.store();
    store
        .for_each(|e, status| all.push((e.id, status)))
        .unwrap();
    all
}

/// The journal looks only at the events that a change may concern. The outcome
/// has to be as if it had looked at all of them.
fn assert_judged(journal: &Journal) {
    let check = |event: VerifiedEvent, status| {
        assert_eq!(journal.stored(&event).unwrap(), status, "{event:?}");
    };
    journal.store().for_each(check).unwrap();
}

/// Brings `to` everything that `from` has, the way a session does.
fn sync(from: &Journal, to: &mut Journal) {
    loop {
        let missing = to.have().missing_from(from.have());
        if missing.is_empty() {
            return;
        }
        let before = to.have().clone();
        for ids in from.outgoing(&missing).unwrap().chunks(7) {
            to.receive(from.load(ids).unwrap(), NOW).unwrap();
        }
        assert_ne!(&before, to.have(), "no progress");
    }
}

#[test]
fn new_group_has_a_founder_and_a_channel() {
    let (journal, anya) = founded(Store::open_in_memory().unwrap());
    let members = journal.timeline().members();
    assert_eq!(members[&anya.user()].role, Role::Admin);
    assert!(journal.is_welcome(&anya.device.id()));
    let kinds: Vec<String> = statuses(&journal)
        .iter()
        .map(|(id, _)| journal.store().event(id).unwrap().unwrap().0)
        .map(|e| e.content.kind)
        .collect();
    assert_eq!(kinds, ["group.create", "role.edit", "channel.create"]);
}

/// If the power goes out right after a message is sent, its number must
/// not be used again.
#[test]
fn event_is_on_disk_before_it_is_returned() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.db");
    let (mut journal, anya) = founded(Store::open(&path).unwrap());
    let first = journal.write(&anya, CHANNEL, message("раз"), NOW).unwrap();
    // A second connection sees only what is committed.
    let copy = Store::open(&path).unwrap();
    assert_eq!(copy.event(&first.id).unwrap().unwrap().0, first);
    drop((journal, copy));

    let store = Store::open(&path).unwrap();
    let mut journal = Journal::open(store, anya.device.id(), 0).unwrap().unwrap();
    let second = journal.write(&anya, CHANNEL, message("два"), 0).unwrap();
    assert_eq!(second.content.seq, first.content.seq + 1);
    assert_eq!(second.content.prev, Some(first.id));
    assert!(second.order_key() > first.order_key());
}

#[test]
fn answer_after_a_restart_comes_after_the_question() {
    let (group, anya, mut borya, events) = two_member_group();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.db");
    let own = anya.device.id();
    let mut journal = Journal::empty(Store::open(&path).unwrap(), group, own).unwrap();
    give(&mut journal, &events);
    // The clock of Borya is half a minute ahead.
    let question = borya.emit(group, CHANNEL, message("?"), NOW + 30_000);
    give(&mut journal, std::slice::from_ref(&question));
    drop(journal);
    let store = Store::open(&path).unwrap();
    let mut journal = Journal::open(store, own, NOW).unwrap().unwrap();
    let answer = journal.write(&identity(&anya, group), CHANNEL, message("!"), NOW);
    assert!(answer.unwrap().order_key() > question.order_key());
}

#[test]
fn open_without_a_group_is_none() {
    let store = Store::open_in_memory().unwrap();
    let journal = Journal::open(store, DeviceId([1; 32]), NOW).unwrap();
    assert!(journal.is_none());
}

#[test]
fn write_refuses_what_others_would_reject() {
    let (group, mut anya, borya, mut events) = two_member_group();
    let suspend = Body::MemberSuspend {
        user: borya.user.id(),
        suspended: true,
        seen: borya.seen(),
    };
    events.push(anya.emit(group, None, suspend, 4_000));
    let store = Store::open_in_memory().unwrap();
    let mut journal = Journal::empty(store, group, borya.device.id()).unwrap();
    give(&mut journal, &events);
    let before = statuses(&journal);
    let borya = identity(&borya, group);
    let refused = |r: Result<_, JournalError>| match r {
        Err(JournalError::Rejected(reason)) => reason,
        _ => panic!("not refused"),
    };
    let said = journal.write(&borya, CHANNEL, message("эй"), NOW);
    assert_eq!(refused(said), Reject::Suspended);
    let user = anya.user.id();
    let seen = anya.seen();
    let removed = journal.write(&borya, None, remove(user, seen), NOW);
    assert_eq!(refused(removed), Reject::Suspended);
    assert_eq!(statuses(&journal), before);
    assert_eq!(journal.have(), &journal.store().heads().unwrap());
}

#[test]
fn events_of_a_newcomer_wait_for_their_admission() {
    let (group, mut anya, _, events) = two_member_group();
    let mut vasya = Actor::new(3, 3);
    let user = vasya.user.id();
    let via = Admission::ByAdmin;
    let added = anya.emit(group, None, Body::MemberAdd { user, via }, 4_000);
    let device = vasya.add_device(group, 5_000);
    let said = vasya.emit(group, CHANNEL, message("привет"), 6_000);

    let mut journal = watcher(group);
    give(&mut journal, &events);
    for early in [&said, &device] {
        let received = give(&mut journal, std::slice::from_ref(early));
        assert!(received.new.is_empty() && received.incomplete);
        assert_eq!(status(&journal, early), None);
    }
    let received = give(&mut journal, std::slice::from_ref(&added));
    assert_eq!(ids(&received.new), ids(&[added, device, said.clone()]));
    assert!(received.group_changed);
    assert_eq!(status(&journal, &said), Some(Stored::Accepted));
}

/// The time on an admission is chosen by whoever lets the newcomer in, and a
/// program of theirs that somebody has altered can stamp it with the very
/// last timestamp there is. Our own events have to come after our admission,
/// so from there the clock has nowhere left to go. That is a dead end, and
/// the answer to it is a refusal the window can say out loud -- never the end
/// of the program, which would take the whole window down and do it again at
/// every start, because the time is on the disk by then.
#[test]
fn a_message_is_refused_once_the_clock_has_nowhere_left_to_go() {
    let (group, mut anya, _, events) = two_member_group();
    let mut vasya = Actor::new(3, 3);
    let user = vasya.user.id();
    let via = Admission::ByAdmin;
    let end = Hlc {
        ms: u64::MAX,
        c: u32::MAX,
    };
    let added = anya.emit_at(group, None, Body::MemberAdd { user, via }, end);
    let device = vasya.add_device(group, 5_000);

    let store = Store::open_in_memory().unwrap();
    let mut journal = Journal::empty(store, group, vasya.device.id()).unwrap();
    give(&mut journal, &events);
    give(&mut journal, &[added, device]);
    journal.follow_admission(&user);

    let vasya = identity(&vasya, group);
    // The first one still goes: it only has to come after the admission, and
    // the very last timestamp does that.
    let first = journal.write(&vasya, CHANNEL, message("привет"), NOW);
    assert_eq!(first.unwrap().content.hlc, end);
    // The next one has to come after that, and there is no after.
    let then = journal.write(&vasya, CHANNEL, message("ну что, играем?"), NOW);
    assert!(
        matches!(then, Err(JournalError::NoTimeLeft)),
        "expected a refusal, got {then:?}"
    );
    // And the history is no worse for the try.
    assert_eq!(journal.have(), &journal.store().heads().unwrap());
}

/// Gena lost the race for an invite and is let in later. Their first events are
/// links in the chain of the later ones.
#[test]
fn loser_of_an_invite_race_goes_on_with_the_same_log() {
    let (group, mut anya, _, mut events) = two_member_group();
    let mut gena = Actor::new(4, 4);
    let device = gena.add_device(group, 4_000);
    let early = gena.emit(group, CHANNEL, message("я тут?"), 4_100);
    let (user, via) = (gena.user.id(), Admission::ByAdmin);
    events.push(anya.emit(group, None, Body::MemberAdd { user, via }, 5_000));
    let later = gena.emit(group, CHANNEL, message("я тут"), 6_000);
    let mut journal = watcher(group);
    give(&mut journal, &[device.clone(), early.clone()]);
    assert_eq!(status(&journal, &device), None);
    give(&mut journal, &events);
    assert!(journal.is_welcome(&gena.device.id()));
    give(&mut journal, std::slice::from_ref(&later));
    assert_eq!(status(&journal, &device), Some(Stored::Accepted));
    assert_eq!(status(&journal, &early), Some(Stored::Rejected));
    assert_eq!(status(&journal, &later), Some(Stored::Accepted));
}

/// A member sends an event of a computer that does not exist, with something in
/// it that they have seen in the history.
#[test]
fn events_of_a_made_up_computer_keep_nobody_waiting() {
    let mut anya = Actor::new(1, 1);
    let (group, created) = anya.create_group(1_000);
    let mut borya = Actor::new(2, 2);
    let (user, via) = (borya.user.id(), Admission::ByAdmin);
    let added = anya.emit(group, None, Body::MemberAdd { user, via }, 2_000);
    let mut home = Actor::new(1, 11);
    let revoke = Body::DeviceRevoke {
        user: anya.user.id(),
        device: anya.device.id(),
        last_valid_seq: anya.seq(),
        owner_sig: None,
    };
    let recovery = [
        home.add_device(group, 3_000),
        home.declare(group, revoke, 3_001),
    ];
    let mut journal = watcher(group);
    give(&mut journal, &[created, added]);
    give(&mut journal, &[borya.add_device(group, 2_100)]);
    give(&mut journal, &recovery);

    let mut made_up = Actor {
        user: anya.user.clone(),
        ..Actor::new(99, 99)
    };
    let copied = recovery[1].body().unwrap();
    let fakes = [
        made_up.emit(group, None, copied, 1),
        made_up.emit(
            group,
            None,
            Body::MemberAdd {
                user,
                via: Admission::ByAdmin,
            },
            2,
        ),
    ];
    give(&mut journal, &fakes);
    assert_eq!(journal.waiting(), 2);

    let mut vasya = Actor::new(3, 3);
    let (ticket, invite) = home.invite(group, 4_000, 5);
    let user = vasya.user.id();
    let via = Admission::Invite(ticket.pass(user, borya.device.id()));
    let door = borya.emit(group, None, Body::MemberAdd { user, via }, 4_100);
    let device = vasya.add_device(group, 4_200);
    let hello = vasya.emit(group, CHANNEL, message("привет"), 4_300);
    give(&mut journal, &[invite, door, device, hello.clone()]);
    assert_eq!(status(&journal, &hello), Some(Stored::Accepted));
}

/// Anya removes Borya while he restores himself through someone who has not
/// heard of it. His new device is refused, but his word about the old one
/// has to count for everyone, whatever they hear first.
#[test]
fn revocation_from_a_refused_device_counts_for_everyone() {
    let (group, mut anya, mut borya, mut events) = two_member_group();
    let kept = borya.emit(group, CHANNEL, message("это я"), 4_000);
    let thief = borya.emit(group, CHANNEL, message("а это вор"), 4_500);
    events.extend([kept.clone(), thief.clone()]);
    let user = borya.user.id();
    let seen = borya.seen();
    let removed = anya.emit(group, None, remove(user, seen), 5_000);
    let mut new = Actor::new(2, 5);
    let revoke = Body::DeviceRevoke {
        user,
        device: borya.device.id(),
        last_valid_seq: kept.content.seq,
        owner_sig: None,
    };
    let recovery = [
        new.add_device(group, 5_100),
        new.declare(group, revoke, 5_200),
    ];

    let (mut a, mut b) = (watcher(group), watcher(group));
    give(&mut a, &events);
    give(&mut a, std::slice::from_ref(&removed));
    give(&mut a, &recovery);
    give(&mut b, &events);
    give(&mut b, &recovery);
    give(&mut b, &[removed]);
    assert_eq!(status(&a, &kept), Some(Stored::Accepted));
    assert_eq!(status(&a, &thief), Some(Stored::Rejected));
    assert_eq!(statuses(&a), statuses(&b));
    assert_eq!(a.offer(), b.offer());
}

/// Two members let in two people with one invite. Whoever loses is a
/// stranger again, and nobody spreads what they wrote.
#[test]
fn events_of_the_loser_of_an_invite_race_are_not_offered() {
    let (group, mut anya, mut borya, mut events) = two_member_group();
    let (ticket, created) = anya.invite(group, 3_500, 5);
    events.push(created);
    let join = |admits: &mut Actor, who: &Actor, now| {
        let user = who.user.id();
        let via = Admission::Invite(ticket.pass(user, admits.device.id()));
        admits.emit(group, None, Body::MemberAdd { user, via }, now)
    };
    let (vasya, mut gena) = (Actor::new(3, 3), Actor::new(4, 4));
    let first = join(&mut anya, &vasya, 4_000);
    let second = join(&mut borya, &gena, 4_001);
    let device = gena.add_device(group, 4_100);
    let mut journal = watcher(group);
    give(&mut journal, &events);
    give(&mut journal, &[second, device]);
    let log = (gena.user.id(), gena.device.id());
    assert!(journal.offer().head(&log.0, &log.1).is_some());
    give(&mut journal, &[first]);
    assert!(journal.offer().head(&log.0, &log.1).is_none());
}

#[test]
fn stranger_does_not_enter_the_vector() {
    let (group, _, borya, events) = two_member_group();
    let mut journal = watcher(group);
    give(&mut journal, &events);
    let have = journal.have().clone();
    for i in 0..1_000u32 {
        let mut seed = [0xAA; 32];
        seed[..4].copy_from_slice(&i.to_be_bytes());
        let device = aravan_protocol::DeviceKey::from_seed(seed);
        // Under the name of a real member.
        let user = borya.user.clone();
        let mut stranger = Actor {
            user,
            device,
            ..Actor::new(1, 1)
        };
        let said = stranger.emit(group, CHANNEL, message("спам"), 7_000);
        give(&mut journal, &[said]);
    }
    assert_eq!(journal.have(), &have);
    assert_eq!(statuses(&journal).len(), events.len());
    assert!(journal.waiting() <= MAX_WAITING);
}

#[test]
fn one_device_cannot_fill_the_whole_buffer() {
    let (group, ..) = two_member_group();
    let mut journal = watcher(group);
    let mut noisy = Actor::new(3, 3);
    let noise: Vec<_> = (0..200)
        .map(|_| noisy.emit(group, CHANNEL, message("м"), 7_000))
        .collect();
    give(&mut journal, &noise);
    assert_eq!(journal.waiting(), MAX_WAITING_PER_DEVICE);
}

#[test]
fn late_control_event_changes_old_verdicts() {
    let (group, mut anya, mut borya, events) = two_member_group();
    let body = Body::MemberSuspend {
        user: borya.user.id(),
        suspended: true,
        seen: borya.seen(),
    };
    let suspended = anya.emit(group, None, body, 5_000);
    let said = borya.emit(group, CHANNEL, message("эй"), 6_000);
    let mut journal = watcher(group);
    give(&mut journal, &events);
    give(&mut journal, std::slice::from_ref(&said));
    assert_eq!(status(&journal, &said), Some(Stored::Accepted));
    let received = give(&mut journal, &[suspended]);
    assert!(received.group_changed);
    assert_eq!(status(&journal, &said), Some(Stored::Rejected));
}

#[test]
fn edit_waits_for_its_message() {
    let (group, mut anya, mut borya, events) = two_member_group();
    let said = borya.emit(group, CHANNEL, message("превет"), 4_000);
    let target = said.id;
    let delete = anya.emit(group, CHANNEL, Body::MessageDelete { target }, 5_000);
    let text = "привет".to_string();
    let foreign = anya.emit(group, CHANNEL, Body::MessageEdit { target, text }, 6_000);
    let mut journal = watcher(group);
    give(&mut journal, &events);
    give(&mut journal, &[delete.clone(), foreign.clone()]);
    assert_eq!(status(&journal, &delete), Some(Stored::Waiting));
    assert_eq!(status(&journal, &foreign), Some(Stored::Waiting));
    give(&mut journal, &[said]);
    assert_eq!(status(&journal, &delete), Some(Stored::Accepted));
    assert_eq!(status(&journal, &foreign), Some(Stored::Rejected));
}

#[test]
fn reused_number_is_reported_as_a_fork() {
    let (group, _, mut borya, events) = two_member_group();
    let saved = borya.head;
    let first = borya.emit(group, CHANNEL, message("раз"), 4_000);
    borya.head = saved;
    let second = borya.emit(group, CHANNEL, message("два"), 5_000);
    let mut journal = watcher(group);
    give(&mut journal, &events);
    assert!(
        give(&mut journal, std::slice::from_ref(&first))
            .forks
            .is_empty()
    );
    let received = give(&mut journal, std::slice::from_ref(&second));
    let who = (borya.user.id(), borya.device.id());
    assert_eq!(Vec::from_iter(received.forks), [who]);
    assert_eq!(status(&journal, &first), Some(Stored::Accepted));
    assert_eq!(status(&journal, &second), None);
}

/// The clock of an honest program only goes forward, whatever the computer
/// says. Whoever sends this wants to change the past.
#[test]
fn device_that_goes_back_in_time_is_not_believed() {
    let (group, _, mut borya, events) = two_member_group();
    let mut journal = watcher(group);
    give(&mut journal, &events);
    let now = borya.emit(group, CHANNEL, message("сейчас"), 5_000);
    let before = Hlc { ms: 4_000, c: 0 };
    let before = borya.emit_at(group, CHANNEL, message("раньше"), before);
    let received = give(&mut journal, &[now.clone(), before.clone()]);
    assert!(received.invalid);
    assert_eq!(ids(&received.new), [now.id]);
    assert_eq!(status(&journal, &before), None);
}

/// Anya removes Borya, but he keeps the program running, sets the date back and
/// writes as if it was before that.
#[test]
fn removed_person_does_not_speak_from_the_past() {
    let (group, mut anya, mut borya, events) = two_member_group();
    let kept = borya.emit(group, CHANNEL, message("я тут был"), 4_000);
    let store = Store::open_in_memory().unwrap();
    let mut journal = Journal::empty(store, group, anya.device.id()).unwrap();
    give(&mut journal, &events);
    give(&mut journal, std::slice::from_ref(&kept));
    let user = borya.user.id();
    assert_eq!(journal.seen(&user), borya.seen());
    let seen = journal.seen(&user);
    let removed = anya.emit(group, None, remove(user, seen), 6_000);
    let lie = borya.emit(group, CHANNEL, message("и вот ещё что"), 5_000);
    give(&mut journal, &[removed, lie.clone()]);
    assert_eq!(status(&journal, &kept), Some(Stored::Accepted));
    assert_eq!(status(&journal, &lie), Some(Stored::Rejected));
    assert_judged(&journal);
}

/// More devices than a decision may name. Those that count come first.
#[test]
fn decision_names_the_devices_that_count() {
    let (group, _, borya, events) = two_member_group();
    let mut journal = watcher(group);
    give(&mut journal, &events);
    let head = borya.head.unwrap();
    let user = borya.user.id();
    let strange = (0..MAX_DEVICES as u8).map(|n| ((user, DeviceId([n; 32])), head));
    let own = ((user, borya.device.id()), head);
    journal.have = VersionVector::from_heads(strange.chain([own]));
    let seen = journal.seen(&user).devices;
    assert_eq!(seen.len(), MAX_DEVICES);
    assert_eq!(seen[0], (borya.device.id(), head.seq));
}

/// What the thief has written on a revoked computer does not count again when
/// its owner is removed.
#[test]
fn decision_does_not_reach_behind_a_revocation() {
    let (group, mut anya, mut borya, events) = two_member_group();
    let mut journal = watcher(group);
    give(&mut journal, &events);
    let (user, device) = (borya.user.id(), borya.device.id());
    let last = borya.seq();
    let thief = borya.emit(group, CHANNEL, message("это вор"), 4_000);
    let revoke = Body::DeviceRevoke {
        user,
        device,
        last_valid_seq: last,
        owner_sig: None,
    };
    give(
        &mut journal,
        &[thief, anya.emit(group, None, revoke, 5_000)],
    );
    assert_eq!(journal.last_seq(&user, &device), last + 1);
    assert_eq!(journal.seen(&user).devices, [(device, last)]);
}

/// Those who have come in with the invites of a person stay when that person is
/// removed, and the others lose the way in.
#[test]
fn removal_closes_the_invites_of_the_person() {
    let (group, mut anya, mut borya, mut events) = two_member_group();
    let promote = Body::MemberRole {
        user: borya.user.id(),
        role: Role::Admin,
        seen: borya.seen(),
        owner_sig: None,
    };
    events.push(anya.emit(group, None, promote, 3_500));
    let (used, first) = borya.invite(group, 4_000, 5);
    let (open, second) = borya.invite(group, 4_001, 6);
    let home = anya.device.id();
    let door = |ticket: &Ticket, who: &Actor| {
        let user = who.user.id();
        let via = Admission::Invite(ticket.pass(user, home));
        Body::MemberAdd { user, via }
    };
    let vasya = Actor::new(3, 3);
    let came = anya.emit(group, None, door(&used, &vasya), 5_000);
    let store = Store::open_in_memory().unwrap();
    let mut journal = Journal::empty(store, group, home).unwrap();
    events.extend([first, second, came.clone()]);
    give(&mut journal, &events);

    let me = identity(&anya, group);
    let removal = remove(borya.user.id(), journal.seen(&borya.user.id()));
    let removal = journal.write(&me, None, removal, NOW).unwrap();
    assert_eq!(removal.content.kind, "member.remove");
    let mut said = journal
        .control
        .iter()
        .rev()
        .map(|event| event.body().unwrap());
    said.next();
    let invites = vec![(used.invite, Some(came.id)), (open.invite, None)];
    assert_eq!(said.next(), Some(Body::InviteSeen { invites }));
    assert_eq!(journal.confirm_guests(&me, NOW).unwrap(), []);
    let refused = journal.timeline().check_invite(&open.invite);
    assert_eq!(refused, Err(Reject::InviteRevoked));
    let members: Vec<_> = journal.timeline().members().keys().copied().collect();
    let mut expected = [anya.user.id(), vasya.user.id()];
    expected.sort();
    assert_eq!(members, expected);
}

/// Anya was away while Borya let Vasya in with a link of hers.
#[test]
fn only_an_admin_confirms_guests_and_only_once() {
    let (group, mut anya, mut borya, mut events) = two_member_group();
    let (ticket, created) = anya.invite(group, 3_500, 5);
    let user = Actor::new(3, 3).user.id();
    let via = Admission::Invite(ticket.pass(user, borya.device.id()));
    let door = borya.emit(group, None, Body::MemberAdd { user, via }, 4_000);
    events.extend([created, door.clone()]);
    let invites = vec![(ticket.invite, Some(door.id))];
    for (who, said) in [
        (&borya, vec![]),
        (&anya, vec![Body::InviteSeen { invites }]),
    ] {
        let store = Store::open_in_memory().unwrap();
        let mut journal = Journal::empty(store, group, who.device.id()).unwrap();
        give(&mut journal, &events);
        let me = identity(who, group);
        let written = journal.confirm_guests(&me, NOW).unwrap();
        let written: Vec<_> = written.iter().map(|e| e.body().unwrap()).collect();
        assert_eq!(written, said);
        assert_eq!(journal.confirm_guests(&me, NOW).unwrap(), []);
    }
}

/// The others would believe that Borya had let Vasya in while he still could.
/// His own program knows better.
#[test]
fn nobody_opens_the_door_after_losing_the_right() {
    let (group, mut anya, borya, mut events) = two_member_group();
    let (ticket, created) = anya.invite(group, 3_500, 5);
    events.push(created);
    let (user, vasya) = (borya.user.id(), Actor::new(3, 3).user.id());
    let suspended = Body::MemberSuspend {
        user,
        suspended: true,
        seen: borya.seen(),
    };
    let own_device = Body::DeviceRevoke {
        user,
        device: borya.device.id(),
        last_valid_seq: borya.seq(),
        owner_sig: None,
    };
    let head = anya.head;
    for (change, reason) in [
        (remove(user, borya.seen()), Reject::NotMember),
        (suspended, Reject::Suspended),
        (own_device, Reject::BadDevice),
    ] {
        anya.head = head;
        let store = Store::open_in_memory().unwrap();
        let mut journal = Journal::empty(store, group, borya.device.id()).unwrap();
        give(&mut journal, &events);
        give(&mut journal, &[anya.emit(group, None, change, 4_000)]);
        let via = Admission::Invite(ticket.pass(vasya, borya.device.id()));
        let door = Body::MemberAdd { user: vasya, via };
        let opened = journal.write(&identity(&borya, group), None, door, NOW);
        let refused = matches!(&opened, Err(JournalError::Rejected(r)) if *r == reason);
        assert!(refused, "{reason:?}: {opened:?}");
    }
}

/// The power goes out in the middle of a recovery, or one of the steps is not
/// allowed.
#[test]
fn several_events_are_written_together_or_not_at_all() {
    let (mut journal, anya) = founded(Store::open_in_memory().unwrap());
    let before = (statuses(&journal), journal.have().clone());
    let name = |name: &str| Body::ProfileUpdate {
        name: name.into(),
        avatar: None,
    };
    let stranger = Body::MemberRemove {
        user: UserId([9; 32]),
        seen: Seen::default(),
        owner_sig: None,
    };
    let refused = journal.write_all(&anya, None, None, vec![name("Аня"), stranger], NOW);
    assert!(matches!(
        refused,
        Err(JournalError::Rejected(Reject::NotMember))
    ));
    assert_eq!((statuses(&journal), journal.have().clone()), before);

    let two = vec![name("Аня"), name("Анна")];
    let written = journal.write_all(&anya, None, None, two, NOW).unwrap();
    assert_eq!(written.len(), 2);
    assert_eq!(statuses(&journal).len(), before.0.len() + 2);
}

/// The rules allow it: two admins may leave at the same moment. The program of
/// each of them does not, if it knows that nobody else is left.
#[test]
fn last_admin_does_not_leave() {
    let founding = Founding::new(NOW).unwrap();
    let store = Store::open_in_memory().unwrap();
    let mut journal = Journal::create(store, &founding, "Друзья").unwrap();
    let anya = founding.keys.identity;
    let owner = founding.keys.user.unwrap();
    let leave = remove(anya.user(), Seen::default());
    let left = journal.write_all(&anya, Some(&owner), None, vec![leave], NOW);
    assert!(matches!(left, Err(JournalError::LastAdmin)));
}

#[test]
fn gaps_duplicates_and_garbage() {
    let (group, _, mut borya, events) = two_member_group();
    let mut journal = watcher(group);
    give(&mut journal, &events);
    let again = give(&mut journal, &events);
    assert!(again.new.is_empty() && !again.incomplete && !again.group_changed);

    let _lost = borya.emit(group, CHANNEL, message("раз"), 4_000);
    let after = borya.emit(group, CHANNEL, message("два"), 5_000);
    let gap = give(&mut journal, &[after]);
    assert!(gap.new.is_empty() && gap.incomplete);

    let mut forged = events[1].raw.clone();
    forged.content[40] ^= 1;
    let bad = journal.receive(vec![forged], NOW).unwrap();
    assert!(bad.invalid && bad.new.is_empty());
    let mut elsewhere = Actor::new(2, 2);
    let foreign = elsewhere.emit(GroupId([0; 32]), CHANNEL, message("м"), 4_000);
    assert!(give(&mut journal, &[foreign]).invalid);
}

#[test]
fn removed_and_revoked_devices_are_not_welcome() {
    let (group, mut anya, borya, events) = two_member_group();
    let mut journal = watcher(group);
    give(&mut journal, &events);
    let device = borya.device.id();
    assert!(journal.is_welcome(&device));
    assert!(!journal.is_welcome(&DeviceId([9; 32])));
    let mut other = watcher(group);
    give(&mut other, &events);

    let body = Body::DeviceRevoke {
        user: borya.user.id(),
        device,
        last_valid_seq: 1,
        owner_sig: None,
    };
    let saved = anya.head;
    give(&mut journal, &[anya.emit(group, None, body, 4_000)]);
    assert!(!journal.is_welcome(&device));
    anya.head = saved;
    let user = borya.user.id();
    let seen = borya.seen();
    let removed = anya.emit(group, None, remove(user, seen), 4_000);
    give(&mut other, &[removed]);
    assert!(!other.is_welcome(&device));
}

/// 5 people, 41 events: joins, an invite, roles, a suspension, a revoked
/// device, messages with edits and deletions, a wrong clock.
fn busy_group() -> (GroupId, Vec<VerifiedEvent>) {
    let (group, mut anya, mut borya, mut all) = two_member_group();
    let mut others: Vec<Actor> = (3..6).map(|i| Actor::new(i, i)).collect();
    let (ticket, created) = anya.invite(group, 3_500, 5);
    all.push(created);
    let mut now = 4_000;
    for (i, other) in others.iter_mut().enumerate() {
        let user = other.user.id();
        let via = match i {
            0 => Admission::Invite(ticket.pass(user, borya.device.id())),
            _ => Admission::ByAdmin,
        };
        let admits = if i == 0 { &mut borya } else { &mut anya };
        all.push(admits.emit(group, None, Body::MemberAdd { user, via }, now));
        all.push(other.add_device(group, now + 10));
        now += 100;
    }
    let kind = ChannelKind::Text;
    let name = "игры".to_string();
    all.push(anya.emit(group, None, Body::ChannelCreate { name, kind }, now));
    let mut said: Vec<EventId> = vec![];
    for round in 0..6u64 {
        for (i, other) in others.iter_mut().enumerate() {
            now += 50;
            let wrong_clock = if i == 2 { 40_000 } else { 0 };
            let event = other.emit(group, CHANNEL, message("м"), now + wrong_clock);
            said.push(event.id);
            all.push(event);
        }
        let target = said[(round * 3) as usize];
        let body = match round {
            0 => Body::MessageDelete { target },
            1 => Body::MemberSuspend {
                user: others[1].user.id(),
                suspended: true,
                seen: others[1].seen(),
            },
            2 => Body::MemberRole {
                user: borya.user.id(),
                role: Role::Admin,
                seen: borya.seen(),
                owner_sig: None,
            },
            3 => Body::DeviceRevoke {
                user: others[0].user.id(),
                device: others[0].device.id(),
                last_valid_seq: 4,
                owner_sig: None,
            },
            4 => Body::MemberSuspend {
                user: others[1].user.id(),
                suspended: false,
                seen: others[1].seen(),
            },
            _ => remove(others[2].user.id(), others[2].seen()),
        };
        let channel = matches!(body, Body::MessageDelete { .. })
            .then_some(CHANNEL)
            .flatten();
        all.push(anya.emit(group, channel, body, now));
        let (target, text) = (said[round as usize], "правка".to_string());
        let author = &mut others[round as usize % 3];
        all.push(author.emit(group, CHANNEL, Body::MessageEdit { target, text }, now));
    }
    (group, all)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn journals_converge_in_any_delivery_order(
        order in Just((0..busy_group().1.len()).collect::<Vec<_>>()).prop_shuffle(),
        batch in 1usize..9,
    ) {
        let (group, all) = busy_group();
        prop_assert!(all.len() >= 35);
        let mut expected = watcher(group);
        give(&mut expected, &all);
        prop_assert_eq!(statuses(&expected).len(), all.len());

        let shuffled: Vec<_> = order.iter().map(|&i| all[i].clone()).collect();
        let mut journal = watcher(group);
        for part in shuffled.chunks(batch) {
            give(&mut journal, part);
            give(&mut journal, &part[..1]);
            assert_judged(&journal);
        }
        sync(&expected, &mut journal);
        assert_judged(&journal);
        prop_assert_eq!(journal.have(), expected.have());
        prop_assert_eq!(statuses(&journal), statuses(&expected));
        prop_assert_eq!(journal.timeline().members(), expected.timeline().members());

        // The same after a restart.
        let own = DeviceId([0xEE; 32]);
        let Journal { store, .. } = journal;
        let journal = Journal::open(store, own, NOW).unwrap().unwrap();
        prop_assert_eq!(journal.have(), expected.have());
        prop_assert_eq!(journal.timeline().members(), expected.timeline().members());
    }
}

/// A newcomer understands everything on the first pass, because the events
/// come in the order of the protocol and not device by device.
#[test]
fn newcomer_gets_the_history_in_one_pass() {
    let (group, all) = busy_group();
    let mut full = watcher(group);
    give(&mut full, &all);
    let mut newcomer = watcher(group);
    let missing = newcomer.have().missing_from(full.have());
    for ids in full.outgoing(&missing).unwrap().chunks(5) {
        let received = newcomer.receive(full.load(ids).unwrap(), NOW).unwrap();
        assert!(!received.incomplete);
    }
    assert_eq!(newcomer.have(), full.have());
    assert_eq!(statuses(&newcomer), statuses(&full));
}

/// Anya and Borya have said so many things to each other. Anya has read
/// everything except one message in a channel she never opens. There is a photo
/// of hers in the album.
fn long_talk(count: u64) -> (GroupId, Actor, Journal) {
    let (group, mut anya, mut borya, mut all) = two_member_group();
    let mut channels = vec![];
    for name in ["общий", "музыка"] {
        let (name, kind) = (name.into(), ChannelKind::Text);
        let created = anya.emit(group, None, Body::ChannelCreate { name, kind }, 4_000);
        channels.push(ChannelId(created.id));
        all.push(created);
    }
    for actor in [&mut anya, &mut borya] {
        let (name, avatar) = ("друг".into(), None);
        all.push(actor.emit(group, None, Body::ProfileUpdate { name, avatar }, 4_100));
    }
    all.push(borya.emit(group, Some(channels[1]), message("♪"), 4_200));
    let (name, kind) = ("Истории".into(), ChannelKind::Stories);
    let album = anya.emit(group, None, Body::ChannelCreate { name, kind }, 4_300);
    let place = Some(ChannelId(album.id));
    let story = Body::StoryCreate(Default::default());
    all.extend([
        album,
        anya.emit(group, place, story, 4_400),
        anya.emit(group, place, photos::photo("море.jpg"), 4_500),
    ]);
    for i in 0..count {
        let actor = if i % 2 == 0 { &mut anya } else { &mut borya };
        all.push(actor.emit(group, Some(channels[0]), message("м"), 5_000 + i));
    }
    let mut journal = watcher(group);
    give(&mut journal, &all);
    journal.mark_read(&channels[0]).unwrap();
    assert_eq!(journal.channels().unwrap().len(), 2);
    (group, anya, journal)
}

/// How many steps the database takes while `f` runs.
fn cost<T>(mut store: Store, f: impl FnOnce(Store) -> T) -> (u64, T) {
    let steps = Arc::new(AtomicU64::new(0));
    let count = steps.clone();
    let step = move || {
        count.fetch_add(1, Ordering::Relaxed);
        false
    };
    store.db.progress_handler(1, Some(step)).unwrap();
    let result = f(store);
    (steps.load(Ordering::Relaxed), result)
}

fn assert_does_not_grow(what: &str, cost_with: impl Fn(u64) -> u64) {
    let (few, many) = (cost_with(50), cost_with(1_000));
    assert!(many <= few * 2, "{what}: {few} steps, then {many}");
}

/// The window asks for these after every message, and friends will talk for
/// years.
#[test]
fn long_history_does_not_slow_the_screen_down() {
    type Ask = fn(&Journal, &UserId);
    let asks: [(&str, Ask); 7] = [
        ("name", |journal, _| drop(journal.group_name().unwrap())),
        ("channels", |journal, _| drop(journal.channels().unwrap())),
        ("people", |journal, _| drop(journal.people().unwrap())),
        ("messages", |journal, _| {
            let channel = journal.channels().unwrap()[0].id;
            assert_eq!(journal.messages(&channel, None, 20).unwrap().len(), 20);
        }),
        ("unread", |journal, me| {
            assert_eq!(journal.unread(me).unwrap().len(), 1);
        }),
        ("album", |journal, me| {
            assert_eq!(journal.album(me).unwrap().unwrap().photos.len(), 1);
        }),
        ("mark read", |journal, _| {
            let channel = journal.channels().unwrap()[0].id;
            journal.mark_read(&channel).unwrap();
        }),
    ];
    for (what, ask) in asks {
        assert_does_not_grow(what, |count| {
            let (_, anya, journal) = long_talk(count);
            let Journal { store, .. } = journal;
            let own = DeviceId([0xEE; 32]);
            let (opening, _) = cost(store, |store| {
                let journal = Journal::open(store, own, NOW).unwrap().unwrap();
                ask(&journal, &anya.user.id());
            });
            opening
        });
    }
}

#[test]
fn long_history_does_not_slow_down_who_comes_in() {
    assert_does_not_grow("a new member", |count| {
        let (group, mut anya, mut journal) = long_talk(count);
        let (user, via) = (Actor::new(3, 3).user.id(), Admission::ByAdmin);
        let added = anya.emit(group, None, Body::MemberAdd { user, via }, 9_000);
        let empty = Store::open_in_memory().unwrap();
        let store = std::mem::replace(&mut journal.store, empty);
        let (steps, _) = cost(store, |store| {
            journal.store = store;
            assert!(give(&mut journal, &[added]).group_changed);
        });
        steps
    });
}

/// The old program has kept an event that it did not understand, and the new
/// one does.
#[test]
fn update_of_the_program_judges_the_history_again() {
    let (group, _, mut borya, events) = two_member_group();
    let said = borya.emit(group, CHANNEL, message("привет"), 4_000);
    let mut journal = watcher(group);
    give(&mut journal, &events);
    give(&mut journal, std::slice::from_ref(&said));
    let Journal { mut store, .. } = journal;
    store.set_statuses(&[(said.id, Stored::Hidden)]).unwrap();
    let old = ProtocolVersion { major: 0, minor: 9 };
    store.set_judged_by(old).unwrap();

    let own = DeviceId([0xEE; 32]);
    let journal = Journal::open(store, own, NOW).unwrap().unwrap();
    assert_eq!(status(&journal, &said), Some(Stored::Accepted));
    let judged_by = journal.store().judged_by().unwrap();
    assert_eq!(judged_by, Some(PROTOCOL_VERSION));
}

/// A program that speaks 3.0 does not know what a look is.
#[test]
fn looks_kept_by_an_older_program_are_seen() {
    let (group, _, mut borya, events) = two_member_group();
    let look = Look {
        frame: 3,
        ..Look::default()
    };
    let worn = borya.emit(group, None, Body::ProfileLook(look.clone()), 4_000);
    let mut journal = watcher(group);
    give(&mut journal, &events);
    give(&mut journal, std::slice::from_ref(&worn));
    let Journal { mut store, .. } = journal;
    store.set_statuses(&[(worn.id, Stored::Hidden)]).unwrap();
    let old = ProtocolVersion { major: 3, minor: 0 };
    store.set_judged_by(old).unwrap();

    let own = DeviceId([0xEE; 32]);
    let journal = Journal::open(store, own, NOW).unwrap().unwrap();
    let people = journal.people().unwrap();
    let borya = people.iter().find(|person| person.user == borya.user.id());
    assert_eq!(borya.unwrap().look, Some(look));
}

/// 0.2.0 speaks 4.0 and only keeps the covers that friends choose.
#[test]
fn covers_kept_by_an_older_program_are_seen() {
    let (group, mut anya, _, events) = two_member_group();
    let made = Body::ChannelCreate {
        name: "Истории".into(),
        kind: ChannelKind::Stories,
    };
    let made = anya.emit(group, None, made, 4_000);
    let channel = Some(ChannelId(made.id));
    let story = Body::StoryCreate(StoryCard::default());
    let story = anya.emit(group, channel, story, 4_001);
    let cover = Some(Cover {
        picture: BlobHash([7; 32]),
        photo: None,
    });
    let chosen = Body::StoryCover {
        target: story.id,
        cover,
    };
    let chosen = anya.emit(group, channel, chosen, 4_002);
    let mut journal = watcher(group);
    give(&mut journal, &events);
    give(&mut journal, &[made, story, chosen.clone()]);
    let Journal { mut store, .. } = journal;
    store.set_statuses(&[(chosen.id, Stored::Hidden)]).unwrap();
    let old = ProtocolVersion { major: 4, minor: 0 };
    store.set_judged_by(old).unwrap();

    let own = DeviceId([0xEE; 32]);
    let journal = Journal::open(store, own, NOW).unwrap().unwrap();
    let album = journal.album(&anya.user.id()).unwrap().unwrap();
    assert_eq!(album.stories[0].cover, cover);
}

fn edit(target: &VerifiedEvent, text: &str) -> Body {
    Body::MessageEdit {
        target: target.id,
        text: text.into(),
    }
}

fn delete(target: &VerifiedEvent) -> Body {
    Body::MessageDelete { target: target.id }
}

fn has_text(journal: &Journal, event: &VerifiedEvent) -> bool {
    let (event, _) = journal.store().event(&event.id).unwrap().unwrap();
    event.raw.body.is_some()
}

fn is_in_files(dir: &std::path::Path, text: &str) -> bool {
    let files = std::fs::read_dir(dir).unwrap();
    let mut paths = files.map(|file| file.unwrap().path());
    paths.any(|path| {
        // There are only page numbers in it, and SQLite keeps it locked.
        if path.extension().is_some_and(|name| name == "db-shm") {
            return false;
        }
        let bytes = std::fs::read(path).unwrap();
        bytes
            .windows(text.len())
            .any(|part| part == text.as_bytes())
    })
}

/// Looks for the text in the files themselves, as a curious person would.
#[test]
fn deleted_text_is_not_in_the_files() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("history.db")).unwrap();
    let (mut journal, anya) = founded(store);
    let mut write = |body| journal.write(&anya, CHANNEL, body, NOW).unwrap();
    let is_in_files = |text: &str| is_in_files(dir.path(), text);
    // One is short and lies among others, one takes many pages.
    let long = "длинная тайна ".repeat(300);
    let secrets = ["пароль от сейфа", &long, "другой пароль"];
    let mut said = vec![];
    for (i, secret) in (0..).zip(secrets) {
        for n in 0..50 {
            write(message(&format!("сосед {}", i * 50 + n)));
        }
        said.push(write(match i {
            2 => edit(&said[0], secret),
            _ => message(secret),
        }));
    }
    // A long text lies in pieces, so look only for its beginning. The single
    // words are what the search keeps.
    let secrets = [
        "пароль от сейфа",
        "длинная тайна",
        "другой пароль",
        "сейфа",
        "длинная",
        "другой",
    ];
    for secret in secrets {
        assert!(is_in_files(secret));
    }
    write(delete(&said[0]));
    write(delete(&said[1]));
    for secret in secrets {
        assert!(!is_in_files(secret), "{secret}");
    }
    assert!(is_in_files("сосед 49") && is_in_files("сосед"));
}

#[test]
fn text_is_erased_whatever_comes_first() {
    let (group, mut anya, mut borya, events) = two_member_group();
    let said = borya.emit(group, CHANNEL, message("раз"), 4_000);
    let edited = borya.emit(group, CHANNEL, edit(&said, "два"), 5_000);
    let deleted = anya.emit(group, CHANNEL, delete(&said), 6_000);
    let kept = anya.emit(group, CHANNEL, message("три"), 7_000);
    let logs = [
        vec![said.clone(), edited.clone()],
        vec![deleted, kept.clone()],
    ];
    let mut two = logs.clone();
    two.reverse();
    for order in [logs, two] {
        for at_once in [true, false] {
            let mut journal = watcher(group);
            give(&mut journal, &events);
            let received: Vec<_> = if at_once {
                vec![give(&mut journal, &order.concat())]
            } else {
                order
                    .concat()
                    .iter()
                    .map(|e| give(&mut journal, std::slice::from_ref(e)))
                    .collect()
            };
            assert!(!has_text(&journal, &said) && !has_text(&journal, &edited));
            assert!(has_text(&journal, &kept));
            assert_eq!(status(&journal, &edited), Some(Stored::Accepted));
            // The text must not go further from here.
            let last = received.last().unwrap();
            let passed_on = last
                .new
                .iter()
                .filter(|e| e.id == said.id || e.id == edited.id);
            assert!(passed_on.into_iter().all(|e| e.raw.body.is_none()));
            assert_judged(&journal);
        }
    }
}

#[test]
fn only_a_deletion_that_counts_erases() {
    let (group, mut anya, mut borya, events) = two_member_group();
    let mut journal = watcher(group);
    give(&mut journal, &events);
    let said = anya.emit(group, CHANNEL, message("привет"), 4_000);
    let deleted = borya.emit(group, CHANNEL, delete(&said), 6_000);
    give(&mut journal, &[said.clone(), deleted.clone()]);
    assert_eq!(status(&journal, &deleted), Some(Stored::Rejected));
    assert!(has_text(&journal, &said));
    // Borya was an admin at that time, but the news came late.
    let user = borya.user.id();
    let promoted = anya.emit(
        group,
        None,
        Body::MemberRole {
            user,
            role: Role::Admin,
            seen: borya.seen(),
            owner_sig: None,
        },
        5_000,
    );
    give(&mut journal, &[promoted]);
    assert_eq!(status(&journal, &deleted), Some(Stored::Accepted));
    assert!(!has_text(&journal, &said));
}

#[test]
fn search_follows_what_an_edit_is_worth() {
    let (group, mut anya, mut borya, events) = two_member_group();
    let mut journal = watcher(group);
    give(&mut journal, &events);
    let (name, kind) = ("общий".into(), ChannelKind::Text);
    let created = anya.emit(group, None, Body::ChannelCreate { name, kind }, 3_500);
    let channel = Some(ChannelId(created.id));
    let said = borya.emit(group, channel, message("первое"), 4_000);
    let edited = borya.emit(group, channel, edit(&said, "второе"), 6_000);
    give(&mut journal, &[created, said, edited]);
    let count =
        |journal: &Journal, words: &str| journal.search(words, None, None, 10).unwrap().len();
    assert_eq!(
        (count(&journal, "первое"), count(&journal, "второе")),
        (0, 1)
    );
    // The news that nobody listens to Borya any more has come late.
    let user = borya.user.id();
    let suspended = true;
    let seen = borya.seen();
    let body = Body::MemberSuspend {
        user,
        suspended,
        seen,
    };
    let late = anya.emit(group, None, body, 5_000);
    give(&mut journal, &[late]);
    assert_eq!(
        (count(&journal, "первое"), count(&journal, "второе")),
        (1, 0)
    );
}

#[test]
fn edit_of_a_deleted_message_is_erased_before_it_is_sent() {
    let (mut journal, anya) = founded(Store::open_in_memory().unwrap());
    let mut write = |body| journal.write(&anya, CHANNEL, body, NOW).unwrap();
    let said = write(message("раз"));
    write(delete(&said));
    let edited = write(edit(&said, "два"));
    assert_eq!(edited.raw.body, None);
}

/// Whoever comes later gets the log without a hole, but not the text.
#[test]
fn newcomer_does_not_get_a_deleted_text() {
    let (group, _, mut borya, mut events) = two_member_group();
    let said = borya.emit(group, CHANNEL, message("раз"), 4_000);
    events.extend([
        said.clone(),
        borya.emit(group, CHANNEL, delete(&said), 5_000),
    ]);
    events.push(borya.emit(group, CHANNEL, message("два"), 6_000));
    let (mut old, mut new) = (watcher(group), watcher(group));
    give(&mut old, &events);
    sync(&old, &mut new);
    assert_eq!(statuses(&new), statuses(&old));
    assert_eq!(new.have(), old.have());
    assert!(!has_text(&new, &said));
}

#[test]
fn text_that_cannot_be_read_counts_as_erased() {
    let (group, _, mut borya, mut events) = two_member_group();
    let good = borya.emit(group, CHANNEL, message("?"), 5_000);
    let broken = borya.alter(&good, |_, body| body.truncate(18));
    events.push(broken.clone());
    let mut journal = watcher(group);
    give(&mut journal, &events);
    assert_eq!(status(&journal, &broken), Some(Stored::Accepted));
    let shown = journal.shown(&broken).unwrap().unwrap();
    assert_eq!(shown.text, None);
}
