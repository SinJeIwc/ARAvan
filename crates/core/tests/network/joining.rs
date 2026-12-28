//! Getting into the group.

use super::*;

/// Someone who is not in the group yet.
fn stranger(group: GroupId) -> Identity {
    Keys::of_newcomer(group).unwrap().identity
}

/// Says "I am a member" without having the key of the person.
pub fn by_certificate() -> How {
    How::Recovery(UserKey::from_seed([0x77; 32]))
}

/// A device that knows the group only from a link.
pub async fn newcomer(identity: Identity, config: NetConfig) -> Node {
    let store = Store::open_in_memory().unwrap();
    let journal = Journal::empty(store, identity.group(), identity.device.id()).unwrap();
    start(identity, journal, config).await
}

fn invite(admin: &mut Member, secret: u8, expires_ms: u64) -> Ticket {
    let key = invite_key(&[secret; 32]);
    let body = Body::InviteCreate { key, expires_ms };
    let created = admin.journal.write(&admin.identity, None, body, now_ms());
    let group = admin.identity.group();
    Ticket::new(group, created.unwrap().id, [secret; 32], vec![]).unwrap()
}

fn good_invite(admin: &mut Member, secret: u8) -> Ticket {
    invite(admin, secret, now_ms() + INVITE_TTL_MS)
}

/// Everyone in the group has heard about it.
pub fn known_invite(members: &mut [Member], secret: u8) -> Ticket {
    let (admin, others) = members.split_at_mut(1);
    let ticket = good_invite(&mut admin[0], secret);
    for other in others {
        copy(&admin[0].journal, &mut other.journal);
    }
    ticket
}

async fn members_of(node: &Node) -> Vec<UserId> {
    let read = |journal: &mut Journal| journal.timeline().members().keys().copied().collect();
    node.journal(read).await.unwrap()
}

/// Asks to be let in by these devices, in this order.
pub async fn join(node: &Node, through: &[&Node], how: How) -> Result<(), JoinError> {
    for peer in through {
        node.add_addr(peer.addr());
    }
    let peers: Vec<_> = through.iter().map(|peer| peer.device()).collect();
    node.join(&peers, how, Some("Вася")).await
}

#[tokio::test(flavor = "multi_thread")]
async fn newcomer_joins_by_link_and_sees_history() {
    let mut anya = group_of(1).pop().unwrap();
    let Member {
        identity, journal, ..
    } = &mut anya;
    for n in 0..50 {
        let text = format!("до Васи {n}");
        journal
            .write(identity, CHANNEL, message(&text), now_ms())
            .unwrap();
    }
    let ticket = good_invite(&mut anya, 5);
    let group = anya.journal.group();
    let anya = anya.start().await;
    let vasya = stranger(group);
    let user = vasya.user();
    let vasya = newcomer(vasya, config()).await;
    join(&vasya, &[&anya], How::Invite(ticket)).await.unwrap();

    let read = |journal: &mut Journal| {
        let channel = CHANNEL.unwrap();
        journal.messages(&channel, None, 100).unwrap().len()
    };
    assert_eq!(vasya.journal(read).await.unwrap(), 50);
    let sent = vasya.write(CHANNEL, message("я тут")).await.unwrap();
    become_equal(&anya, &vasya).await;
    assert!(history(&anya).await.contains(&(sent.id, Stored::Accepted)));
    let people = anya.journal(|j| j.people().unwrap()).await.unwrap();
    let found = people.iter().find(|p| p.user == user).unwrap();
    assert_eq!(found.name, "Вася");
    // Now an ordinary member: the next connection needs no invite.
    let device = vasya.device();
    assert!(anya.journal(move |j| j.is_welcome(&device)).await.unwrap());
}

#[tokio::test(flavor = "multi_thread")]
async fn member_admits_while_the_admin_is_offline() {
    let mut members = group_of(2);
    let ticket = known_invite(&mut members, 5);
    let group = members[0].journal.group();
    let offline = DeviceId([0x42; 32]);
    let borya = members.pop().unwrap().start().await;
    let vasya = stranger(group);
    let user = vasya.user();
    let vasya = newcomer(vasya, config()).await;
    vasya.add_addr(borya.addr());
    // The first device in the link does not answer.
    let peers = [offline, borya.device()];
    vasya
        .join(&peers, How::Invite(ticket), Some("Вася"))
        .await
        .unwrap();
    assert!(members_of(&borya).await.contains(&user));
}

