//! Voice rooms, with computers that have no real microphones.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use aravan_core::net::SYNC_ALPN;
use aravan_core::room::{Seated, VoiceSettings};
use aravan_core::screen::Plan;
use aravan_core::sound::{Choice, Devices, Line, Sound, Trouble};
use aravan_core::speech::Deafness;
use aravan_media::voice::{Frame, Settings, Speaker, Tick, loudness};
use aravan_protocol::{PROTOCOL_VERSION, Presence, Screen, Seat, SyncMsg, Voice, VoiceFrame};

use super::board::Board;
use super::*;

#[path = "../../../media/tests/common/mod.rs"]
mod speech;

/// Someone who talks all the time, and what they hear.
#[derive(Clone, Default)]
pub struct Booth {
    pub open: Arc<AtomicUsize>,
    /// When there was a sound for the last time.
    pub heard: Arc<Mutex<Option<Instant>>>,
    /// How many listen to what this computer plays.
    pub overhearing: Arc<AtomicUsize>,
    choice: Arc<Mutex<Choice>>,
    /// How many milliseconds it takes to open a device.
    slowness: Arc<AtomicU64>,
}

struct Humming {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// How many of these there are.
    count: Arc<AtomicUsize>,
}

impl Drop for Humming {
    fn drop(&mut self) {
        self.stop.store(true, SeqCst);
        self.thread.take().unwrap().join().unwrap();
        self.count.fetch_sub(1, SeqCst);
    }
}

impl Humming {
    /// Calls it 100 times in a second.
    fn start(count: &Arc<AtomicUsize>, mut tick: impl FnMut(&Tick) + Send + 'static) -> Humming {
        count.fetch_add(1, SeqCst);
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = std::thread::spawn(move || {
            let start = Instant::now();
            let mut voice = speech::Voice::new(150.0);
            let mut ticks = 0;
            while !stopped.load(SeqCst) {
                while start.elapsed().as_millis() / 10 > ticks {
                    tick(&voice.tick());
                    ticks += 1;
                }
                std::thread::sleep(Duration::from_millis(3));
            }
        });
        Humming {
            stop,
            thread: Some(thread),
            count: count.clone(),
        }
    }
}

impl Sound for Booth {
    fn devices(&self) -> Devices {
        Devices {
            microphones: vec!["Старый микрофон".into()],
            speakers: vec![],
        }
    }

    fn open(&self, choice: Choice, mut line: Line) -> Box<dyn Send + Sync> {
        self.wait();
        *self.choice.lock().unwrap() = choice;
        (line.trouble)(Trouble::Speakers("нет колонок".into()));
        let heard = self.heard.clone();
        Box::new(Humming::start(&self.open, move |tick| {
            (line.heard)(tick);
            if loudness(&(line.next)()) > LOUD {
                *heard.lock().unwrap() = Some(Instant::now());
            }
        }))
    }

    fn overhear(&self, mut heard: Box<dyn FnMut(&Tick) + Send>) -> Option<Box<dyn Send + Sync>> {
        self.wait();
        let humming = Humming::start(&self.overhearing, move |tick| heard(tick));
        Some(Box::new(humming))
    }
}

const LOUD: f32 = 0.4;

impl Booth {
    fn wait(&self) {
        let slowness = self.slowness.load(SeqCst);
        std::thread::sleep(Duration::from_millis(slowness));
    }

    pub async fn starts_to_hear(&self) {
        let start = Instant::now();
        let hears = || {
            self.heard
                .lock()
                .unwrap()
                .is_some_and(|heard| heard > start)
        };
        eventually("sound", || async { hears() }).await;
    }

    pub async fn stops_hearing(&self) {
        // Longer than a pause between the words.
        let pause = Duration::from_millis(800);
        let start = Instant::now();
        let is_silent = || {
            let last = self.heard.lock().unwrap().unwrap_or(start).max(start);
            last.elapsed() > pause
        };
        eventually("silence", || async { is_silent() }).await;
    }
}

