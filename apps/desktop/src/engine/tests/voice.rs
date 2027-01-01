//! Voice rooms, as the window sees them.

use aravan_core::sound::{Choice, Devices, Line, Trouble};
use aravan_protocol::{ChannelLook, DeviceId};
use aravan_ui::link::{Seat, Sound, SoundChange, TalkKey, Trial, Voice};

use super::*;
use crate::fingers::{ESCAPE, name};

pub async fn voice(link: &mut Link) -> Voice {
    hear(link, |update| match update {
        Update::Voice(voice) => Some(voice),
        _ => None,
    })
    .await
}

/// Waits until the rooms look like this.
pub async fn sees(link: &mut Link, mut is: impl FnMut(&Voice) -> bool) -> Voice {
    loop {
        let voice = voice(link).await;
        if is(&voice) {
            return voice;
        }
    }
}

pub fn seat_of<'a>(voice: &'a Voice, friend: &Core) -> Option<&'a Seat> {
    let mut seats = voice.seats.iter();
    seats.find(|seat| seat.user == friend.user())
}

/// Borya has made a voice room, and Anya knows about it.
pub async fn room(link: &mut Link, borya: &Core) -> ChannelId {
    let room = borya.add_channel("болталка", ChannelKind::Voice, ChannelLook::default());
    let room = room.await.unwrap();
    while !group(link).await.rooms.iter().any(|known| known.id == room) {}
    room
}

