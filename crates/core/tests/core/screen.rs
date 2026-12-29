//! Screens that friends show each other in a voice room.

use std::time::Instant;

use aravan_core::screen::{Look, Painted, Plan, ScreenError, Watching};
use aravan_protocol::{Ask, Codecs, MAX_SHOT_BYTES, Screen, Shot, Viewing, Voice};
use iroh::endpoint::{RecvStream, SendStream};
use tokio::time::timeout;

use super::board::{Board, number};
use super::voice::*;
use super::*;

/// Everyone is in the room, and the first one shows a board.
async fn cinema(names: &[&str], sound: bool) -> (Vec<Friend>, ChannelId) {
    let all = friends(names).await;
    let room = room(&all).await;
    for friend in &all {
        // The voices would only disturb.
        friend.core.set_muted(true);
        friend.core.join_room(room).await.unwrap();
    }
    show(&all[0], sound).await;
    for friend in &all[1..] {
        hears_of_screen(friend, &all[0], None).await;
    }
    (all, room)
}

/// Watching works only after that: the news takes a while to come.
async fn hears_of_screen(friend: &Friend, of: &Friend, old: Option<Screen>) {
    eventually("the screen", || async {
        let screen = screen(friend, of).await;
        screen.is_some() && screen != old
    })
    .await;
}

pub async fn show(friend: &Friend, sound: bool) {
    show_as(friend, Plan::default(), sound).await;
}

async fn show_as(friend: &Friend, plan: Plan, sound: bool) {
    let board = friend.core.screens().await.unwrap().remove(0);
    let has_sound = friend.core.show_screen(&board, plan, sound).await;
    assert_eq!(has_sound.unwrap(), sound);
}

/// What `at` knows about the screen of the other one.
async fn screen(at: &Friend, of: &Friend) -> Option<Screen> {
    seat(at, of).await?.screen
}

/// Waits until this number is seen.
async fn sees_number(watching: &mut Watching, expected: u32) {
    let wait = async {
        while let Some(picture) = watching.picture().await {
            if number(&picture) == Some(expected) {
                return true;
            }
        }
        false
    };
    let seen = timeout(Duration::from_secs(10), wait).await;
    assert_eq!(seen, Ok(true), "no {expected}");
}

/// Waits until the show is over.
async fn ends(watching: &mut Watching) {
    let wait = async { while watching.picture().await.is_some() {} };
    let ended = timeout(Duration::from_secs(5), wait).await;
    assert!(ended.is_ok(), "goes on");
}

#[tokio::test(flavor = "multi_thread")]
async fn friends_see_a_screen_when_they_want_to() {
    let (all, _) = cinema(&["Аня", "Боря", "Гена"], false).await;
    let [anya, borya, gena] = &all[..] else {
        unreachable!()
    };
    let device = anya.core.node().device();
    anya.board.draw(7);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!anya.board.is_watched(), "nobody has asked for it");
    assert_eq!(anya.core.viewers().await.unwrap(), []);

    let mut borya_watches = borya.core.watch(device, None).await.unwrap();
    sees_number(&mut borya_watches, 7).await;
    anya.board.draw(8);
    sees_number(&mut borya_watches, 8).await;
    let mut gena_watches = gena.core.watch(device, None).await.unwrap();
    sees_number(&mut gena_watches, 8).await;
    anya.board.resize(320, 180);
    anya.board.draw(9);
    for watching in [&mut borya_watches, &mut gena_watches] {
        sees_number(watching, 9).await;
    }
    let mut viewers = anya.core.viewers().await.unwrap();
    viewers.sort_by_key(|viewer| viewer.user != borya.core.user());
    let users: Vec<_> = viewers.iter().map(|viewer| viewer.user).collect();
    assert_eq!(users, [borya.core.user(), gena.core.user()]);
    let Painted { width, height, .. } = viewers[0].picture.unwrap();
    assert_eq!((width, height), (320, 180));

    drop(borya_watches);
    eventually("one viewer", || async {
        anya.core.viewers().await.unwrap().len() == 1
    })
    .await;
    anya.board.draw(10);
    sees_number(&mut gena_watches, 10).await;
    anya.core.stop_screen().await;
    ends(&mut gena_watches).await;
    rests(&anya.board).await;
    eventually("no screen", || async {
        screen(borya, anya).await.is_none()
    })
    .await;
    let over = borya.core.watch(device, None).await;
    assert!(matches!(over, Err(CoreError::Unknown)));
}