pub struct Friend {
    pub core: Core,
    pub booth: Booth,
    pub board: Board,
    pub home: Home,
}

pub fn config(home: &Home, booth: &Booth, board: &Board, known: &[&Core]) -> Config {
    Config {
        sound: Arc::new(booth.clone()),
        speech: Arc::new(Deafness),
        screens: Screens::over(Arc::new(board.clone())),
        computer: "Windows".into(),
        ..home.config(known)
    }
}

/// Everyone is connected with everyone.
pub async fn friends(names: &[&str]) -> Vec<Friend> {
    let computer = || (Home::new(), Booth::default(), Board::new(640, 360));
    let (home, booth, board) = computer();
    let config_of_first = config(&home, &booth, &board, &[]);
    let core = Core::create(config_of_first, "Друзья", names[0]).await;
    let core = core.unwrap();
    let mut friends = vec![Friend {
        core,
        booth,
        board,
        home,
    }];
    for name in &names[1..] {
        let (home, booth, board) = computer();
        let link = friends[0].core.invite().await.unwrap();
        let known: Vec<&Core> = friends.iter().map(|friend| &friend.core).collect();
        let core = Core::join(config(&home, &booth, &board, &known), &link, name).await;
        let core = core.unwrap();
        friends.push(Friend {
            core,
            booth,
            board,
            home,
        });
    }
    let count = names.len() - 1;
    for friend in &friends {
        eventually("connections", || async {
            friend.core.node().connected().len() == count
        })
        .await;
    }
    friends
}

pub async fn room(friends: &[Friend]) -> ChannelId {
    let id = friends[0]
        .core
        .add_channel("болталка", ChannelKind::Voice, ChannelLook::default());
    let id = id.await.unwrap();
    for friend in friends {
        eventually("the room", || async {
            let channels = friend.core.channels().await.unwrap();
            channels.iter().any(|channel| channel.id == id)
        })
        .await;
    }
    id
}

pub async fn sees(friend: &Friend, expected: &[&Friend]) {
    let mut expected: Vec<_> = expected.iter().map(|friend| friend.core.user()).collect();
    expected.sort();
    eventually("who is in the room", || async {
        let seated = friend.core.rooms().await.unwrap();
        let mut users: Vec<_> = seated.iter().map(|seated| seated.user).collect();
        users.sort();
        users == expected
    })
    .await;
}

pub async fn seat(at: &Friend, of: &Friend) -> Option<Seated> {
    let mut rooms = at.core.rooms().await.unwrap().into_iter();
    rooms.find(|seated| seated.user == of.core.user())
}

