//! Two members exchange their histories.

use super::joining::newcomer;
use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn histories_become_equal_after_connecting() {
    let mut members = group_of(2);
    for (i, count) in [(0, 300), (1, 5)] {
        let Member {
            identity, journal, ..
        } = &mut members[i];
        for n in 0..count {
            let text = format!("сообщение {n}");
            journal
                .write(identity, CHANNEL, message(&text), now_ms())
                .unwrap();
        }
    }
    let borya = members.pop().unwrap().start().await;
    let anya = members.pop().unwrap().start().await;
    assert_ne!(history(&anya).await, history(&borya).await);
    anya.dial(borya.addr()).await.unwrap();
    become_equal(&anya, &borya).await;
    assert!(history(&anya).await.len() >= 305);
}

/// More devices than fit into one message.
#[tokio::test(flavor = "multi_thread")]
async fn crowd_of_devices_does_not_stop_the_sync() {
    let mut members = group_of(2);
    let mut borya = members.pop().unwrap();
    let mut anya = members.pop().unwrap();
    let group = anya.journal.group();
    let mut events = vec![];
    for _ in 0..17 {
        let person = Keys::of_newcomer(group).unwrap().user.unwrap();
        let user = person.id();
        let via = Admission::ByAdmin;
        let add = Body::MemberAdd { user, via };
        anya.journal
            .write(&anya.identity, None, add, now_ms())
            .unwrap();
        for _ in 0..MAX_DEVICES {
            let device = Keys::of_newcomer(group).unwrap().identity.device;
            let cert = person.certify(group, device.id());
            let body = Body::DeviceAdd { cert }.seal([0; SALT_BYTES]).unwrap();
            let at = Hlc { ms: now_ms(), c: 0 };
            let content = EventContent::new(group, user, device.id(), None, at, None, &body);
            events.push(SignedEvent::sign(&content, body.bytes, &device).unwrap());
        }
    }
    assert!(events.len() > MAX_WANT_RANGES);
    for batch in events.chunks(MAX_EVENTS_PER_BATCH) {
        anya.journal.receive(batch.to_vec(), now_ms()).unwrap();
    }
    let hello = message("привет");
    borya
        .journal
        .write(&borya.identity, CHANNEL, hello, now_ms())
        .unwrap();
    let (anya, borya) = (anya.start().await, borya.start().await);
    borya.dial(anya.addr()).await.unwrap();
    become_equal(&anya, &borya).await;
    let count = history(&borya).await.len();
    assert!(count > MAX_WANT_RANGES, "{count}");
    let news = anya.write(CHANNEL, message("и тебе")).await.unwrap();
    eventually("the news", || async {
        history(&borya).await.iter().any(|(id, _)| *id == news.id)
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn new_message_arrives_without_reconnecting() {
    let mut members = group_of(2);
    let borya = members.pop().unwrap().start().await;
    let anya = members.pop().unwrap().start().await;
    let mut events = borya.events();
    anya.dial(borya.addr()).await.unwrap();
    for text in ["раз", "два"] {
        let sent = anya.write(CHANNEL, message(text)).await.unwrap();
        let pick = |e| matches!(e, CoreEvent::Message(id) if id == sent.id).then_some(());
        wait_for(&mut events, pick).await;
    }
    let answer = borya.write(CHANNEL, message("три")).await.unwrap();
    eventually("the answer", || async {
        history(&anya).await.last() == Some(&(answer.id, Stored::Accepted))
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn message_reaches_a_peer_through_another() {
    let mut members = group_of(3);
    let vasya = members.pop().unwrap().start().await;
    let borya = members.pop().unwrap().start().await;
    let anya = members.pop().unwrap().start().await;
    anya.dial(borya.addr()).await.unwrap();
    borya.dial(vasya.addr()).await.unwrap();
    let sent = anya.write(CHANNEL, message("через Борю")).await.unwrap();
    eventually("the message", || async {
        history(&vasya).await.contains(&(sent.id, Stored::Accepted))
    })
    .await;
    assert_eq!(vasya.connected(), [borya.device()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn stranger_is_not_served() {
    let anya = group_of(1).pop().unwrap();
    let group = anya.journal.group();
    let anya = anya.start().await;
    let stranger = newcomer(Keys::of_newcomer(group).unwrap().identity, config()).await;
    let end = stranger.dial(anya.addr()).await;
    assert!(matches!(end, Err(SessionEnd::NotWelcome)), "{end:?}");
    assert!(history(&stranger).await.is_empty());
    assert!(anya.connected().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn removed_member_is_not_served() {
    let mut members = group_of(2);
    let user = members[1].identity.user();
    let borya = members.pop().unwrap().start().await;
    let anya = members.pop().unwrap().start().await;
    anya.dial(borya.addr()).await.unwrap();
    become_equal(&anya, &borya).await;

    remove(&anya, user).await;
    eventually("the end of the session", || async {
        anya.connected().is_empty() && borya.connected().is_empty()
    })
    .await;
    let after = anya.write(CHANNEL, message("без Бори")).await.unwrap();
    let end = borya.dial(anya.addr()).await;
    assert!(matches!(end, Err(SessionEnd::NotWelcome)), "{end:?}");
    let known = history(&borya).await;
    assert!(known.iter().all(|(id, _)| *id != after.id));
}

#[tokio::test(flavor = "multi_thread")]
async fn other_major_version_is_reported() {
    let mut members = group_of(2);
    let newer = ProtocolVersion { major: 9, minor: 3 };
    let borya = members.pop().unwrap();
    let user = borya.identity.user();
    let borya = borya
        .start_with(NetConfig {
            version: newer,
            app: "9.9.9".into(),
            ..config()
        })
        .await;
    let anya = members.pop().unwrap().start().await;
    let (mut at_anya, mut at_borya) = (anya.events(), borya.events());
    let end = anya.dial(borya.addr()).await;
    assert!(matches!(end, Err(SessionEnd::Incompatible)), "{end:?}");
    let pick = |e| match e {
        CoreEvent::Incompatible { user, version, app } => Some((user, version, app)),
        _ => None,
    };
    let seen = wait_for(&mut at_anya, pick).await;
    assert_eq!(seen, (user, newer, "9.9.9".to_string()));
    let (_, version, _) = wait_for(&mut at_borya, pick).await;
    assert_eq!(version, PROTOCOL_VERSION);
    assert!(anya.connected().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_clock_is_reported() {
    let mut members = group_of(2);
    let borya = members.pop().unwrap();
    let user = borya.identity.user();
    let fast = NetConfig {
        now_ms: || now_ms() + 7 * 60_000,
        ..config()
    };
    let borya = borya.start_with(fast).await;
    let anya = members.pop().unwrap().start().await;
    let mut events = anya.events();
    anya.dial(borya.addr()).await.unwrap();
    let pick = |e| match e {
        CoreEvent::WrongClock { user, ahead_ms } => Some((user, ahead_ms)),
        _ => None,
    };
    let (who, ahead_ms) = wait_for(&mut events, pick).await;
    assert_eq!(who, user);
    assert!((410_000..=420_500).contains(&ahead_ms), "{ahead_ms}");
}

#[tokio::test(flavor = "multi_thread")]
async fn split_log_is_reported() {
    let mut members = group_of(2);
    // Borya restored an old copy of his history and wrote again.
    let lost = {
        let Member {
            identity, journal, ..
        } = &mut members[1];
        let head = journal.have().head(&identity.user(), &identity.device.id());
        // Not in the same millisecond as the event before it.
        let hlc = Hlc {
            ms: now_ms() + 1,
            c: 0,
        };
        let (user, device) = (identity.user(), identity.device.id());
        let body = message("потеряно").seal([9; SALT_BYTES]).unwrap();
        let content = EventContent::new(journal.group(), user, device, head, hlc, CHANNEL, &body);
        SignedEvent::sign(&content, body.bytes, &identity.device).unwrap()
    };
    let received = members[0].journal.receive(vec![lost], now_ms()).unwrap();
    assert_eq!(received.new.len(), 1);
    let Member {
        identity, journal, ..
    } = &mut members[1];
    journal
        .write(identity, CHANNEL, message("снова"), now_ms())
        .unwrap();
    let who = (identity.user(), identity.device.id());

    let borya = members.pop().unwrap().start().await;
    let anya = members.pop().unwrap().start().await;
    let mut events = anya.events();
    anya.dial(borya.addr()).await.unwrap();
    let pick = |e| match e {
        CoreEvent::LogForked { user, device } => Some((user, device)),
        _ => None,
    };
    assert_eq!(wait_for(&mut events, pick).await, who);
    // Everything else still works.
    let sent = anya.write(CHANNEL, message("дальше")).await.unwrap();
    eventually("the message", || async {
        history(&borya).await.contains(&(sent.id, Stored::Accepted))
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn oversized_frame_closes_the_connection() {
    let mut members = group_of(2);
    let borya = members.pop().unwrap().identity;
    let anya = members.pop().unwrap().start().await;
    let connection = raw_connection(&anya, &borya).await;
    let (mut send, _recv) = connection.open_bi().await.unwrap();
    send.write_all(&u32::MAX.to_le_bytes()).await.unwrap();
    let closed = tokio::time::timeout(Duration::from_secs(5), connection.closed());
    closed.await.expect("still open");
    assert!(anya.connected().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn silent_peer_is_dropped() {
    let mut members = group_of(2);
    let borya = members.pop().unwrap().identity;
    let impatient = NetConfig {
        patience: Duration::from_millis(300),
        ..config()
    };
    let anya = members.pop().unwrap().start_with(impatient).await;
    let connection = raw_connection(&anya, &borya).await;
    let (mut send, _recv) = connection.open_bi().await.unwrap();
    // The first byte of a length, and then nothing.
    send.write_all(&[1]).await.unwrap();
    let closed = tokio::time::timeout(Duration::from_secs(5), connection.closed());
    closed.await.expect("still open");
}

#[tokio::test(flavor = "multi_thread")]
async fn friend_who_crashed_is_talked_to_again() {
    let patience = Duration::from_millis(500);
    let quick = || NetConfig {
        patience,
        ..config()
    };
    let mut members = group_of(2);
    // When two call each other, the connection of the smaller one stays.
    members.sort_by_key(|member| member.identity.device.id());
    let [anya, borya] = members.try_into().ok().unwrap();
    let identity = borya.identity.clone();
    let store = Store::open_in_memory().unwrap();
    let mut journal = Journal::empty(store, borya.journal.group(), identity.device.id()).unwrap();
    copy(&borya.journal, &mut journal);

    let anya = anya.start_with(quick()).await;
    let borya = borya.start_with(quick()).await;
    anya.dial(borya.addr()).await.unwrap();
    tokio::time::sleep(patience * 2).await;
    // Nobody has told her that the first program is gone.
    let borya = start(identity, journal, quick()).await;
    borya.dial(anya.addr()).await.unwrap();
    borya.write(CHANNEL, message("я снова тут")).await.unwrap();
    become_equal(&anya, &borya).await;
}
