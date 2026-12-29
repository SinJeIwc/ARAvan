//! One person, several computers.

use aravan_core::Computer;
use aravan_protocol::{DeviceId, Own, ReadMark, Seat, SyncMsg};
use tokio::sync::broadcast::Receiver;

use super::board::Board;
use super::voice::{Booth, Friend, Stranger, friends, room};
use super::*;

/// Nobody explains it to a computer that was cut off: friends stop talking to it.
async fn is_refused(events: &mut Receiver<CoreEvent>) {
    let refused = async { while !matches!(events.recv().await, Ok(CoreEvent::NotWelcome(_))) {} };
    let limit = Duration::from_secs(10);
    tokio::time::timeout(limit, refused).await.expect("refused");
}

/// Borya sits down at one more computer.
async fn another(home: &Home, system: &str, borya: &Core, anya: &Core, others: Others) -> Core {
    let link = borya.device_link().await.unwrap();
    let config = Config {
        computer: system.into(),
        ..home.config(&[anya, borya])
    };
    let words = phrase(borya);
    let another = Core::recover(config, &words, &link, others);
    another.await.unwrap()
}

async fn computers(core: &Core) -> Vec<Computer> {
    core.computers().await.unwrap()
}

async fn events_of(core: &Core) -> usize {
    let me = core.node().device();
    let count = move |journal: &mut Journal| {
        let mut count = 0;
        let mut add = |event: VerifiedEvent, _| count += usize::from(event.content.device == me);
        journal.store().for_each(&mut add).unwrap();
        count
    };
    core.node().journal(count).await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn second_computer_leaves_the_first_alone() {
    let (at_anya, desk, laptop) = (Home::new(), Home::new(), Home::new());
    let anya = at_anya.create().await;
    let first = desk.join(&anya, "Боря").await;
    say(&first, "я дома").await;
    let second = another(&laptop, "Mac", &first, &anya, Others::Kept).await;
    assert_eq!(second.user(), first.user());
    assert_eq!(texts(&second).await, ["я дома"]);

    say(&second, "а теперь в кафе").await;
    eventually("the second message", || async {
        texts(&first).await.len() == 2 && texts(&anya).await.len() == 2
    })
    .await;
    say(&first, "и снова дома").await;
    for core in [&anya, &second] {
        eventually("the third message", || async {
            texts(core).await.len() == 3
        })
        .await;
    }
    assert_eq!(first.standing().await.unwrap(), Standing::Member);
    assert_eq!(anya.people().await.unwrap().len(), 2);
}

/// The person knows what they are writing, wherever it is.
#[tokio::test(flavor = "multi_thread")]
async fn typing_belongs_to_the_person() {
    let (at_anya, desk, laptop) = (Home::new(), Home::new(), Home::new());
    let anya = at_anya.create().await;
    let first = desk.join(&anya, "Боря").await;
    let second = another(&laptop, "Mac", &first, &anya, Others::Kept).await;
    let place = channel(&first).await;
    let writes = vec![(place, first.user())];
    let types = async |core: &Core| core.who_types().await.unwrap();
    // Anya hears both, and Borya hears Anya.
    for _ in 0..3 {
        first.typing(place);
        second.typing(place);
        anya.typing(place);
        eventually("typing", || async { types(&anya).await == writes }).await;
        eventually("Anya types", || async {
            types(&first).await == [(place, anya.user())]
                && types(&second).await == [(place, anya.user())]
        })
        .await;
    }
}

/// The old computer is stolen, and the thief is using it right now.
#[tokio::test(flavor = "multi_thread")]
async fn gone_computer_is_cut_off_at_once() {
    let (at_anya, stolen, new) = (Home::new(), Home::new(), Home::new());
    let anya = at_anya.create().await;
    let old = stolen.join(&anya, "Боря").await;
    let mut events = old.subscribe();
    let borya = another(&new, "Mac", &old, &anya, Others::Gone).await;
    let lost = old.node().device();
    for core in [&anya, &borya] {
        eventually("the end of the old one", || async {
            let is_welcome = move |journal: &mut Journal| journal.is_welcome(&lost);
            !core.node().journal(is_welcome).await.unwrap()
        })
        .await;
    }
    is_refused(&mut events).await;
    let left = computers(&borya).await;
    assert_eq!(left.len(), 1);
    assert!(left[0].is_this);
}

#[tokio::test(flavor = "multi_thread")]
async fn computers_are_listed_with_names_and_days() {
    let (at_anya, desk, laptop) = (Home::new(), Home::new(), Home::new());
    let start = real();
    let anya = at_anya.create().await;
    let mine = computers(&anya).await;
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].name.as_deref(), Some("Windows"));
    assert!(mine[0].is_this && mine[0].is_online);
    assert!((start..=real()).contains(&mine[0].added_ms));

    let first = desk.join(&anya, "Боря").await;
    let second = another(&laptop, "Mac", &first, &anya, Others::Kept).await;
    let (one, other) = (first.node().device(), second.node().device());
    eventually("both of them", || async {
        let known = computers(&first).await.into_iter();
        let known = known.map(|c| (c.device, c.name, c.is_this, c.is_online));
        let expected = [
            (one, Some("Windows".into()), true, true),
            (other, Some("Mac".into()), false, true),
        ];
        known.collect::<Vec<_>>() == expected
    })
    .await;
    // This one comes first.
    assert_eq!(computers(&second).await[0].device, other);
    assert_eq!(computers(&anya).await.len(), 1);

    second.stop().await;
    eventually("the second one is off", || async {
        !computers(&first).await[1].is_online
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cutting_one_off_needs_the_words() {
    let (at_anya, desk, laptop) = (Home::new(), Home::new(), Home::new());
    let anya = at_anya.create().await;
    let first = desk.join(&anya, "Боря").await;
    let second = another(&laptop, "Mac", &first, &anya, Others::Kept).await;
    let old = first.node().device();
    let mut events = first.subscribe();
    let without = second.revoke(old, None).await;
    assert!(matches!(without, Err(CoreError::PhraseNeeded)));
    assert_eq!(computers(&second).await.len(), 2);
    second.revoke(old, Some(&phrase(&first))).await.unwrap();
    assert_eq!(computers(&second).await.len(), 1);
    is_refused(&mut events).await;
}

/// A history of 0.1.0 says nothing about the computer.
#[tokio::test(flavor = "multi_thread")]
async fn name_is_written_once_after_an_update() {
    let home = Home::new();
    let config = |computer: &str| Config {
        computer: computer.into(),
        ..home.config(&[])
    };
    let anya = Core::create(config(""), "Друзья", "Аня").await.unwrap();
    assert_eq!(computers(&anya).await[0].name, None);
    let before = events_of(&anya).await;
    anya.stop().await;
    for _ in 0..2 {
        let anya = Core::open(config("Windows")).await.unwrap().unwrap();
        let name = computers(&anya).await.remove(0).name;
        assert_eq!(name.as_deref(), Some("Windows"));
        assert_eq!(events_of(&anya).await, before + 1);
        anya.stop().await;
    }
}

async fn unread(core: &Core) -> usize {
    let unread = core.unread().await.unwrap();
    unread.values().map(|unread| unread.messages).sum()
}

async fn has(core: &Core, count: usize) {
    eventually("the messages", || async {
        texts(core).await.len() == count
    })
    .await;
}

async fn has_unread(core: &Core, count: usize) {
    eventually("the number of unread messages", || async {
        unread(core).await == count
    })
    .await;
}

/// Long enough for a message that must not come.
async fn a_moment() {
    tokio::time::sleep(Duration::from_millis(300)).await;
}

/// Borya at two computers, who has seen everything, and Anya.
struct Two {
    anya: Core,
    first: Core,
    second: Core,
    at_anya: Home,
    desk: Home,
    laptop: Home,
}

impl Two {
    async fn new() -> Two {
        let (at_anya, desk, laptop) = (Home::new(), Home::new(), Home::new());
        let anya = at_anya.create().await;
        let first = desk.join(&anya, "Боря").await;
        let second = another(&laptop, "Mac", &first, &anya, Others::Kept).await;
        for core in [&anya, &first, &second] {
            eventually("connections", || async {
                core.node().connected().len() == 2
            })
            .await;
        }
        Two {
            anya,
            first,
            second,
            at_anya,
            desk,
            laptop,
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn read_here_is_read_there() {
    let two = Two::new().await;
    let mut events = two.second.subscribe();
    for text in ["раз", "два"] {
        say(&two.anya, text).await;
    }
    say(&two.first, "вижу").await;
    for core in [&two.first, &two.second] {
        has(core, 3).await;
        assert_eq!(unread(core).await, 2);
    }
    let place = channel(&two.first).await;
    two.first.mark_read(place).await.unwrap();
    has_unread(&two.second, 0).await;
    let is_told = async { while !matches!(events.recv().await, Ok(CoreEvent::Read)) {} };
    let limit = Duration::from_secs(10);
    tokio::time::timeout(limit, is_told).await.expect("told");

    say(&two.anya, "три").await;
    has_unread(&two.first, 1).await;
    has_unread(&two.second, 1).await;
    two.second.mark_read(place).await.unwrap();
    has_unread(&two.first, 0).await;
    assert_eq!(unread(&two.anya).await, 1, "Anya reads for herself");
}

/// To a computer that has just come nothing old is news, but that does not mean
/// that the person has read it.
#[tokio::test(flavor = "multi_thread")]
async fn coming_in_on_another_computer_reads_nothing() {
    let (at_anya, desk, laptop) = (Home::new(), Home::new(), Home::new());
    let anya = at_anya.create().await;
    let first = desk.join(&anya, "Боря").await;
    for text in ["раз", "два", "три"] {
        say(&anya, text).await;
    }
    has_unread(&first, 3).await;
    let second = another(&laptop, "Mac", &first, &anya, Others::Kept).await;
    assert_eq!(unread(&second).await, 0);
    a_moment().await;
    assert_eq!(unread(&first).await, 3);
    // It remembers that later as well.
    second.stop().await;
    let second = laptop.open(&[&anya, &first]).await;
    eventually("the connection", || async {
        second.node().connected().len() == 2
    })
    .await;
    a_moment().await;
    assert_eq!((unread(&first).await, unread(&second).await), (3, 0));

    second.mark_read(channel(&second).await).await.unwrap();
    has_unread(&first, 0).await;
}

/// Vera has written it in a train, and it comes hours later.
#[tokio::test(flavor = "multi_thread")]
async fn mark_does_not_hide_what_nobody_has_read() {
    let two = Two::new().await;
    let at_vera = Home::new();
    let vera = at_vera.join(&two.anya, "Вера").await;
    has(&vera, 0).await;
    vera.stop().await;
    let vera = at_vera.open(&[]).await;
    say(&vera, "еду домой").await;
    vera.stop().await;

    say(&two.anya, "где Вера?").await;
    has_unread(&two.first, 1).await;
    has_unread(&two.second, 1).await;
    let place = channel(&two.first).await;
    two.first.mark_read(place).await.unwrap();
    has_unread(&two.second, 0).await;

    // Only the laptop is on when it comes.
    two.first.stop().await;
    let _vera = at_vera.open(&[&two.anya, &two.second]).await;
    has_unread(&two.second, 1).await;
    let first = two.desk.open(&[&two.anya, &two.second]).await;
    has_unread(&first, 1).await;
    a_moment().await;
    assert_eq!((unread(&first).await, unread(&two.second).await), (1, 1));
    first.mark_read(place).await.unwrap();
    has_unread(&two.second, 0).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn mark_waits_for_the_messages() {
    let two = Two::new().await;
    two.second.stop().await;
    for text in ["раз", "два", "три"] {
        say(&two.anya, text).await;
    }
    has(&two.first, 3).await;
    let place = channel(&two.first).await;
    two.first.mark_read(place).await.unwrap();
    let second = two.laptop.open(&[&two.anya, &two.first]).await;
    has(&second, 3).await;
    has_unread(&second, 0).await;
}

/// The first computer was off when the second one came, and there is no friend
/// to tell about it. So it hears the news before it knows whose they are.
#[tokio::test(flavor = "multi_thread")]
async fn news_from_an_unknown_computer_wait_until_it_is_known() {
    let (at_anya, desk, laptop) = (Home::new(), Home::new(), Home::new());
    let anya = at_anya.create().await;
    let first = desk.join(&anya, "Боря").await;
    let (words, link) = (phrase(&first), anya.device_link().await.unwrap());
    first.stop().await;
    let second = Core::recover(laptop.config(&[&anya]), &words, &link, Others::Kept);
    let second = second.await.unwrap();
    say(&anya, "раз").await;
    has(&second, 1).await;
    let place = channel(&second).await;
    second.mark_read(place).await.unwrap();
    anya.stop().await;
    second.stop().await;

    let first = desk.open(&[]).await;
    let second = laptop.open(&[&first]).await;
    second.set_used(true);
    has(&first, 1).await;
    has_unread(&first, 0).await;
    eventually("the news", || async { first.is_used_elsewhere() }).await;
}

/// Everything about reading that has come within a moment.
async fn marks(stranger: &mut Stranger) -> Vec<ReadMark> {
    let mut marks = vec![];
    let wait = Duration::from_millis(300);
    while let Ok(message) = tokio::time::timeout(wait, stranger.hear()).await {
        if let SyncMsg::Own(own) = message {
            marks.extend(own.read);
        }
    }
    marks
}

#[tokio::test(flavor = "multi_thread")]
async fn marks_do_not_go_round_in_circles() {
    let two = Two::new().await;
    say(&two.anya, "раз").await;
    has(&two.first, 1).await;
    let place = channel(&two.first).await;
    let mut second = Stranger::at(two.second, &two.laptop, &two.first).await;
    marks(&mut second).await;
    two.first.mark_read(place).await.unwrap();
    let told = marks(&mut second).await;
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].channel, place);
    let read = told;
    let is_used = false;
    second.say(&SyncMsg::Own(Own { is_used, read })).await;
    assert_eq!(marks(&mut second).await, []);
    two.first.mark_read(place).await.unwrap();
    assert_eq!(marks(&mut second).await, [], "nothing new");
}

#[tokio::test(flavor = "multi_thread")]
async fn marks_are_only_for_the_own_computers() {
    let two = Two::new().await;
    say(&two.second, "раз").await;
    say(&two.anya, "два").await;
    has(&two.first, 2).await;
    let place = channel(&two.first).await;
    let last = messages(&two.first).await.pop().unwrap();
    let mut anya = Stranger::at(two.anya, &two.at_anya, &two.first).await;
    let read = vec![ReadMark {
        channel: place,
        until: (last.at, last.id),
    }];
    let is_used = true;
    anya.say(&SyncMsg::Own(Own { is_used, read })).await;
    assert_eq!(marks(&mut anya).await, []);
    assert_eq!(unread(&two.first).await, 1, "Anya has said she read it");
    assert!(!two.first.is_used_elsewhere());
    two.first.mark_read(place).await.unwrap();
    two.first.set_used(true);
    assert_eq!(marks(&mut anya).await, []);
}

#[tokio::test(flavor = "multi_thread")]
async fn other_computer_knows_which_one_is_used() {
    let two = Two::new().await;
    assert!(!two.second.is_used_elsewhere());
    two.first.set_used(true);
    eventually("the news", || async { two.second.is_used_elsewhere() }).await;
    assert!(!two.first.is_used_elsewhere());
    assert!(!two.anya.is_used_elsewhere());
    two.first.set_used(false);
    eventually("the end of it", || async {
        !two.second.is_used_elsewhere()
    })
    .await;
    two.first.set_used(true);
    eventually("the news", || async { two.second.is_used_elsewhere() }).await;
    two.first.stop().await;
    eventually("the first one is off", || async {
        !two.second.is_used_elsewhere()
    })
    .await;
}

/// Borya goes to another computer with this clock.
async fn at_another(friends: &[Friend], clock: fn() -> u64) -> Friend {
    let (home, booth, board) = (Home::new(), Booth::default(), Board::new(640, 360));
    let known: Vec<_> = friends.iter().map(|friend| &friend.core).collect();
    let mut config = voice::config(&home, &booth, &board, &known);
    config.net.now_ms = clock;
    let borya = &friends[1].core;
    let (link, words) = (borya.device_link().await.unwrap(), phrase(borya));
    let core = Core::recover(config, &words, &link, Others::Kept);
    let core = core.await.unwrap();
    eventually("connections", || async {
        core.node().connected().len() == friends.len()
    })
    .await;
    Friend {
        core,
        booth,
        board,
        home,
    }
}

async fn only_seat_is_at(who: &Friend, device: DeviceId) {
    eventually("one seat", || async {
        let seated = who.core.rooms().await.unwrap();
        let devices: Vec<_> = seated.iter().map(|seated| seated.device).collect();
        devices == [device]
    })
    .await;
}

async fn is_taken_over(events: &mut Receiver<CoreEvent>) {
    let taken = |event: &CoreEvent| matches!(event, CoreEvent::RoomTakenOver).then_some(());
    voice::heard(events, taken).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn second_computer_takes_the_seat() {
    let all = friends(&["Аня", "Боря"]).await;
    let room = room(&all).await;
    let second = at_another(&all, || real() - 30_000).await;
    let [anya, first] = &all[..] else {
        unreachable!()
    };
    let mut events = first.core.subscribe();
    first.core.join_room(room).await.unwrap();
    screen::show(first, false).await;
    // The clock of the second one is behind. Before it has heard of the first
    // one, it could not know that it is the later one.
    for friend in [anya, &second] {
        only_seat_is_at(friend, first.core.node().device()).await;
    }

    second.core.join_room(room).await.unwrap();
    is_taken_over(&mut events).await;
    for friend in [anya, first, &second] {
        only_seat_is_at(friend, second.core.node().device()).await;
    }
    assert_eq!(first.booth.open.load(SeqCst), 0);
    a_moment().await;
    only_seat_is_at(anya, second.core.node().device()).await;

    // And back again.
    let mut events = second.core.subscribe();
    first.core.join_room(room).await.unwrap();
    is_taken_over(&mut events).await;
    for friend in [anya, first, &second] {
        only_seat_is_at(friend, first.core.node().device()).await;
    }
}

/// Where the friend says they are now.
async fn seat_of(stranger: &mut Stranger) -> Option<Seat> {
    let mut seat = None;
    let wait = Duration::from_millis(300);
    while let Ok(message) = tokio::time::timeout(wait, stranger.hear()).await {
        if let SyncMsg::Presence(presence) = message {
            seat = presence.room;
        }
    }
    seat
}

/// They did not see each other while Borya was sitting down.
#[tokio::test(flavor = "multi_thread")]
async fn two_own_computers_meet_and_one_leaves_the_room() {
    let all = friends(&["Аня", "Боря"]).await;
    let (room, other) = (room(&all).await, room(&all).await);
    let second = at_another(&all, real).await;
    let [_, first] = &all[..] else { unreachable!() };
    let (own, theirs) = (first.core.node().device(), second.core.node().device());
    let mut second = Stranger::instead_of(second, &first.core).await;
    let start = real();
    first.core.join_room(room).await.unwrap();
    let mut events = first.core.subscribe();

    second.sit_since(room, start - 1).await;
    let is_in = async || {
        let seated = first.core.rooms().await.unwrap();
        seated.iter().any(|seated| seated.device == own)
    };
    assert!(is_in().await, "the other one was there earlier");
    second.sit_since(other, real() + 1).await;
    is_taken_over(&mut events).await;
    assert!(!is_in().await);

    // Whoever comes last is later in any case, and at the same moment the
    // number of the device decides.
    first.core.join_room(room).await.unwrap();
    assert!(is_in().await);
    let seat = seat_of(&mut second).await.unwrap();
    second.sit_since(room, seat.since_ms).await;
    assert_eq!(is_in().await, own > theirs);
}

#[tokio::test(flavor = "multi_thread")]
async fn another_microphone_does_not_take_the_seat_back() {
    let all = friends(&["Аня", "Боря"]).await;
    let room = room(&all).await;
    let second = at_another(&all, real).await;
    let first = &all[1];
    let mut second = Stranger::instead_of(second, &first.core).await;
    first.core.join_room(room).await.unwrap();
    let before = seat_of(&mut second).await.unwrap();
    let mut settings = first.core.voice_settings().await.unwrap();
    settings.microphone = Some("Старый микрофон".into());
    first.core.set_voice_settings(settings).await.unwrap();
    let after = seat_of(&mut second).await.unwrap();
    assert_ne!(after.take, before.take);
    assert_eq!(after.since_ms, before.since_ms);
    second.sit_since(room, after.since_ms + 1).await;
    assert_eq!(seat_of(&mut second).await, None);
}