pub async fn heard<T>(
    events: &mut Receiver<CoreEvent>,
    mut is: impl FnMut(&CoreEvent) -> Option<T>,
) -> T {
    let wait = async {
        loop {
            if let Some(found) = is(&events.recv().await.unwrap()) {
                return found;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(10), wait)
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn friends_in_a_room_hear_each_other() {
    let all = friends(&["Аня", "Боря", "Гена"]).await;
    let [anya, borya, gena] = &all[..] else {
        unreachable!()
    };
    let room = room(&all).await;
    let mut events = gena.core.subscribe();
    anya.core.join_room(room).await.unwrap();
    borya.core.join_room(room).await.unwrap();
    heard(&mut events, |event| {
        (*event == CoreEvent::Presence).then_some(())
    })
    .await;
    anya.booth.starts_to_hear().await;
    borya.booth.starts_to_hear().await;
    // Gena sees them, but nobody hears him and his microphone is closed.
    for friend in &all {
        sees(friend, &[anya, borya]).await;
    }
    assert_eq!(gena.booth.open.load(SeqCst), 0);
    let anyas = seat(gena, anya).await.unwrap();
    assert_eq!(
        (anyas.channel, anyas.device, anyas.muted, anyas.deaf),
        (room, anya.core.node().device(), false, false)
    );
    for device in [anyas.device, borya.core.node().device()] {
        eventually("loudness", || async {
            let loud = borya.core.loudness();
            loud.iter().any(|(of, loud)| *of == device && *loud > LOUD)
        })
        .await;
    }

    borya.core.leave_room().await;
    sees(gena, &[anya]).await;
    anya.booth.stops_hearing().await;
    assert_eq!(borya.booth.open.load(SeqCst), 0);
    assert_eq!(borya.core.loudness(), []);
    // And again: the numbers of the frames begin anew.
    borya.core.join_room(room).await.unwrap();
    anya.booth.starts_to_hear().await;
    borya.booth.starts_to_hear().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn muted_and_deaf_friends_are_seen() {
    let all = friends(&["Аня", "Боря"]).await;
    let [anya, borya] = &all[..] else {
        unreachable!()
    };
    let room = room(&all).await;
    // Can be chosen before the call too.
    anya.core.set_muted(true);
    anya.core.join_room(room).await.unwrap();
    borya.core.join_room(room).await.unwrap();
    anya.booth.starts_to_hear().await;
    borya.booth.stops_hearing().await;
    let how = |seated: Option<Seated>| seated.map(|seated| (seated.muted, seated.deaf));
    eventually("muted", || async {
        how(seat(borya, anya).await) == Some((true, false))
    })
    .await;
    anya.core.set_muted(false);
    borya.booth.starts_to_hear().await;
    // Whoever does not hear the others does not speak either.
    anya.core.set_deaf(true);
    anya.booth.stops_hearing().await;
    borya.booth.stops_hearing().await;
    eventually("deaf", || async {
        how(seat(borya, anya).await) == Some((true, true))
    })
    .await;
    anya.core.set_deaf(false);
    anya.booth.starts_to_hear().await;
    borya.booth.starts_to_hear().await;
    eventually("neither", || async {
        how(seat(borya, anya).await) == Some((false, false))
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn key_has_to_be_held_to_talk() {
    let all = friends(&["Аня", "Боря"]).await;
    let [anya, borya] = &all[..] else {
        unreachable!()
    };
    let room = room(&all).await;
    let settings = VoiceSettings {
        hold_to_talk: true,
        ..VoiceSettings::default()
    };
    anya.core
        .set_voice_settings(settings.clone())
        .await
        .unwrap();
    anya.core.join_room(room).await.unwrap();
    borya.core.join_room(room).await.unwrap();
    anya.booth.starts_to_hear().await;
    borya.booth.stops_hearing().await;
    anya.core.hold_to_talk(true);
    borya.booth.starts_to_hear().await;
    anya.core.hold_to_talk(false);
    borya.booth.stops_hearing().await;
    // The others do not see how often the key is pressed.
    assert!(!seat(borya, anya).await.unwrap().muted);
    // Works at once, without going out and in again.
    let settings = VoiceSettings {
        hold_to_talk: false,
        music: true,
        ..settings
    };
    anya.core.set_voice_settings(settings).await.unwrap();
    borya.booth.starts_to_hear().await;
    assert_eq!(anya.booth.open.load(SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_hears_the_moment_of_coming_in() {
    let all = friends(&["Аня"]).await;
    let anya = &all[0].core;
    let room = room(&all).await;
    let settings = VoiceSettings {
        hold_to_talk: true,
        ..VoiceSettings::default()
    };
    anya.set_voice_settings(settings).await.unwrap();
    anya.join_room(room).await.unwrap();
    for _ in 0..80 {
        assert_eq!(anya.loudness()[0].1, 0.0);
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_and_volumes_are_remembered() {
    let mut all = friends(&["Аня", "Боря"]).await;
    let room = room(&all).await;
    let borya = all.pop().unwrap();
    let anya = &all[0];
    let settings = VoiceSettings {
        noise: false,
        microphone: Some("Старый микрофон".into()),
        fps: 120,
        volume: 150,
        threshold: 30,
        ..VoiceSettings::default()
    };
    borya
        .core
        .set_voice_settings(settings.clone())
        .await
        .unwrap();
    borya.core.set_volume(anya.core.user(), 0.0).await.unwrap();
    let devices = borya.core.sound_devices().await;
    assert_eq!(devices.microphones, ["Старый микрофон"]);
    borya.core.stop().await;

    let booth = Booth::default();
    let core = Core::open(config(&borya.home, &booth, &borya.board, &[&anya.core])).await;
    let core = core.unwrap().unwrap();
    assert_eq!(core.voice_settings().await.unwrap(), settings);
    let mut events = core.subscribe();
    core.join_room(room).await.unwrap();
    let trouble = |event: &CoreEvent| match event {
        CoreEvent::SoundTrouble(trouble) => Some(trouble.clone()),
        _ => None,
    };
    let trouble = heard(&mut events, trouble).await;
    assert_eq!(trouble, Trouble::Speakers("нет колонок".into()));
    assert_eq!(booth.choice.lock().unwrap().microphone, settings.microphone);
    anya.core.join_room(room).await.unwrap();
    anya.booth.starts_to_hear().await;
    booth.stops_hearing().await;
    let volumes = core.volumes().await.unwrap();
    assert_eq!(volumes.get(&anya.core.user()), Some(&0.0));
    core.set_volume(anya.core.user(), 1.0).await.unwrap();
    booth.starts_to_hear().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_stays_in_a_room_that_is_gone() {
    let all = friends(&["Аня", "Боря"]).await;
    let [anya, borya] = &all[..] else {
        unreachable!()
    };
    let text = channel(&anya.core).await;
    let wrong = anya.core.join_room(text).await;
    assert!(matches!(wrong, Err(CoreError::Unknown)));

    let first = room(&all).await;
    borya.core.join_room(first).await.unwrap();
    sees(anya, &[borya]).await;
    anya.core.delete_channel(first).await.unwrap();
    eventually("a closed microphone", || async {
        borya.booth.open.load(SeqCst) == 0
    })
    .await;
    sees(anya, &[]).await;
    let gone = borya.core.join_room(first).await;
    assert!(matches!(gone, Err(CoreError::Unknown)));

    let second = room(&all).await;
    anya.core.join_room(second).await.unwrap();
    borya.core.join_room(second).await.unwrap();
    anya.booth.starts_to_hear().await;
    anya.core.remove(borya.core.user()).await.unwrap();
    // Nobody talks to him any more, so he is left alone there.
    sees(anya, &[anya]).await;
    anya.booth.stops_hearing().await;
    borya.booth.stops_hearing().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn typing_is_seen_until_the_message_comes() {
    let all = friends(&["Аня", "Боря"]).await;
    let [anya, borya] = &all[..] else {
        unreachable!()
    };
    let place = channel(&anya.core).await;
    let writes = vec![(place, anya.core.user())];
    anya.core.typing(place);
    eventually("typing", || async {
        borya.core.who_types().await.unwrap() == writes
    })
    .await;
    assert_eq!(anya.core.who_types().await.unwrap(), []);
    say(&anya.core, "привет").await;
    eventually("not typing", || async {
        borya.core.who_types().await.unwrap().is_empty()
    })
    .await;
    // Without the message it is over after a while.
    anya.core.typing(place);
    eventually("typing", || async {
        borya.core.who_types().await.unwrap() == writes
    })
    .await;
    eventually("not typing", || async {
        borya.core.who_types().await.unwrap().is_empty()
    })
    .await;
}

/// Boris, but written by someone who does not follow the rules.
pub struct Stranger {
    pub connection: iroh::endpoint::Connection,
    send: iroh::endpoint::SendStream,
    recv: iroh::endpoint::RecvStream,
    endpoint: iroh::Endpoint,
}

impl Stranger {
    pub async fn instead_of(friend: Friend, to: &Core) -> Stranger {
        let Friend { core, home, .. } = friend;
        Stranger::at(core, &home, to).await
    }

    /// Takes the place of the program at this computer.
    pub async fn at(core: Core, home: &Home, to: &Core) -> Stranger {
        core.stop().await;
        let identity = Keys::load(&*home.keys).unwrap().unwrap().identity;
        let endpoint = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
            .relay_mode(iroh::RelayMode::Disabled)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0")
            .unwrap()
            .secret_key(iroh::SecretKey::from_bytes(&identity.device.seed()));
        let endpoint = endpoint.bind().await.unwrap();
        Stranger::call(endpoint, to).await
    }

    /// Over a new connection. She takes it instead of the old one.
    pub async fn calls_again(&self, to: &Core) -> Stranger {
        Stranger::call(self.endpoint.clone(), to).await
    }

    async fn call(endpoint: iroh::Endpoint, to: &Core) -> Stranger {
        let connection = endpoint.connect(to.node().addr(), SYNC_ALPN).await.unwrap();
        let (send, recv) = connection.open_bi().await.unwrap();
        let mut stranger = Stranger {
            connection,
            send,
            recv,
            endpoint,
        };
        let group = to.node().journal(|journal| journal.group()).await.unwrap();
        let hello = SyncMsg::Hello {
            version: PROTOCOL_VERSION,
            group,
            app: "x".into(),
            now_ms: to.node().now_ms(),
        };
        stranger.say(&hello).await;
        // Has everything that she has.
        loop {
            if let have @ SyncMsg::Have { .. } = stranger.hear().await {
                stranger.say(&have).await;
                return stranger;
            }
        }
    }

    pub async fn say(&mut self, message: &SyncMsg) {
        let bytes = message.encode().unwrap();
        let len = (bytes.len() as u32).to_le_bytes();
        self.send.write_all(&len).await.unwrap();
        self.send.write_all(&bytes).await.unwrap();
    }

    pub async fn hear(&mut self) -> SyncMsg {
        let mut len = [0; 4];
        self.recv.read_exact(&mut len).await.unwrap();
        let mut bytes = vec![0; u32::from_le_bytes(len) as usize];
        self.recv.read_exact(&mut bytes).await.unwrap();
        SyncMsg::decode(&bytes).unwrap()
    }

    pub async fn sit(&mut self, channel: ChannelId, take: u32) {
        self.take_seat(channel, take, None, 0).await;
    }

    pub async fn sit_since(&mut self, channel: ChannelId, since_ms: u64) {
        self.take_seat(channel, 1, None, since_ms).await;
    }

    pub async fn sit_and_show(&mut self, channel: ChannelId, take: u32, screen: Screen) {
        self.take_seat(channel, take, Some(screen), 0).await;
    }

    async fn take_seat(
        &mut self,
        channel: ChannelId,
        take: u32,
        screen: Option<Screen>,
        since_ms: u64,
    ) {
        let room = Some(Seat {
            channel,
            take,
            muted: false,
            deaf: false,
            screen,
            since_ms,
        });
        let presence = Presence { typing: None, room };
        self.say(&SyncMsg::Presence(presence)).await;
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    /// Says something for a second.
    pub async fn talk(&self, take: u32) {
        let mut voice = speech::Voice::new(150.0);
        let mut speaker = Speaker::new(Settings::default());
        for _ in 0..100 {
            if let Some(Frame { number, at, sound }) = speaker.say(&voice.tick()) {
                let frames = vec![VoiceFrame { number, at, sound }];
                let voice = Voice { take, frames }.encode();
                self.connection.send_datagram(voice.into()).unwrap();
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn only_those_who_sit_in_the_room_are_heard() {
    let mut all = friends(&["Аня", "Боря"]).await;
    let (room, other) = (room(&all).await, room(&all).await);
    let borya = all.pop().unwrap();
    let anya = &all[0];
    anya.core.join_room(room).await.unwrap();
    let mut borya = Stranger::instead_of(borya, &anya.core).await;
    let last_heard = || *anya.booth.heard.lock().unwrap();

    borya.talk(1).await;
    assert_eq!(last_heard(), None, "came in without a word");
    borya.sit(other, 1).await;
    borya.talk(1).await;
    assert_eq!(last_heard(), None, "sits in another room");
    borya.sit(room, 1).await;
    borya.talk(2).await;
    assert_eq!(last_heard(), None, "from another conversation");
    for damaged in [&[][..], &[0], &[0xFF; 1_000]] {
        let damaged = damaged.to_vec().into();
        borya.connection.send_datagram(damaged).unwrap();
    }
    borya.talk(1).await;
    assert!(last_heard().is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn volume_is_remembered_for_a_friend_who_was_deaf() {
    let all = friends(&["Аня", "Боря"]).await;
    let [anya, borya] = &all[..] else {
        unreachable!()
    };
    let room = room(&all).await;
    borya.core.set_volume(anya.core.user(), 0.0).await.unwrap();
    anya.core.set_deaf(true);
    anya.core.join_room(room).await.unwrap();
    borya.core.join_room(room).await.unwrap();
    sees(borya, &[anya, borya]).await;
    anya.core.set_deaf(false);
    eventually("her voice", || async {
        let device = anya.core.node().device();
        let loud = borya.core.loudness();
        loud.iter().any(|(of, loud)| *of == device && *loud > LOUD)
    })
    .await;
    borya.booth.stops_hearing().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn suspended_friend_has_no_seat() {
    let all = friends(&["Аня", "Боря", "Гена"]).await;
    let [anya, borya, gena] = &all[..] else {
        unreachable!()
    };
    let room = room(&all).await;
    borya.core.join_room(room).await.unwrap();
    gena.core.join_room(room).await.unwrap();
    borya.core.typing(room);
    gena.booth.starts_to_hear().await;
    borya.booth.starts_to_hear().await;

    anya.core.suspend(borya.core.user(), true).await.unwrap();
    for friend in [anya, gena] {
        sees(friend, &[gena]).await;
        assert_eq!(friend.core.who_types().await.unwrap(), []);
    }
    gena.booth.stops_hearing().await;
    // His own computer lets go of the microphone.
    sees(borya, &[gena]).await;
    assert_eq!(borya.booth.open.load(SeqCst), 0);
    let refused = borya.core.join_room(room).await.unwrap_err();
    assert_eq!(refused.to_string(), "not allowed: the author is suspended");

    anya.core.suspend(borya.core.user(), false).await.unwrap();
    eventually("he may again", || async {
        borya.core.join_room(room).await.is_ok()
    })
    .await;
    sees(gena, &[borya, gena]).await;
    gena.booth.starts_to_hear().await;
}

/// The devices take their time, and the person does not wait for them.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_has_left_does_not_come_back_with_another_microphone() {
    let all = friends(&["Аня"]).await;
    let anya = &all[0];
    let room = room(&all).await;
    anya.core.join_room(room).await.unwrap();
    anya.booth.slowness.store(300, SeqCst);
    let board = anya.core.screens().await.unwrap().remove(0);
    let show = anya.core.show_screen(&board, Plan::default(), true);
    let leave = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        anya.core.leave_room().await;
    };
    let change = async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        let settings = VoiceSettings {
            microphone: Some("Старый микрофон".into()),
            ..VoiceSettings::default()
        };
        anya.core.set_voice_settings(settings).await.unwrap();
    };
    let _ = tokio::join!(show, leave, change);
    assert!(seat(anya, anya).await.is_none());
    assert_eq!(anya.booth.open.load(SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_sits_in_a_room_that_was_deleted_in_the_meantime() {
    let all = friends(&["Аня"]).await;
    let anya = &all[0];
    let room = room(&all).await;
    anya.booth.slowness.store(300, SeqCst);
    let delete = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        anya.core.delete_channel(room).await.unwrap();
    };
    let _ = tokio::join!(anya.core.join_room(room), delete);
    assert_eq!(anya.booth.open.load(SeqCst), 0);
}
