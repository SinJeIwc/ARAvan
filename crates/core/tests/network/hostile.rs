//! Peers that lie, hang up, drip or knock where they should not.

use super::joining::{by_certificate, confirmed, join, known_invite};
use super::*;

async fn say(send: &mut iroh::endpoint::SendStream, message: &SyncMsg) {
    let bytes = message.encode().unwrap();
    let len = (bytes.len() as u32).to_le_bytes();
    // The other side may hang up at any moment.
    let _ = send.write_all(&len).await;
    let _ = send.write_all(&bytes).await;
}

async fn hear(recv: &mut iroh::endpoint::RecvStream) -> Option<SyncMsg> {
    let mut len = [0; 4];
    recv.read_exact(&mut len).await.ok()?;
    let mut bytes = vec![0; u32::from_le_bytes(len) as usize];
    recv.read_exact(&mut bytes).await.ok()?;
    SyncMsg::decode(&bytes).ok()
}

fn hello(group: GroupId, now_ms: u64) -> SyncMsg {
    SyncMsg::Hello {
        version: PROTOCOL_VERSION,
        group,
        app: "x".into(),
        now_ms,
    }
}

async fn is_cut_off(node: &Node, device: DeviceId) {
    eventually("the device is cut off", || async {
        !node.connected().contains(&device)
    })
    .await;
}

/// The owner of the device is still a member, so being a guest must not
/// protect it.
#[tokio::test(flavor = "multi_thread")]
async fn revoked_device_that_came_through_the_side_door_is_cut_off() {
    let mut members = group_of(2);
    let borya = members.pop().unwrap();
    let (user, device) = (borya.identity.user(), borya.identity.device.id());
    let thief = borya.start().await;
    let anya = members.pop().unwrap().start().await;
    join(&thief, &[&anya], by_certificate()).await.unwrap();
    assert_eq!(anya.connected(), [device]);
    let revoke = Body::DeviceRevoke {
        user,
        device,
        last_valid_seq: 1,
        owner_sig: None,
    };
    anya.write(None, revoke).await.unwrap();
    is_cut_off(&anya, device).await;
    let secret = anya.write(CHANNEL, message("не для вора")).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let known = history(&thief).await;
    assert!(known.iter().all(|(id, _)| *id != secret.id));
}

/// Borya has introduced himself to Vasya, and then Vasya is removed.
#[tokio::test(flavor = "multi_thread")]
async fn member_we_introduced_ourselves_to_is_cut_off_after_removal() {
    let mut members = group_of(3);
    let vasya = members.pop().unwrap();
    let (user, device) = (vasya.identity.user(), vasya.identity.device.id());
    let vasya = vasya.start().await;
    let borya = members.pop().unwrap().start().await;
    let anya = members.pop().unwrap().start().await;
    join(&borya, &[&vasya], by_certificate()).await.unwrap();
    borya.dial(anya.addr()).await.unwrap();
    remove(&anya, user).await;
    is_cut_off(&borya, device).await;
}

/// Borya is removed while he holds back his greeting.
#[tokio::test(flavor = "multi_thread")]
async fn member_removed_while_greeting_gets_nothing() {
    let mut members = group_of(2);
    let borya = members.pop().unwrap().identity;
    let user = borya.user();
    let group = members[0].journal.group();
    let anya = members.pop().unwrap().start().await;
    let connection = raw_connection(&anya, &borya).await;
    let (mut send, mut recv) = connection.open_bi().await.unwrap();
    // One byte, so that the stream exists.
    let bytes = hello(group, now_ms()).encode().unwrap();
    let frame = [&(bytes.len() as u32).to_le_bytes()[..], &bytes].concat();
    send.write_all(&frame[..1]).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    remove(&anya, user).await;
    send.write_all(&frame[1..]).await.unwrap();
    let listen = async { while hear(&mut recv).await.is_some() {} };
    let closed = tokio::time::timeout(Duration::from_secs(5), listen);
    closed.await.expect("still talking to a removed member");
    assert!(anya.connected().is_empty());
}