/// What a friend sees may come a little later.
pub async fn eventually(what: &str, mut is: impl AsyncFnMut() -> bool) {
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
    order(&link, new_channel("болталка", true));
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

#[path = "../../../../../crates/media/tests/common/mod.rs"]
mod speech;

/// A microphone in front of which somebody always talks.
struct Talker;

impl aravan_core::sound::Sound for Talker {
    fn devices(&self) -> Devices {
        Devices {
            microphones: vec!["Старый микрофон".into()],
            speakers: vec!["Колонки".into()],
        }
    }

    fn open(&self, _: Choice, mut line: Line) -> Box<dyn Send + Sync> {
        let open = Arc::new(());
        let is_open = Arc::downgrade(&open);
        std::thread::spawn(move || {
            let mut voice = speech::Voice::new(150.0);
            let start = std::time::Instant::now();
            for tick in 0.. {
                if is_open.strong_count() == 0 {
                    return;
                }
                (line.heard)(&voice.tick());
                (line.next)();
                let due = start + Duration::from_millis(10) * tick;
                std::thread::sleep(due.saturating_duration_since(std::time::Instant::now()));
            }
        });
        Box::new(open)
    }
}

/// Counts who has opened it.
#[derive(Default)]
struct Listener(Arc<()>);

impl Listener {
    fn is_open(&self) -> bool {
        Arc::strong_count(&self.0) > 1
    }
}

impl aravan_core::sound::Sound for Listener {
    fn devices(&self) -> Devices {
        Devices::default()
    }

    fn open(&self, _: Choice, _: Line) -> Box<dyn Send + Sync> {
        Box::new(self.0.clone())
    }
}

/// Whether we hear this friend. Between the words nobody hears them.
async fn hears(at: &Core, friend: UserId) -> bool {
    let seated = at.rooms().await.unwrap();
    let mut seats = seated.iter().filter(|seated| seated.user == friend);
    let device = seats.next().unwrap().device;
    let start = tokio::time::Instant::now();
    while start.elapsed() < Duration::from_millis(1200) {
        let loudness = at.loudness();
        if loudness
            .iter()
            .any(|(who, loud)| *who == device && *loud > 0.5)
        {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    false
}

/// Everyone sits in a room, and Anya wants to hold a key to talk.
async fn talk_by_key(home: &Home, hand: &Arc<Hand>) -> (Program, Link, Core, UserId) {
    let gear = Gear {
        sound: Arc::new(Talker),
        hand: hand.clone(),
        ..Gear::default()
    };
    let (program, mut link, borya, _) = friends_with(home, gear).await;
    let room = room(&mut link, &borya).await;
    let me = borya.people().await.unwrap();
    let me = me.iter().find(|person| person.user != borya.user());
    let me = me.unwrap().user;
    choose_by_key(&link);
    order(&link, Command::Enter(room));
    borya.join_room(room).await.unwrap();
    eventually("Anya has come", async || is_there(&borya, false).await).await;
    (program, link, borya, me)
}

fn choose_by_key(link: &Link) {
    let all = [
        SoundChange::Echo(false),
        SoundChange::Noise(false),
        SoundChange::Gain(false),
        SoundChange::HoldToTalk(true),
        SoundChange::Volume(150),
        SoundChange::Threshold(5),
        SoundChange::Speakers(Some("Колонки".into())),
        SoundChange::Fps(120),
    ];
    for change in all {
        order(link, Command::Sound(change));
    }
}

fn by_key() -> Sound {
    Sound {
        echo: false,
        noise: false,
        gain: false,
        music: false,
        hold_to_talk: true,
        volume: 150,
        threshold: 5,
        microphone: None,
        speakers: Some("Колонки".into()),
        fps: 120,
    }
}

async fn key(link: &mut Link) -> TalkKey {
    hear(link, |update| match update {
        Update::Sound { key, .. } => Some(key),
        _ => None,
    })
    .await
}

/// Skips what was before the key had this name.
async fn key_is(link: &mut Link, expected: TalkKey) {
    while key(link).await != expected {}
}

async fn choose(link: &mut Link, hand: &Hand, key: u8) {
    order(link, Command::ChooseKey(true));
    key_is(link, TalkKey::Waiting).await;
    hand.press(key);
    key_is(link, TalkKey::Named(name(key).unwrap())).await;
    hand.release(key);
}

async fn loud(link: &mut Link) -> Vec<(DeviceId, f32)> {
    hear(link, |update| match update {
        Update::Loud(loud) => Some(loud),
        _ => None,
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn loud_friend_is_heard_of_and_silence_is_told_once() {
    let home = Home::new();
    let (_program, mut link, borya, me) = talk_by_key(&home, &Arc::default()).await;
    let (own, friend) = loop {
        let loud = loud(&mut link).await;
        if let [(own, mine), (friend, theirs)] = loud[..] {
            assert!(mine == 0.0, "our microphone is closed");
            if theirs > 0.4 {
                break (own, friend);
            }
        }
    };
    assert!(own != friend && friend == borya.node().device());
    assert!(!hears(&borya, me).await);
    borya.set_muted(true);
    sees(&mut link, |voice| voice.seats.iter().any(|seat| seat.muted)).await;
    let is_quiet = |loud: &Vec<(_, f32)>| loud.iter().all(|(_, loud)| *loud == 0.0);
    let mut last = None;
    // The last word is on its way, and a busy computer is slow to send it.
    for _ in 0..25 {
        tokio::time::sleep(Duration::from_millis(700)).await;
        while let Ok(update) = link.updates.try_recv() {
            if let Update::Loud(loud) = update {
                last = Some(loud);
            }
        }
        if last.as_ref().is_none_or(is_quiet) {
            break;
        }
    }
    assert!(last.as_ref().is_none_or(is_quiet));
    tokio::time::sleep(Duration::from_millis(400)).await;
    while let Ok(update) = link.updates.try_recv() {
        assert!(!matches!(update, Update::Loud(_)), "nothing has changed");
    }
    order(&link, Command::Leave);
    assert!(loud(&mut link).await.is_empty());
}

async fn trial(link: &mut Link) -> Trial {
    hear(link, |update| match update {
        Update::Trial(trial) => Some(trial),
        _ => None,
    })
    .await
}

async fn level(link: &mut Link) -> Option<f32> {
    hear(link, |update| match update {
        Update::Level(level) => Some(level),
        _ => None,
    })
    .await
}

/// Someone who has a group, but no friends in it yet.
async fn alone(home: &Home, sound: Arc<dyn aravan_core::sound::Sound>) -> (Program, Link) {
    let config = Config {
        sound,
        ..home.config(&[])
    };
    let program = start_with(config, home, Arc::default());
    let mut link = program.engine.attach();
    create(&link);
    group(&mut link).await;
    (program, link)
}

#[tokio::test(flavor = "multi_thread")]
async fn person_listens_to_themselves() {
    let home = Home::new();
    let (_program, mut link) = alone(&home, Arc::new(Talker)).await;
    order(&link, Command::BeginTrial);
    assert!(trial(&mut link).await == Trial::Waking);
    assert!(trial(&mut link).await == Trial::Speak(5));
    assert!(trial(&mut link).await == Trial::Speak(4));
    while level(&mut link).await < Some(0.5) {}
    order(&link, Command::ListenToTrial);
    while trial(&mut link).await != Trial::Listen {}
    assert!(trial(&mut link).await == Trial::Off, "it ends by itself");
    while level(&mut link).await.is_some() {}

    // Nobody hears a voice as quiet as this.
    order(&link, Command::Sound(SoundChange::Threshold(100)));
    order(&link, Command::Sound(SoundChange::Volume(10)));
    order(&link, Command::Sound(SoundChange::Gain(false)));
    order(&link, Command::BeginTrial);
    while !matches!(trial(&mut link).await, Trial::Speak(4)) {}
    order(&link, Command::ListenToTrial);
    assert!(trial(&mut link).await == Trial::Unheard);
    while level(&mut link).await.is_some() {}
    order(&link, Command::Sound(SoundChange::Threshold(0)));
    order(&link, Command::BeginTrial);
    assert!(trial(&mut link).await == Trial::Waking);
    order(&link, Command::EndTrial);
    while trial(&mut link).await != Trial::Off {}
}

#[tokio::test(flavor = "multi_thread")]
async fn trial_does_not_outlive_its_window() {
    let home = Home::new();
    let booth = Arc::new(Listener::default());
    let (_program, link) = alone(&home, booth.clone()).await;
    order(&link, Command::BeginTrial);
    eventually("the microphone is open", async || booth.is_open()).await;
    drop(link);
    eventually("the microphone is closed", async || !booth.is_open()).await;
}

/// Fails as soon as it is opened.
struct Broken;

impl aravan_core::sound::Sound for Broken {
    fn devices(&self) -> Devices {
        Devices::default()
    }

    fn open(&self, _: Choice, line: Line) -> Box<dyn Send + Sync> {
        (line.trouble)(Trouble::Microphone("занят".into()));
        Box::new(())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_waits_for_a_broken_microphone() {
    let home = Home::new();
    let (_program, mut link) = alone(&home, Arc::new(Broken)).await;
    for _ in 0..2 {
        order(&link, Command::BeginTrial);
        assert!(trial(&mut link).await == Trial::Waking);
        let (mut why, mut is_over) = (None, false);
        while why.is_none() || !is_over {
            hear(&mut link, |update| {
                match update {
                    Update::Trouble(text) => why = Some(text),
                    Update::Trial(trial) => is_over = trial == Trial::Off,
                    _ => return None,
                }
                Some(())
            })
            .await;
        }
        assert!(why.unwrap().starts_with("Микрофон не работает"));
    }
}

/// The microphone is busy, and the button in the window may be a little late.
#[tokio::test(flavor = "multi_thread")]
async fn trial_makes_way_for_a_room() {
    let home = Home::new();
    let gear = Gear {
        sound: Arc::new(Talker),
        ..Gear::default()
    };
    let (_program, mut link, borya, _) = friends_with(&home, gear).await;
    let room = room(&mut link, &borya).await;
    order(&link, Command::BeginTrial);
    while !matches!(trial(&mut link).await, Trial::Speak(_)) {}
    order(&link, Command::Enter(room));
    sees(&mut link, |voice| voice.own().is_some()).await;
    while trial(&mut link).await != Trial::Off {}
    while level(&mut link).await < Some(0.5) {}
    order(&link, Command::BeginTrial);
    assert!(trial(&mut link).await == Trial::Waking);
    assert!(trial(&mut link).await == Trial::Off);
    order(&link, Command::Leave);
    while level(&mut link).await.is_some() {}
}

#[tokio::test(flavor = "multi_thread")]
async fn sound_settings_are_kept() {
    let home = Home::new();
    let program = start(&home, &[]);
    let mut link = program.engine.attach();
    create(&link);
    let sound = |update| match update {
        Update::Sound { chosen, key } => Some((chosen, key)),
        _ => None,
    };
    let (chosen, key) = hear(&mut link, sound).await;
    assert!(chosen.echo && !chosen.hold_to_talk && key == TalkKey::Unset);
    choose_by_key(&link);
    while hear(&mut link, sound).await.0 != by_key() {}
    program.engine.stop();
    let program = start(&home, &[]);
    let mut link = program.engine.attach();
    assert!(hear(&mut link, sound).await.0 == by_key());
}

#[tokio::test(flavor = "multi_thread")]
async fn last_choice_is_the_one_that_is_told() {
    let home = Home::new();
    let program = start(&home, &[]);
    let mut link = program.engine.attach();
    create(&link);
    let sound = |update| match update {
        Update::Sound { chosen, .. } => Some(chosen),
        _ => None,
    };
    let before = hear(&mut link, sound).await;
    // Told in between, it would turn back a switch that was moved just now.
    choose_by_key(&link);
    assert!(before != by_key());
    assert!(hear(&mut link, sound).await == by_key());
}

#[tokio::test(flavor = "multi_thread")]
async fn devices_are_named_when_asked() {
    let home = Home::new();
    let gear = Gear {
        sound: Arc::new(Talker),
        ..Gear::default()
    };
    let (_program, mut link, ..) = friends_with(&home, gear).await;
    order(&link, Command::AskDevices);
    let devices = hear(&mut link, |update| match update {
        Update::Devices(devices) => Some(devices),
        _ => None,
    });
    let devices = devices.await;
    assert_eq!(devices.microphones, ["Старый микрофон"]);
    assert_eq!(devices.speakers, ["Колонки"]);
}

/// Nobody has put anything in the folder yet, and the window is told so
/// rather than left waiting. What the folder may hold is the business of
/// `engine::sounds`, which has its own tests.
#[tokio::test(flavor = "multi_thread")]
async fn an_empty_soundboard_is_an_answer_too() {
    let home = Home::new();
    let (_program, mut link, ..) = two_friends(&home).await;
    order(&link, Command::AskSounds);
    let sounds = hear(&mut link, |update| match update {
        Update::Sounds(sounds) => Some(sounds),
        _ => None,
    });
    assert!(sounds.await.is_empty());
}

/// A sound outside of a room goes nowhere, and that is not a reason to fall
/// over: the window may ask while nobody is sitting anywhere.
#[tokio::test(flavor = "multi_thread")]
async fn a_sound_without_a_room_changes_nothing() {
    let home = Home::new();
    let (_program, mut link, ..) = two_friends(&home).await;
    order(&link, Command::PlaySound("horn".into()));
    order(&link, Command::AskSounds);
    let sounds = hear(&mut link, |update| match update {
        Update::Sounds(sounds) => Some(sounds),
        _ => None,
    });
    assert!(sounds.await.is_empty(), "it is still answering us");
}

#[tokio::test(flavor = "multi_thread")]
async fn talk_key_opens_the_microphone_only_while_it_is_held() {
    let (home, hand) = (Home::new(), Arc::<Hand>::default());
    let (program, mut link, borya, me) = talk_by_key(&home, &hand).await;
    choose(&mut link, &hand, b'V').await;
    eventually("silence", async || !hears(&borya, me).await).await;
    hand.press(b'V');
    eventually("Anya is heard", async || hears(&borya, me).await).await;
    hand.press(b'B');
    hand.release(b'V');
    eventually("silence", async || !hears(&borya, me).await).await;
    // The game is in front, and there is no window at all.
    drop(link);
    hand.press(b'V');
    eventually("Anya is heard", async || hears(&borya, me).await).await;
    program.engine.stop();
}

#[tokio::test(flavor = "multi_thread")]
async fn key_is_chosen_by_pressing_it() {
    let (home, hand) = (Home::new(), Arc::<Hand>::default());
    let program = start_with(home.config(&[]), &home, hand.clone());
    let mut link = program.engine.attach();
    create(&link);
    assert!(key(&mut link).await == TalkKey::Unset);
    // It was down before the question.
    hand.press(b'A');
    choose(&mut link, &hand, 0x7c).await;
    order(&link, Command::ChooseKey(true));
    key_is(&mut link, TalkKey::Waiting).await;
    hand.press(ESCAPE);
    key_is(&mut link, TalkKey::Named("F13".into())).await;
    hand.release(ESCAPE);
    // The person has closed the settings.
    order(&link, Command::ChooseKey(true));
    order(&link, Command::ChooseKey(false));
    key_is(&mut link, TalkKey::Waiting).await;
    key_is(&mut link, TalkKey::Named("F13".into())).await;
    hand.release(b'A');
    hand.press(b'A');
    program.engine.stop();
    let program = start_with(home.config(&[]), &home, hand.clone());
    let mut link = program.engine.attach();
    assert!(key(&mut link).await == TalkKey::Named("F13".into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn impatient_person_is_asked_once() {
    let (home, hand) = (Home::new(), Arc::<Hand>::default());
    let program = start_with(home.config(&[]), &home, hand.clone());
    let mut link = program.engine.attach();
    create(&link);
    assert!(key(&mut link).await == TalkKey::Unset);
    order(&link, Command::ChooseKey(true));
    order(&link, Command::ChooseKey(true));
    key_is(&mut link, TalkKey::Waiting).await;
    key_is(&mut link, TalkKey::Waiting).await;
    hand.press(b'Q');
    key_is(&mut link, TalkKey::Named("Q".into())).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn button_and_key_are_held_together() {
    let (home, hand) = (Home::new(), Arc::<Hand>::default());
    let (_program, mut link, borya, me) = talk_by_key(&home, &hand).await;
    choose(&mut link, &hand, b'V').await;
    order(&link, Command::Talk(true));
    eventually("the button works", async || hears(&borya, me).await).await;
    hand.press(b'V');
    tokio::time::sleep(Duration::from_millis(100)).await;
    order(&link, Command::Talk(false));
    tokio::time::sleep(Duration::from_millis(500)).await;
    // On a busy computer the voice may stop for a moment.
    eventually("the key is still down", async || hears(&borya, me).await).await;
    hand.release(b'V');
    eventually("silence", async || !hears(&borya, me).await).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn closed_window_lets_the_button_go() {
    let home = Home::new();
    let (_program, link, borya, me) = talk_by_key(&home, &Arc::default()).await;
    order(&link, Command::Talk(true));
    eventually("the button works", async || hears(&borya, me).await).await;
    drop(link);
    eventually("silence", async || !hears(&borya, me).await).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn damaged_key_file_means_no_key() {
    for damaged in ["", "V", "27", "1", "300", "-5", "86 86"] {
        let home = Home::new();
        std::fs::write(home.dir.path().join("talk-key"), damaged).unwrap();
        let program = start(&home, &[]);
        let mut link = program.engine.attach();
        create(&link);
        assert!(key(&mut link).await == TalkKey::Unset, "{damaged:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn hidden_keys_cannot_be_chosen() {
    let home = Home::new();
    let hand = Hand {
        is_hidden: true,
        ..Hand::default()
    };
    let program = start_with(home.config(&[]), &home, Arc::new(hand));
    let mut link = program.engine.attach();
    create(&link);
    assert!(key(&mut link).await == TalkKey::Impossible);
    order(&link, Command::ChooseKey(true));
    assert!(key(&mut link).await == TalkKey::Impossible);
}

#[tokio::test(flavor = "multi_thread")]
async fn volume_of_a_friend_is_kept() {
    let home = Home::new();
    let (program, link, borya, _) = two_friends(&home).await;
    let friend = borya.user();
    let volume = 0.25;
    order(&link, Command::Volume { friend, volume });
    let mut link = program.engine.attach();
    let volumes = hear(&mut link, |update| match update {
        Update::Volumes(volumes) => Some(volumes),
        _ => None,
    });
    assert_eq!(volumes.await.get(&friend), Some(&0.25));
}

/// Whoever has muted themselves is muted everywhere, and the first screen has
/// no room to listen to.
#[tokio::test(flavor = "multi_thread")]
async fn muted_person_is_muted_in_the_next_group_too() {
    let home = Home::new();
    let (_program, mut link, borya, _) = two_friends(&home).await;
    let place = room(&mut link, &borya).await;
    let (muted, deaf) = (true, false);
    order(&link, Command::Hush { muted, deaf });
    order(&link, Command::Enter(place));
    sees(&mut link, |voice| voice.own().is_some()).await;
    order(&link, Command::StartOver);
    order(&link, Command::GoBack);
    group(&mut link).await;
    order(&link, Command::Enter(place));
    let told = sees(&mut link, |voice| voice.own().is_some()).await;
    assert!(told.muted && told.own().unwrap().muted);
    eventually("Borya sees it", async || is_there(&borya, true).await).await;
}