#[tokio::test(flavor = "multi_thread")]
async fn screen_is_only_for_the_room() {
    let all = friends(&["Аня", "Боря"]).await;
    let [anya, borya] = &all[..] else {
        unreachable!()
    };
    let (room, other) = (room(&all).await, room(&all).await);
    let board = anya.core.screens().await.unwrap().remove(0);
    let device = anya.core.node().device();
    let alone = anya.core.show_screen(&board, Plan::default(), false).await;
    assert!(matches!(alone, Err(CoreError::NotInRoom)));
    anya.core.join_room(room).await.unwrap();
    show(anya, false).await;
    borya.core.join_room(other).await.unwrap();
    hears_of_screen(borya, anya, None).await;
    assert!(borya.core.watch(device, None).await.is_err());
    borya.core.join_room(room).await.unwrap();
    let mut watching = borya.core.watch(device, None).await.unwrap();
    sees_number(&mut watching, 0).await;
    // Both ways out of the room end it.
    borya.core.join_room(other).await.unwrap();
    ends(&mut watching).await;
    eventually("no viewers", || async {
        anya.core.viewers().await.unwrap().is_empty()
    })
    .await;
    borya.core.join_room(room).await.unwrap();
    let mut watching = borya.core.watch(device, None).await.unwrap();
    sees_number(&mut watching, 0).await;
    anya.core.leave_room().await;
    ends(&mut watching).await;
    rests(&anya.board).await;
    // It does not begin by itself when she comes back.
    anya.core.join_room(room).await.unwrap();
    assert_eq!(seat(anya, anya).await.unwrap().screen, None);
    // Whoever goes to another room does not take the screen along.
    show(anya, false).await;
    anya.core.join_room(other).await.unwrap();
    assert_eq!(seat(anya, anya).await.unwrap().screen, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn closed_window_ends_the_show() {
    let (all, _) = cinema(&["Аня", "Боря"], false).await;
    let [anya, borya] = &all[..] else {
        unreachable!()
    };
    let mut watching = borya
        .core
        .watch(anya.core.node().device(), None)
        .await
        .unwrap();
    sees_number(&mut watching, 0).await;
    let mut events = anya.core.subscribe();
    let window = anya.core.screens().await.unwrap().remove(0);
    anya.board.close();
    heard(&mut events, |event| {
        (*event == CoreEvent::ScreenEnded).then_some(())
    })
    .await;
    ends(&mut watching).await;
    assert_eq!(seat(anya, anya).await.unwrap().screen, None);
    let gone = anya.core.show_screen(&window, Plan::default(), false).await;
    assert!(matches!(gone, Err(CoreError::Screen(ScreenError::Gone))));
}

#[tokio::test(flavor = "multi_thread")]
async fn another_microphone_does_not_end_the_show() {
    let (all, _) = cinema(&["Аня", "Боря"], false).await;
    let [anya, borya] = &all[..] else {
        unreachable!()
    };
    let mut watching = borya
        .core
        .watch(anya.core.node().device(), None)
        .await
        .unwrap();
    sees_number(&mut watching, 0).await;
    let settings = aravan_core::room::VoiceSettings {
        microphone: Some("Старый микрофон".into()),
        ..Default::default()
    };
    for friend in [anya, borya] {
        let change = friend.core.set_voice_settings(settings.clone());
        change.await.unwrap();
    }
    anya.board.draw(5);
    sees_number(&mut watching, 5).await;
    // Another plan does, because it is another show.
    let old = screen(borya, anya).await;
    show(anya, false).await;
    ends(&mut watching).await;
    hears_of_screen(borya, anya, old).await;
    let mut watching = borya
        .core
        .watch(anya.core.node().device(), None)
        .await
        .unwrap();
    sees_number(&mut watching, 5).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn watching_goes_on_after_a_lost_connection() {
    let (all, _) = cinema(&["Аня", "Боря"], false).await;
    let [anya, borya] = &all[..] else {
        unreachable!()
    };
    let device = anya.core.node().device();
    let mut watching = borya.core.watch(device, None).await.unwrap();
    sees_number(&mut watching, 0).await;
    borya.core.node().disconnect(device);
    anya.board.draw(3);
    sees_number(&mut watching, 3).await;
    assert_eq!(anya.core.viewers().await.unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn second_window_with_the_same_screen_replaces_the_first() {
    let (all, _) = cinema(&["Аня", "Боря"], false).await;
    let [anya, borya] = &all[..] else {
        unreachable!()
    };
    let device = anya.core.node().device();
    let mut viewers = anya.core.subscribe();
    let mut first = borya.core.watch(device, None).await.unwrap();
    sees_number(&mut first, 0).await;
    heard(&mut viewers, |event| {
        (*event == CoreEvent::Viewers).then_some(())
    })
    .await;
    let mut second = borya.core.watch(device, None).await.unwrap();
    ends(&mut first).await;
    sees_number(&mut second, 0).await;
    // The first one takes nothing with it.
    drop(first);
    anya.board.draw(4);
    sees_number(&mut second, 4).await;
    assert_eq!(anya.core.viewers().await.unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_viewers_hear_the_computer() {
    let (all, _) = cinema(&["Аня", "Боря", "Гена"], true).await;
    let [anya, borya, gena] = &all[..] else {
        unreachable!()
    };
    let shown = screen(borya, anya).await.unwrap();
    assert!(shown.sound);
    borya.booth.stops_hearing().await;
    let watching = borya
        .core
        .watch(anya.core.node().device(), None)
        .await
        .unwrap();
    borya.booth.starts_to_hear().await;
    gena.booth.stops_hearing().await;
    // She is muted, so it is the computer and not her.
    let loud = borya.core.loudness();
    assert!(loud.iter().all(|(_, loud)| *loud < 0.1), "{loud:?}");
    watching.set_volume(0.0);
    borya.booth.stops_hearing().await;
    watching.set_volume(1.0);
    borya.booth.starts_to_hear().await;
    // The volume stays when the devices are opened again.
    watching.set_volume(0.0);
    let settings = aravan_core::room::VoiceSettings {
        microphone: Some("Старый микрофон".into()),
        ..Default::default()
    };
    borya.core.set_voice_settings(settings).await.unwrap();
    borya.booth.stops_hearing().await;
    watching.set_volume(1.0);
    borya.booth.starts_to_hear().await;
    drop(watching);
    borya.booth.stops_hearing().await;
    assert_eq!(anya.booth.overhearing.load(SeqCst), 1);
    anya.core.stop_screen().await;
    assert_eq!(anya.booth.overhearing.load(SeqCst), 0);
}

/// Anya shows as many pictures as there can be. The others may watch now.
async fn quick_cinema(names: &[&str]) -> (Vec<Friend>, ChannelId) {
    let (all, room) = cinema(names, false).await;
    let old = screen(&all[0], &all[0]).await;
    let plan = Plan {
        fps: 120,
        ..Plan::default()
    };
    show_as(&all[0], plan, false).await;
    for friend in &all[1..] {
        hears_of_screen(friend, &all[0], old).await;
    }
    (all, room)
}

/// Waits until so many pictures in a second are made for this viewer.
async fn gets(at: &Friend, viewer: UserId, fps: u32) {
    let is_so = || async {
        let viewers = at.core.viewers().await.unwrap();
        let viewer = viewers.iter().find(|known| known.user == viewer);
        let picture = viewer.and_then(|viewer| viewer.picture);
        picture.is_some_and(|picture| picture.fps == fps)
    };
    eventually(&format!("{fps} pictures"), is_so).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn viewer_gets_as_many_pictures_as_the_monitor_shows() {
    let (all, _) = quick_cinema(&["Аня", "Боря", "Гена"]).await;
    let [anya, borya, gena] = &all[..] else {
        unreachable!()
    };
    let device = anya.core.node().device();
    let (his, hers) = (borya.core.user(), gena.core.user());
    let mut slow = borya.core.watch(device, Some(60)).await.unwrap();
    let mut quick = gena.core.watch(device, Some(144)).await.unwrap();
    sees_number(&mut slow, 0).await;
    sees_number(&mut quick, 0).await;
    gets(anya, his, 60).await;
    gets(anya, hers, 120).await;
    // Windows says 119 about a monitor with 119.88.
    for (monitor, fps) in [(Some(119), 120), (Some(75), 75), (None, 120)] {
        slow.set_fps(monitor);
        gets(anya, his, fps).await;
    }
    anya.board.draw(7);
    sees_number(&mut slow, 7).await;
    sees_number(&mut quick, 7).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn strange_rate_is_no_harm() {
    let (mut all, room) = quick_cinema(&["Аня", "Боря"]).await;
    let borya = all.pop().unwrap();
    let anya = &all[0];
    let user = borya.core.user();
    let take = screen(anya, anya).await.unwrap().take;
    let mut borya = Stranger::instead_of(borya, &anya.core).await;
    borya.sit(room, 1).await;
    let codecs = Codecs::H264;
    for (fps, expected) in [(0, 120), (1, 15), (u16::MAX, 120)] {
        let mut watching = ask(&borya, &Ask::Screen { take, codecs, fps }).await;
        assert!(shot(&mut watching.1).await.unwrap().is_whole);
        gets(anya, user, expected).await;
    }
}

async fn ask(stranger: &Stranger, ask: &Ask) -> (SendStream, RecvStream) {
    let (mut send, recv) = stranger.connection.open_bi().await.unwrap();
    write(&mut send, &ask.encode()).await;
    (send, recv)
}

async fn write(send: &mut SendStream, bytes: &[u8]) {
    let len = (bytes.len() as u32).to_le_bytes();
    let _ = send.write_all(&[&len, bytes].concat()).await;
}

async fn shot(recv: &mut RecvStream) -> Option<Shot> {
    let read = async {
        let mut len = [0; 4];
        recv.read_exact(&mut len).await.ok()?;
        let mut bytes = vec![0; u32::from_le_bytes(len) as usize];
        recv.read_exact(&mut bytes).await.ok()?;
        Some(Shot::decode(&bytes).unwrap())
    };
    let read = timeout(Duration::from_secs(5), read).await;
    read.expect("neither a shot nor the end")
}

#[tokio::test(flavor = "multi_thread")]
async fn strange_viewers_get_nothing_more_than_the_others() {
    let (mut all, room) = cinema(&["Аня", "Боря"], true).await;
    let other = super::voice::room(&all).await;
    let borya = all.pop().unwrap();
    let anya = &all[0];
    let take = seat(anya, anya).await.unwrap().screen.unwrap().take;
    let mut borya = Stranger::instead_of(borya, &anya.core).await;
    let (codecs, fps) = (Codecs::H264 | Codecs::VP8, 0);
    let good = Ask::Screen { take, codecs, fps };
    // Not in the room, another show, and no codec that we know.
    assert_eq!(shot(&mut ask(&borya, &good).await.1).await, None);
    borya.sit(room, 1).await;
    let take = take.wrapping_add(1);
    let wrong = Ask::Screen { take, codecs, fps };
    assert_eq!(shot(&mut ask(&borya, &wrong).await.1).await, None);
    let (Ask::Screen { take, .. }, codecs) = (good, Codecs(1 << 20)) else {
        unreachable!()
    };
    let unknown = Ask::Screen { take, codecs, fps };
    assert_eq!(shot(&mut ask(&borya, &unknown).await.1).await, None);
    assert!(!anya.board.is_watched());
    // In the room, but not watching.
    assert!(!hears(&borya, take).await);

    // A second stream takes the place of the first.
    let mut first = ask(&borya, &good).await;
    assert!(shot(&mut first.1).await.unwrap().is_whole);
    assert!(hears(&borya, take).await);
    let mut second = ask(&borya, &good).await;
    assert!(shot(&mut second.1).await.unwrap().is_whole);
    while shot(&mut first.1).await.is_some() {}
    assert_eq!(anya.core.viewers().await.unwrap().len(), 1);

    // Asks again and again, and does not wait for the answer.
    for _ in 0..50 {
        second = ask(&borya, &good).await;
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    assert!(shot(&mut second.1).await.unwrap().is_whole);
    assert_eq!(anya.board.most_encoders(), 1);

    // Says that it has seen what was never sent, and asks for a whole
    // picture all the time.
    for _ in 0..200 {
        write(&mut second.0, &Viewing::Seen(u32::MAX).encode()).await;
        write(&mut second.0, &Viewing::Broken.encode()).await;
    }
    let start = Instant::now();
    let mut count = 0;
    while start.elapsed() < Duration::from_millis(500) {
        write(&mut second.0, &Viewing::Broken.encode()).await;
        let shot = shot(&mut second.1).await;
        assert!(shot.is_some());
        count += 1;
    }
    assert!(count <= 40, "{count} shots");
    // Does not make sense at all.
    write(&mut second.0, &[9; 40]).await;
    while shot(&mut second.1).await.is_some() {}
    eventually("no viewers", || async {
        anya.core.viewers().await.unwrap().is_empty()
    })
    .await;
    rests(&anya.board).await;

    // Reads nothing: the pictures wait for it no longer than usual.
    let silent = ask(&borya, &good).await;
    eventually("a viewer", || async { anya.board.is_watched() }).await;
    for n in 0..300 {
        anya.board.draw(n);
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    drop(silent);
    eventually("no viewers", || async {
        anya.core.viewers().await.unwrap().is_empty()
    })
    .await;

    // Leaves the room, but would like to go on.
    let mut greedy = ask(&borya, &good).await;
    assert!(shot(&mut greedy.1).await.is_some());
    borya.sit(other, 3).await;
    while shot(&mut greedy.1).await.is_some() {}
    assert_eq!(anya.core.viewers().await.unwrap(), []);
    assert!(!hears(&borya, take).await);
}

/// The one who draws hears a moment later that nobody looks any more.
async fn rests(board: &Board) {
    eventually("a rest", || async { !board.is_watched() }).await;
}

/// Whether sound with this take comes. Forgets what has come before.
async fn hears(stranger: &Stranger, take: u32) -> bool {
    tokio::time::sleep(Duration::from_millis(200)).await;
    let next = || stranger.connection.read_datagram();
    while timeout(Duration::ZERO, next()).await.is_ok() {}
    let listen = async { while Voice::decode(&next().await.unwrap()).unwrap().take != take {} };
    timeout(Duration::from_millis(500), listen).await.is_ok()
}

#[tokio::test(flavor = "multi_thread")]
async fn strange_screens_do_no_harm() {
    let mut all = friends(&["Аня", "Боря"]).await;
    let room = room(&all).await;
    let borya = all.pop().unwrap();
    let anya = &all[0];
    anya.core.join_room(room).await.unwrap();
    let device = borya.core.node().device();
    let mut borya = Stranger::instead_of(borya, &anya.core).await;
    let good = |is_whole| Shot {
        codec: Codecs::H264,
        is_whole,
        at: 5,
        video: vec![0, 0, 0, 1, 0x65, 1, 2, 3],
    };
    let other_codec = Shot {
        codec: Codecs(1 << 9),
        ..good(true)
    };
    let long = (MAX_SHOT_BYTES as u32 + 1).to_le_bytes();
    let mut take = 0;
    for says in [
        vec![],
        vec![vec![0xFF; 100]],
        vec![good(true).encode(), other_codec.encode()],
        // Always broken.
        vec![good(true).encode(); 100],
        // Nothing but the rest of a picture that has never come.
        vec![good(false).encode(); 100],
    ] {
        take += 1;
        borya
            .sit_and_show(room, 1, Screen { take, sound: true })
            .await;
        let mut watching = anya.core.watch(device, None).await.unwrap();
        // Every time that she asks.
        let connection = borya.connection.clone();
        let answers = tokio::spawn(async move {
            while let Ok((mut send, _recv)) = connection.accept_bi().await {
                for says in &says {
                    write(&mut send, says).await;
                }
                let _ = send.write_all(&long).await;
                let _ = send.finish();
                let _ = send.stopped().await;
            }
        });
        let picture = watching.picture();
        let picture = timeout(Duration::from_millis(600), picture).await;
        assert!(!matches!(picture, Ok(Some(_))));
        answers.abort();
    }
    // The sound of a screen that nobody watches.
    borya.talk(take).await;
    assert_eq!(*anya.booth.heard.lock().unwrap(), None);
    assert_eq!(anya.core.node().connected(), [device]);
}

#[tokio::test(flavor = "multi_thread")]
async fn text_is_shown_with_all_its_letters() {
    let (all, _) = cinema(&["Аня", "Боря"], false).await;
    let [anya, borya] = &all[..] else {
        unreachable!()
    };
    let old = screen(borya, anya).await;
    let board = anya.core.screens().await.unwrap().remove(0);
    let plan = Plan {
        look: Look::Sharp,
        lines: 1080,
        fps: 60,
    };
    anya.core.show_screen(&board, plan, false).await.unwrap();
    hears_of_screen(borya, anya, old).await;
    let device = anya.core.node().device();
    let mut watching = borya.core.watch(device, None).await.unwrap();
    sees_number(&mut watching, 0).await;
    let viewers = anya.core.viewers().await.unwrap();
    let Painted { width, fps, .. } = viewers[0].picture.unwrap();
    assert_eq!((width, fps), (640, 30));
}

/// The window may be opened anew before the old one is closed.
#[tokio::test(flavor = "multi_thread")]
async fn second_look_at_a_still_screen_shows_it_too() {
    let (all, _) = cinema(&["Аня", "Боря"], false).await;
    let [anya, borya] = &all[..] else {
        unreachable!()
    };
    let device = anya.core.node().device();
    let mut first = borya.core.watch(device, None).await.unwrap();
    sees_number(&mut first, 0).await;
    // A picture that does not move is repeated, but not for ever.
    tokio::time::sleep(Duration::from_secs(3)).await;
    let mut second = borya.core.watch(device, None).await.unwrap();
    sees_number(&mut second, 0).await;
    ends(&mut first).await;
}

/// A graphics card has only a few encoders, and closing one takes a while.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_leaves_and_comes_back_waits_for_the_old_encoder() {
    let (mut all, room) = cinema(&["Аня", "Боря"], false).await;
    let borya = all.pop().unwrap();
    let anya = &all[0];
    let take = seat(anya, anya).await.unwrap().screen.unwrap().take;
    let mut borya = Stranger::instead_of(borya, &anya.core).await;
    borya.sit(room, 1).await;
    let (codecs, fps) = (Codecs::H264, 0);
    for _ in 0..10 {
        let mut watching = ask(&borya, &Ask::Screen { take, codecs, fps }).await;
        assert!(shot(&mut watching.1).await.unwrap().is_whole);
        drop(watching);
        eventually("no viewers", || async {
            anya.core.viewers().await.unwrap().is_empty()
        })
        .await;
    }
    assert_eq!(anya.board.most_encoders(), 1);
}

/// We would keep all of it for them otherwise, and that is megabytes in a
/// second.
#[tokio::test(flavor = "multi_thread")]
async fn viewer_who_only_pretends_to_see_has_to_go() {
    let (mut all, room) = cinema(&["Аня", "Боря"], false).await;
    let borya = all.pop().unwrap();
    let anya = &all[0];
    anya.board.resize(1280, 720);
    let take = seat(anya, anya).await.unwrap().screen.unwrap().take;
    let mut borya = Stranger::instead_of(borya, &anya.core).await;
    borya.sit(room, 1).await;
    let (codecs, fps) = (Codecs::H264, 0);
    let (mut send, _recv) = ask(&borya, &Ask::Screen { take, codecs, fps }).await;
    eventually("a viewer", || async { anya.board.is_watched() }).await;
    let start = Instant::now();
    for n in 1.. {
        anya.board.draw(n);
        tokio::time::sleep(Duration::from_millis(16)).await;
        write(&mut send, &Viewing::Seen(n).encode()).await;
        // A whole picture is larger.
        write(&mut send, &Viewing::Broken.encode()).await;
        if anya.core.viewers().await.unwrap().is_empty() {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(40), "still there");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn suspended_friend_neither_watches_nor_shows() {
    let (all, _) = cinema(&["Аня", "Боря", "Гена"], false).await;
    let [anya, borya, gena] = &all[..] else {
        unreachable!()
    };
    show(borya, false).await;
    hears_of_screen(gena, borya, None).await;
    let mut his = gena
        .core
        .watch(borya.core.node().device(), None)
        .await
        .unwrap();
    sees_number(&mut his, 0).await;
    let mut ours = borya
        .core
        .watch(anya.core.node().device(), None)
        .await
        .unwrap();
    sees_number(&mut ours, 0).await;
    anya.core.suspend(borya.core.user(), true).await.unwrap();
    ends(&mut his).await;
    ends(&mut ours).await;
    assert_eq!(anya.core.viewers().await.unwrap(), []);
    rests(&anya.board).await;
    let again = gena.core.watch(borya.core.node().device(), None).await;
    assert!(again.is_err());
}