/// Whom the programs of admins have seen come in, in the order of the history.
pub async fn confirmed(node: &Node) -> Vec<EventId> {
    let read = |journal: &mut Journal| {
        let mut doors = vec![];
        let look = |event: VerifiedEvent, status| match event.body() {
            Ok(Body::InviteSeen { invites }) if status == Stored::Accepted => {
                doors.extend(invites.into_iter().filter_map(|(_, door)| door));
            }
            _ => {}
        };
        journal.store().for_each(look).unwrap();
        doors
    };
    node.journal(read).await.unwrap()
}

/// Borya lets Vasya in while Anya, the admin, is offline. As soon as her program
/// hears of it, nobody can say that it was someone else.
#[tokio::test(flavor = "multi_thread")]
async fn program_of_an_admin_confirms_the_guest() {
    let mut members = group_of(2);
    let first = known_invite(&mut members, 5);
    let second = known_invite(&mut members, 6);
    let group = members[0].journal.group();
    let borya = members.pop().unwrap().start().await;
    let vasya = newcomer(stranger(group), config()).await;
    join(&vasya, &[&borya], How::Invite(first)).await.unwrap();
    assert_eq!(confirmed(&borya).await, []);

    let anya = members.pop().unwrap().start().await;
    anya.dial(borya.addr()).await.unwrap();
    eventually("the word of Anya", || async {
        confirmed(&borya).await.len() == 1
    })
    .await;
    // This time she hears of it at once.
    let gena = newcomer(stranger(group), config()).await;
    join(&gena, &[&borya], How::Invite(second)).await.unwrap();
    for node in [&borya, &anya, &gena] {
        eventually("the second word", || async {
            confirmed(node).await.len() == 2
        })
        .await;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(confirmed(&anya).await.len(), 2);
}

/// The program was closed right after it had let someone in.
#[tokio::test(flavor = "multi_thread")]
async fn guest_is_confirmed_at_the_next_start() {
    let mut members = group_of(2);
    let ticket = known_invite(&mut members, 5);
    let borya = members.pop().unwrap();
    let mut anya = members.pop().unwrap();
    let user = stranger(borya.journal.group()).user();
    let via = Admission::Invite(ticket.pass(user, borya.identity.device.id()));
    let mut journal = borya.journal;
    let door = Body::MemberAdd { user, via };
    let door = journal
        .write(&borya.identity, None, door, now_ms())
        .unwrap();
    copy(&journal, &mut anya.journal);
    let anya = anya.start().await;
    assert_eq!(confirmed(&anya).await, [door.id]);
}

#[tokio::test(flavor = "multi_thread")]
async fn newcomer_waits_for_someone_who_has_just_come_online() {
    let mut anya = group_of(1).pop().unwrap();
    let ticket = good_invite(&mut anya, 5);
    let group = anya.journal.group();
    let anya = anya.start().await;
    let vasya = newcomer(stranger(group), config()).await;
    let peers = [anya.device()];
    let join = vasya.join(&peers, How::Invite(ticket), Some("Вася"));
    let come_online = async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        vasya.add_addr(anya.addr());
    };
    let (joined, ()) = tokio::join!(join, come_online);
    joined.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn newcomer_learns_that_nobody_answers() {
    let mut anya = group_of(1).pop().unwrap();
    let ticket = good_invite(&mut anya, 5);
    let patience = Duration::from_millis(500);
    let hasty = NetConfig {
        patience,
        ..config()
    };
    let vasya = newcomer(stranger(anya.journal.group()), hasty).await;
    let peers = [anya.identity.device.id()];
    let join = vasya.join(&peers, How::Invite(ticket), Some("Вася"));
    let end = tokio::time::timeout(patience * 10, join).await.unwrap();
    assert!(matches!(end, Err(JoinError::Unreachable)), "{end:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn used_and_expired_links_are_refused_with_a_reason() {
    let mut anya = group_of(1).pop().unwrap();
    let group = anya.journal.group();
    let ticket = good_invite(&mut anya, 5);
    let expired = invite(&mut anya, 6, now_ms() - 1);
    let mut forged = good_invite(&mut anya, 7);
    forged.secret = [8; 32];
    let anya = anya.start().await;
    let first = newcomer(stranger(group), config()).await;
    join(&first, &[&anya], How::Invite(ticket.clone()))
        .await
        .unwrap();
    for (ticket, reason) in [
        (ticket, JoinRefusal::InviteUsed),
        (expired, JoinRefusal::InviteExpired),
        (forged, JoinRefusal::BadInvite),
    ] {
        let late = newcomer(stranger(group), config()).await;
        let end = join(&late, &[&anya], How::Invite(ticket)).await;
        assert!(
            matches!(&end, Err(JoinError::Refused(r)) if *r == reason),
            "{end:?}"
        );
        assert!(history(&late).await.is_empty());
    }
    assert_eq!(members_of(&anya).await.len(), 2);
}

/// Anya has made the link while Borya was offline. The program goes on asking
/// until it finds somebody who has heard of it.
#[tokio::test(flavor = "multi_thread")]
async fn newcomer_looks_for_someone_who_knows_the_invite() {
    let mut members = group_of(2);
    let group = members[0].journal.group();
    let ticket = good_invite(&mut members[0], 5);
    let borya = members.pop().unwrap().start().await;
    let anya = members.pop().unwrap().start().await;
    let hasty = NetConfig {
        patience: Duration::from_secs(1),
        ..config()
    };
    let gena = newcomer(stranger(group), hasty).await;
    let end = join(&gena, &[&borya], How::Invite(ticket.clone())).await;
    let unknown = matches!(end, Err(JoinError::Refused(JoinRefusal::UnknownInvite)));
    assert!(unknown, "{end:?}");

    let vasya = newcomer(stranger(group), config()).await;
    join(&vasya, &[&borya, &anya], How::Invite(ticket.clone()))
        .await
        .unwrap();
    // The reason of the one who knows more is the one to tell.
    let end = join(&gena, &[&borya, &anya], How::Invite(ticket)).await;
    let used = matches!(end, Err(JoinError::Refused(JoinRefusal::InviteUsed)));
    assert!(used, "{end:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn invite_works_as_soon_as_the_news_about_it_comes() {
    let mut members = group_of(2);
    let group = members[0].journal.group();
    let ticket = good_invite(&mut members[0], 5);
    let borya = members.pop().unwrap().start().await;
    let anya = members.pop().unwrap().start().await;
    let vasya = newcomer(stranger(group), config()).await;
    let through = [&borya];
    let join = join(&vasya, &through, How::Invite(ticket));
    let news = async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        anya.dial(borya.addr()).await.unwrap();
    };
    let (joined, ()) = tokio::join!(join, news);
    joined.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn loser_of_an_invite_race_can_use_the_next_link() {
    let mut members = group_of(2);
    let group = members[0].journal.group();
    let shared = known_invite(&mut members, 5);
    let next = known_invite(&mut members, 6);
    let borya = members.pop().unwrap().start().await;
    let anya = members.pop().unwrap().start().await;
    // Anya and Borya are not connected, so both let someone in.
    let (vasya, gena) = (stranger(group), stranger(group));
    let people = [vasya.user(), gena.user()];
    let vasya = newcomer(vasya, config()).await;
    let gena = newcomer(gena, config()).await;
    join(&vasya, &[&anya], How::Invite(shared.clone()))
        .await
        .unwrap();
    join(&gena, &[&borya], How::Invite(shared)).await.unwrap();
    anya.dial(borya.addr()).await.unwrap();
    // Borya also keeps what the loser wrote, so only the outcome is the same.
    eventually("the same members", || async {
        let (a, b) = (members_of(&anya).await, members_of(&borya).await);
        a == b && a.len() == 3
    })
    .await;
    let left = members_of(&anya).await;
    let losers: Vec<_> = people.iter().filter(|p| !left.contains(p)).collect();
    assert_eq!(losers.len(), 1);
    let loser = if *losers[0] == people[0] {
        &vasya
    } else {
        &gena
    };
    // Nobody talks to the loser any more, so they hear about it only as a refusal.
    let end = loser.dial(borya.addr()).await;
    assert!(matches!(end, Err(SessionEnd::NotWelcome)), "{end:?}");
    join(loser, &[&anya], How::Invite(next)).await.unwrap();
    let sent = loser.write(CHANNEL, message("ура")).await.unwrap();
    eventually("the message", || async {
        history(&borya).await.contains(&(sent.id, Stored::Accepted))
    })
    .await;
}

static CLOCK_ERROR_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(7 * 60_000);

/// The clock of the newcomer is 7 minutes slow, then it is corrected.
#[tokio::test(flavor = "multi_thread")]
async fn newcomer_with_wrong_clock_is_told_so() {
    use std::sync::atomic::Ordering::SeqCst;
    let mut anya = group_of(1).pop().unwrap();
    let ticket = good_invite(&mut anya, 5);
    let group = anya.journal.group();
    let anya = anya.start().await;
    let vasya = stranger(group);
    let device = vasya.device.id();
    let slow = NetConfig {
        now_ms: || now_ms() - CLOCK_ERROR_MS.load(SeqCst),
        ..config()
    };
    let vasya = newcomer(vasya, slow).await;
    let end = join(&vasya, &[&anya], How::Invite(ticket.clone())).await;
    let Err(JoinError::WrongClock { ahead_ms }) = end else {
        panic!("{end:?}");
    };
    assert!((-425_000..=-419_000).contains(&ahead_ms), "{ahead_ms}");
    let own = move |j: &mut Journal| j.store().last_own(&device).unwrap().is_some();
    assert!(
        !vasya.journal(own).await.unwrap(),
        "wrote with a wrong clock"
    );

    CLOCK_ERROR_MS.store(0, SeqCst);
    join(&vasya, &[&anya], How::Invite(ticket)).await.unwrap();
    become_equal(&anya, &vasya).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn recovery_by_phrase_revokes_the_old_device() {
    let mut members = group_of(2);
    let group = members[0].journal.group();
    let Member {
        person,
        identity: lost,
        ..
    } = members.pop().unwrap();
    let anya = members.pop().unwrap().start().await;
    let found = Keys::of_member(&person, group).unwrap().identity;
    let new_device = found.device.id();
    let borya = newcomer(found, config()).await;
    join(&borya, &[&anya], How::Recovery(person)).await.unwrap();
    become_equal(&anya, &borya).await;
    let old_device = lost.device.id();
    let check = move |j: &mut Journal| (j.is_welcome(&new_device), j.is_welcome(&old_device));
    assert_eq!(anya.journal(check).await.unwrap(), (true, false));
    assert_eq!(members_of(&anya).await.len(), 2);

    // Whoever has the old device cannot come back with it, even as a new one.
    let thief = newcomer(lost, config()).await;
    let end = join(&thief, &[&anya], by_certificate()).await;
    let refused = matches!(end, Err(JoinError::Refused(JoinRefusal::BadCertificate)));
    assert!(refused, "{end:?}");
    assert!(history(&thief).await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn device_link_does_not_admit_a_stranger() {
    let anya = group_of(1).pop().unwrap();
    let group = anya.journal.group();
    let anya = anya.start().await;
    let nobody = newcomer(stranger(group), config()).await;
    let end = join(&nobody, &[&anya], by_certificate()).await;
    let refused = matches!(end, Err(JoinError::Refused(JoinRefusal::NotMember)));
    assert!(refused, "{end:?}");
    let elsewhere = newcomer(stranger(GroupId([1; 32])), config()).await;
    let end = join(&elsewhere, &[&anya], by_certificate()).await;
    let refused = matches!(end, Err(JoinError::Refused(JoinRefusal::WrongGroup)));
    assert!(refused, "{end:?}");
    assert!(anya.connected().is_empty());
}

/// The certificate is right, but it was made for another device.
#[tokio::test(flavor = "multi_thread")]
async fn stolen_certificate_does_not_help() {
    let mut members = group_of(2);
    let group = members[0].journal.group();
    let borya = members.pop().unwrap().identity;
    let anya = members.pop().unwrap().start().await;
    let thief = stranger(group);
    let connection = raw_connection_to(&anya, &thief, JOIN_ALPN).await;
    let request = JoinRequest::Device {
        version: PROTOCOL_VERSION,
        now_ms: now_ms(),
        cert: borya.cert,
    };
    let (mut send, mut recv) = connection.open_bi().await.unwrap();
    let bytes = request.encode();
    send.write_all(&(bytes.len() as u32).to_le_bytes())
        .await
        .unwrap();
    send.write_all(&bytes).await.unwrap();
    let mut len = [0; 4];
    recv.read_exact(&mut len).await.unwrap();
    let mut reply = vec![0; u32::from_le_bytes(len) as usize];
    recv.read_exact(&mut reply).await.unwrap();
    let reply = JoinReply::decode(&reply).unwrap();
    let bad = JoinRefusal::BadCertificate;
    assert!(
        matches!(reply, JoinReply::Refused { reason, .. } if reason == bad),
        "{reply:?}"
    );
}