/// One small question must not make us collect the history a thousand times.
#[tokio::test(flavor = "multi_thread")]
async fn repeated_ranges_are_answered_once() {
    let mut anya = group_of(1).pop().unwrap();
    let Member {
        identity, journal, ..
    } = &mut anya;
    for n in 0..20 {
        let text = n.to_string();
        journal
            .write(identity, CHANNEL, message(&text), now_ms())
            .unwrap();
    }
    let range = |from, to| SeqRange {
        author: identity.user(),
        device: identity.device.id(),
        from,
        to,
    };
    let mut ranges = vec![range(1, u64::MAX); MAX_WANT_RANGES - 1];
    ranges.push(range(3, 5));
    let ids = journal.outgoing(&ranges).unwrap();
    // Before the messages came the group, the rights of everybody and a channel.
    assert_eq!(ids.len(), 3 + 20);
}

#[tokio::test(flavor = "multi_thread")]
async fn second_question_before_the_answer_ends_the_session() {
    let mut members = group_of(2);
    let borya = members.pop().unwrap().identity;
    let group = members[0].journal.group();
    let Member {
        identity, journal, ..
    } = &mut members[0];
    for _ in 0..3_000 {
        let text = "м".repeat(1_000);
        journal
            .write(identity, CHANNEL, message(&text), now_ms())
            .unwrap();
    }
    let everything = VersionVector::default().missing_from(journal.have());
    let anya = members.pop().unwrap().start().await;
    let connection = raw_connection(&anya, &borya).await;
    let (mut send, _recv) = connection.open_bi().await.unwrap();
    say(&mut send, &hello(group, now_ms())).await;
    say(&mut send, &have(VersionVector::default())).await;
    for _ in 0..3 {
        say(&mut send, &SyncMsg::Want(everything.clone())).await;
    }
    let closed = tokio::time::timeout(Duration::from_secs(5), connection.closed());
    closed.await.expect("still open");
}

/// Devices nobody has heard of, each with one event.
fn made_up(count: u16) -> VersionVector {
    let head = Head {
        seq: 1,
        id: EventId([1; 32]),
        hlc: Hlc::default(),
    };
    let device = |n: u16| {
        let mut id = [0; 32];
        id[..2].copy_from_slice(&n.to_be_bytes());
        ((UserId([9; 32]), DeviceId(id)), head)
    };
    VersionVector::from_heads((0..count).map(device))
}

/// It would keep all of that in memory for as long as Borya likes.
#[tokio::test(flavor = "multi_thread")]
async fn list_that_goes_around_in_circles_ends_the_session() {
    let mut members = group_of(2);
    let borya = members.pop().unwrap().identity;
    let group = members[0].journal.group();
    let anya = members.pop().unwrap().start().await;
    let connection = raw_connection(&anya, &borya).await;
    let (mut send, _recv) = connection.open_bi().await.unwrap();
    say(&mut send, &hello(group, now_ms())).await;
    for _ in 0..2 {
        let (known, is_last) = (made_up(5), false);
        say(&mut send, &SyncMsg::Have { known, is_last }).await;
    }
    let closed = tokio::time::timeout(Duration::from_secs(5), connection.closed());
    closed.await.expect("still open");
}

/// Borya has not got what he promises from the first thousand devices. That is no
/// reason not to ask about the rest, and no reason to ask forever.
#[tokio::test(flavor = "multi_thread")]
async fn empty_promises_do_not_hide_the_rest() {
    let mut members = group_of(2);
    let borya = members.pop().unwrap().identity;
    let group = members[0].journal.group();
    let anya = members.pop().unwrap().start().await;
    let connection = raw_connection(&anya, &borya).await;
    let (mut send, mut recv) = connection.open_bi().await.unwrap();
    say(&mut send, &hello(group, now_ms())).await;
    let promised = made_up(2 * MAX_WANT_RANGES as u16 + 5);
    let mut asked = vec![];
    let listen = async {
        for part in SyncMsg::have(&promised) {
            say(&mut send, &part).await;
        }
        while let Some(message) = hear(&mut recv).await {
            let SyncMsg::Want(ranges) = message else {
                continue;
            };
            asked.push(ranges.iter().map(|range| range.device).collect::<Vec<_>>());
            for part in SyncMsg::have(&promised) {
                say(&mut send, &part).await;
            }
        }
    };
    let ended = tokio::time::timeout(Duration::from_secs(2), listen).await;
    assert!(ended.is_err(), "{:?}", connection.close_reason());
    let sizes: Vec<_> = asked.iter().map(Vec::len).collect();
    assert_eq!(sizes, [MAX_WANT_RANGES, MAX_WANT_RANGES, 5]);
    let mut devices = asked.concat();
    devices.sort();
    devices.dedup();
    assert_eq!(devices.len(), 2 * MAX_WANT_RANGES + 5);
}

