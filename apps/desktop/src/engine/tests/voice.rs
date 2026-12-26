//! Voice rooms, as the window sees them.

use aravan_ui::link::{Seat, Voice};

use super::*;

async fn voice(link: &mut Link) -> Voice {
    hear(link, |update| match update {
        Update::Voice(voice) => Some(voice),
        _ => None,
    })
    .await
}

/// Waits until the rooms look like this.
async fn sees(link: &mut Link, mut is: impl FnMut(&Voice) -> bool) -> Voice {
    loop {
        let voice = voice(link).await;
        if is(&voice) {
            return voice;
        }
    }
}

fn seat_of<'a>(voice: &'a Voice, friend: &Core) -> Option<&'a Seat> {
    let mut seats = voice.seats.iter();
    seats.find(|seat| seat.user == friend.user())
}

/// Borya has made a voice room, and Anya knows about it.
async fn room(link: &mut Link, borya: &Core) -> ChannelId {
    let room = borya.add_channel("болталка", ChannelKind::Voice);
    let room = room.await.unwrap();
    while !group(link).await.rooms.iter().any(|known| known.id == room) {}
    room
}

/// What a friend sees may come a little later.
async fn eventually(what: &str, mut is: impl AsyncFnMut() -> bool) {
    let wait = async {
        while !is().await {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    assert!(timeout(PATIENCE, wait).await.is_ok(), "never: {what}");
}

async fn is_there(at: &Core, muted: bool) -> bool {
    let seated = at.rooms().await.unwrap();
    let mut others = seated.iter().filter(|seated| seated.user != at.user());
    others.any(|seated| seated.muted == muted)
}

#[tokio::test(flavor = "multi_thread")]
async fn rooms_are_not_channels() {
    let home = Home::new();
    let program = start(&home, &[]);
    let mut link = program.engine.attach();
    create(&link);
    let before = group(&mut link).await;
    assert!(before.rooms.is_empty());
    order(&link, Command::AddRoom("болталка".into()));
    let after = loop {
        let update = link.updates.recv().await.unwrap();
        assert!(
            !matches!(update, Update::Show(_)),
            "there is nothing to read"
        );
        if let Update::Group(group) = update
            && !group.rooms.is_empty()
        {
            break group;
        }
    };
    assert_eq!(after.rooms[0].name, "болталка");
    assert!(after.channels == before.channels);
}

#[tokio::test(flavor = "multi_thread")]
async fn friends_are_seen_in_a_room() {
    let home = Home::new();
    let (_program, mut link, borya, _) = two_friends(&home).await;
    let room = room(&mut link, &borya).await;
    borya.join_room(room).await.unwrap();
    let voice = sees(&mut link, |voice| seat_of(voice, &borya).is_some()).await;
    let seat = seat_of(&voice, &borya).unwrap();
    assert!(seat.room == room && !seat.muted && !seat.deaf && seat.shows.is_none());
    assert!(voice.own().is_none(), "we have not come yet");
    borya.set_deaf(true);
    sees(&mut link, |voice| {
        seat_of(voice, &borya).is_some_and(|seat| seat.deaf)
    })
    .await;
    borya.leave_room().await;
    sees(&mut link, |voice| voice.seats.is_empty()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn person_enters_mutes_and_leaves() {
    let home = Home::new();
    let (_program, mut link, borya, _) = two_friends(&home).await;
    let room = room(&mut link, &borya).await;
    let quiet = |muted, deaf| Command::Hush { muted, deaf };
    // Before the room, so that nobody hears the first word.
    order(&link, quiet(true, false));
    let told = sees(&mut link, |voice| voice.muted).await;
    assert!(!told.deaf && told.seats.is_empty());
    order(&link, Command::Enter(room));
    let told = sees(&mut link, |voice| voice.own().is_some()).await;
    let own = told.own().unwrap();
    assert!(own.room == room && own.muted);
    eventually("Anya is muted", async || is_there(&borya, true).await).await;
    order(&link, quiet(false, false));
    let told = sees(&mut link, |voice| !voice.muted).await;
    assert!(!told.own().unwrap().muted);
    eventually("Anya can speak", async || is_there(&borya, false).await).await;
    order(&link, Command::Leave);
    sees(&mut link, |voice| voice.own().is_none()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn closed_window_does_not_end_the_call() {
    let home = Home::new();
    let (program, mut link, borya, _) = two_friends(&home).await;
    let room = room(&mut link, &borya).await;
    order(
        &link,
        Command::Hush {
            muted: true,
            deaf: false,
        },
    );
    order(&link, Command::Enter(room));
    eventually("Anya has come", async || is_there(&borya, true).await).await;
    drop(link);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(is_there(&borya, true).await);
    let mut link = program.engine.attach();
    let voice = voice(&mut link).await;
    assert!(voice.muted && voice.own().is_some_and(|own| own.room == room));
}