/// Borya promises a lot and sends one event at a time. Others have to get
/// their turn.
#[tokio::test(flavor = "multi_thread")]
async fn dripping_peer_does_not_keep_us_from_catching_up() {
    let mut members = group_of(3);
    let group = members[0].journal.group();
    let mut vasya = members.pop().unwrap();
    let mut borya = members.pop().unwrap();
    let old = message("пока вас не было");
    let old = vasya
        .journal
        .write(&vasya.identity, CHANNEL, old, now_ms())
        .unwrap();
    let vasya = vasya.start().await;
    let impatient = NetConfig {
        patience: Duration::from_millis(300),
        ..config()
    };
    let anya = members.pop().unwrap().start_with(impatient).await;

    let connection = raw_connection(&anya, &borya.identity).await;
    let (mut send, mut recv) = connection.open_bi().await.unwrap();
    say(&mut send, &hello(group, now_ms())).await;
    let log = (borya.identity.user(), borya.identity.device.id());
    let id = EventId([1; 32]);
    let lie = VersionVector::from_heads([(
        log,
        Head {
            seq: 1_000_000,
            id,
            hlc: Hlc::default(),
        },
    )]);
    say(&mut send, &have(lie)).await;
    tokio::spawn(async move { while hear(&mut recv).await.is_some() {} });
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(100)).await;
            let drop = borya
                .journal
                .write(&borya.identity, CHANNEL, message("кап"), now_ms())
                .unwrap();
            say(&mut send, &SyncMsg::Events(vec![drop.raw])).await;
        }
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    anya.dial(vasya.addr()).await.unwrap();
    eventually("the old message", || async {
        history(&anya).await.iter().any(|(id, _)| *id == old.id)
    })
    .await;
}

/// While Anya waits for her turn to ask Borya, he sends what she lacks himself.
/// She has caught up all the same: a newcomer would wait for that forever.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_left_to_ask_means_caught_up() {
    let mut members = group_of(3);
    let ticket = known_invite(&mut members, 5);
    let group = members[0].journal.group();
    let vasya = members.pop().unwrap().identity;
    let mut borya = members.pop().unwrap();
    let anya = members.pop().unwrap().start().await;

    let silent = raw_connection(&anya, &vasya).await;
    let (mut send, mut recv) = silent.open_bi().await.unwrap();
    say(&mut send, &hello(group, now_ms())).await;
    say(&mut send, &have(made_up(1))).await;
    while !matches!(hear(&mut recv).await.unwrap(), SyncMsg::Want(_)) {}

    let guest = UserId([9; 32]);
    let pass = ticket.pass(guest, borya.identity.device.id());
    let via = Admission::Invite(pass);
    let door = Body::MemberAdd { user: guest, via };
    let door = borya
        .journal
        .write(&borya.identity, None, door, now_ms())
        .unwrap();
    let connection = raw_connection(&anya, &borya.identity).await;
    let (mut send, _recv) = connection.open_bi().await.unwrap();
    say(&mut send, &hello(group, now_ms())).await;
    say(&mut send, &have(borya.journal.have().clone())).await;
    say(&mut send, &SyncMsg::Events(vec![door.raw])).await;
    eventually("the guest", || async {
        history(&anya).await.iter().any(|(id, _)| *id == door.id)
    })
    .await;
    assert_eq!(confirmed(&anya).await, []);

    silent.close(0u32.into(), b"");
    eventually("the word of Anya", || async {
        confirmed(&anya).await == [door.id]
    })
    .await;
}

/// A panic in a handler takes the whole node down.
#[tokio::test(flavor = "multi_thread")]
async fn impossible_numbers_do_not_stop_the_node() {
    let mut members = group_of(3);
    let group = members[0].journal.group();
    let vasya = members.pop().unwrap().start().await;
    let borya = members.pop().unwrap().identity;
    let log = (members[0].identity.user(), members[0].identity.device.id());
    let anya = members.pop().unwrap().start().await;
    for now in [1 << 63, u64::MAX, 0, now_ms()] {
        let connection = raw_connection(&anya, &borya).await;
        let (mut send, _recv) = connection.open_bi().await.unwrap();
        say(&mut send, &hello(group, now)).await;
        let head = Head {
            seq: u64::MAX,
            id: EventId([1; 32]),
            hlc: Hlc::default(),
        };
        let lie = VersionVector::from_heads([(log, head)]);
        say(&mut send, &have(lie)).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        anya.write(CHANNEL, message("м")).await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    vasya.dial(anya.addr()).await.unwrap();
    become_equal(&anya, &vasya).await;
}

/// Borya asks for everything and takes his time to read it. Our own question
/// arrives behind that, so he cannot answer at once.
#[tokio::test(flavor = "multi_thread")]
async fn slow_reader_is_not_taken_for_silent() {
    let mut members = group_of(2);
    let borya = members.pop().unwrap().identity;
    let group = members[0].journal.group();
    let Member {
        identity, journal, ..
    } = &mut members[0];
    for _ in 0..2_000 {
        let text = "м".repeat(1_000);
        journal
            .write(identity, CHANNEL, message(&text), now_ms())
            .unwrap();
    }
    let log = (borya.user(), borya.device.id());
    let known = journal.have().head(&log.0, &log.1).unwrap().seq;
    let everything = VersionVector::default().missing_from(journal.have());
    let impatient = NetConfig {
        patience: Duration::from_millis(1_500),
        ..config()
    };
    let anya = members.pop().unwrap().start_with(impatient).await;
    let connection = raw_connection(&anya, &borya).await;
    let (mut send, mut recv) = connection.open_bi().await.unwrap();
    say(&mut send, &hello(group, now_ms())).await;
    say(&mut send, &SyncMsg::Want(everything)).await;
    // Long enough for the answer to fill everything on the way.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let head = Head {
        seq: known + 1,
        id: EventId([1; 32]),
        hlc: Hlc::default(),
    };
    let more = VersionVector::from_heads([(log, head)]);
    say(&mut send, &have(more)).await;
    let mut asked = false;
    let read = async {
        while let Some(message) = hear(&mut recv).await {
            tokio::time::sleep(Duration::from_millis(300)).await;
            match message {
                SyncMsg::Want(_) => {
                    asked = true;
                    say(&mut send, &have(VersionVector::default())).await;
                }
                SyncMsg::Have { .. } if asked => return true,
                _ => {}
            }
        }
        false
    };
    let done = tokio::time::timeout(Duration::from_secs(20), read).await;
    assert_eq!(done, Ok(true), "{:?}", connection.close_reason());
}

/// Borya promises one picture and sends another.
#[tokio::test(flavor = "multi_thread")]
async fn picture_with_a_wrong_hash_is_not_kept() {
    let mut members = group_of(2);
    let mut borya = members.pop().unwrap();
    let group = members[0].journal.group();
    let hash = BlobHash::of(b"promised");
    let profile = Body::ProfileUpdate {
        name: "Боря".into(),
        avatar: Some(hash),
    };
    let write = borya
        .journal
        .write(&borya.identity, None, profile, now_ms());
    write.unwrap();
    copy(&borya.journal, &mut members[0].journal);
    let config = NetConfig {
        patience: Duration::from_millis(200),
        ..config()
    };
    let anya = members.pop().unwrap().start_with(config).await;
    let connection = raw_connection(&anya, &borya.identity).await;
    let (mut send, _recv) = connection.open_bi().await.unwrap();
    say(&mut send, &hello(group, now_ms())).await;
    say(&mut send, &have(borya.journal.have().clone())).await;
    let picture = || anya.journal(move |journal| journal.picture(&hash).unwrap());
    for answer in [&b"another"[..], b"", b"promised"] {
        assert_eq!(picture().await.unwrap(), None);
        let (mut send, mut recv) = connection.accept_bi().await.unwrap();
        let question = Ask::decode(&recv.read_to_end(100).await.unwrap()[4..]);
        assert_eq!(question, Some(Ask::Picture(hash)));
        let len = (answer.len() as u32).to_le_bytes();
        send.write_all(&[&len, answer].concat()).await.unwrap();
        send.finish().unwrap();
    }
    eventually("the picture", || async {
        picture().await.unwrap() == Some(b"promised".to_vec())
    })
    .await;
}
