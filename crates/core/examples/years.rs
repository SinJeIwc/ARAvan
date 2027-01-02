//! How fast the core is when friends have been talking for years. The numbers
//! go to `docs/measurements.md`.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aravan_core::identity::{Founding, MemoryKeyStore};
use aravan_core::journal::{Journal, RoleChange};
use aravan_core::net::{NetConfig, Network};
use aravan_core::speech::Deafness;
use aravan_core::store::Store;
use aravan_core::{Config, Core};
use aravan_protocol::testkit::Actor;
use aravan_protocol::{
    Admission, Attachment, BlobHash, Body, ChannelId, ChannelKind, EventId, GroupId, Right, Rights,
    RoleCard, SignedEvent, StoryCard, Taken, VerifiedEvent, VersionVector,
};

const FRIENDS: u8 = 7;
const CHANNELS: usize = 10;
const YEARS_MS: u64 = 3 * 365 * 24 * 3600 * 1000;
/// As many as a peer sends at a time.
const BATCH: usize = 256;
/// What the friends have photographed in the same time.
const PHOTOS: u64 = 5_000;
const EVENTS: u64 = 100;

type Failure = Box<dyn std::error::Error>;

fn now_ms() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |now| now.as_millis() as u64)
}

fn say(text: String) -> Body {
    Body::MessageCreate {
        text,
        reply_to: None,
        mentions: vec![],
        attachments: vec![],
    }
}

/// What one friend has written in all these years: mostly messages, sometimes
/// an edit, a reaction or a deletion.
fn talk(mut who: Actor, group: GroupId, channels: &[ChannelId], count: u64) -> Vec<VerifiedEvent> {
    let begin = now_ms() - YEARS_MS;
    let mut mine: Vec<(ChannelId, EventId)> = vec![];
    let mut said = vec![];
    for i in 0..count {
        let at = begin + YEARS_MS / count * i;
        let last = mine.last().copied();
        let (channel, body) = match (i % 40, last) {
            (7, Some((channel, target))) => {
                let text = "поправил опечатку".into();
                (channel, Body::MessageEdit { target, text })
            }
            (17, Some((channel, target))) => (channel, Body::MessageDelete { target }),
            (27 | 37, Some((channel, target))) => {
                let emoji = "🔥".into();
                (channel, Body::ReactionAdd { target, emoji })
            }
            _ => {
                // Most of the talk is in the first channel.
                let channel = if i % 3 == 0 { i as usize % CHANNELS } else { 0 };
                let text = format!("сообщение номер {i}, обычной для чата длины, без картинок");
                (channels[channel], say(text))
            }
        };
        let event = who.emit(group, Some(channel), body, at);
        if event.content.kind == "message.create" {
            mine.push((channel, event.id));
        }
        said.push(event);
    }
    said
}

/// The share of one friend in the album.
fn photograph(
    who: &mut Actor,
    group: GroupId,
    album: ChannelId,
    stories: &[EventId],
) -> Vec<SignedEvent> {
    let begin = now_ms() - YEARS_MS;
    let count = PHOTOS / u64::from(FRIENDS);
    let photo = |n: u64, who: &mut Actor| {
        let at = begin + YEARS_MS / count * n;
        let name = format!("IMG_{n:05}.jpg");
        let hash =
            |what: &str| BlobHash::of(format!("{what} {n} {:?}", who.device.id()).as_bytes());
        let file = Attachment {
            hash: hash("photo"),
            preview: Some(hash("small copy")),
            size: 3_400_000,
            mime: "image/jpeg".into(),
            pixels: Some((4000, 3000)),
            name,
        };
        let body = Body::PhotoAdd {
            story: Some(stories[(n * EVENTS / count) as usize]),
            taken: Taken::Moment((at / 1000) as i64),
            seconds: None,
            file,
        };
        who.emit(group, Some(album), body, at).raw
    };
    (0..count).map(|n| photo(n, who)).collect()
}

fn report(what: &str, times: u32, took: Duration) {
    let each = took.as_secs_f64() * 1000.0 / f64::from(times);
    println!("{what:<44} {each:>10.2} ms");
}

fn time<T>(what: &str, times: u32, mut f: impl FnMut() -> T) -> T {
    let start = Instant::now();
    let mut last = f();
    for _ in 1..times {
        last = f();
    }
    report(what, times, start.elapsed());
    last
}

fn config(folder: &std::path::Path, keys: Arc<MemoryKeyStore>, known: &[&Core]) -> Config {
    let net = NetConfig {
        network: Network::Local,
        known: known.iter().map(|core| core.node().addr()).collect(),
        ..NetConfig::default()
    };
    Config {
        data_dir: folder.into(),
        keys,
        sound: Arc::new(aravan_core::sound::NoSound),
        speech: Arc::new(Deafness),
        screens: aravan_core::screen::Screens::none(),
        computer: "Windows".into(),
        net,
    }
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<(), Failure> {
    let messages: u64 = std::env::args().nth(1).map_or(Ok(200_000), |n| n.parse())?;
    let dir = tempfile::tempdir()?;
    let (home, other) = (dir.path().join("a"), dir.path().join("b"));
    std::fs::create_dir_all(&home)?;
    let path = home.join("history.db");
    let keys = Arc::new(MemoryKeyStore::default());
    let begin = now_ms() - YEARS_MS - 1_000_000;
    let founding = Founding::new(begin)?;
    founding.keys.save(&*keys)?;
    let mut journal = Journal::create(Store::open(&path)?, &founding, "Друзья")?;
    let me = founding.keys.identity;
    let group = journal.group();
    let mut channels = vec![journal.channels()?[0].id];
    for i in 1..CHANNELS {
        let (name, kind) = (format!("канал {i}"), ChannelKind::Text);
        let created = journal.write(&me, None, Body::ChannelCreate { name, kind }, begin)?;
        channels.push(ChannelId(created.id));
    }
    let (name, kind) = ("Истории".into(), ChannelKind::Stories);
    let album = journal.write(&me, None, Body::ChannelCreate { name, kind }, begin)?;
    let album = ChannelId(album.id);
    let mut stories = vec![];
    for i in 0..EVENTS {
        let card = StoryCard {
            name: format!("встреча {i}"),
            ..StoryCard::default()
        };
        let made = journal.write(&me, Some(album), Body::StoryCreate(card), begin)?;
        stories.push(made.id);
    }
    let mut friends = vec![];
    let mut arrivals = vec![];
    for seed in 1..=FRIENDS {
        let mut friend = Actor::new(seed, seed);
        let (user, via) = (friend.user.id(), Admission::ByAdmin);
        let added = journal.write(&me, None, Body::MemberAdd { user, via }, begin)?;
        friend.clock.follow(added.content.hlc);
        arrivals.push(friend.add_device(group, begin).raw);
        let (name, avatar) = (format!("друг {seed}"), None);
        let profile = Body::ProfileUpdate { name, avatar };
        arrivals.push(friend.emit(group, None, profile, begin).raw);

        arrivals.extend(photograph(&mut friend, group, album, &stories));
        friends.push(friend);
    }
    assert!(!journal.receive(arrivals, now_ms())?.incomplete);

    let start = Instant::now();
    let mut history: Vec<VerifiedEvent> = std::thread::scope(|scope| {
        let talks: Vec<_> = friends
            .into_iter()
            .map(|friend| {
                scope.spawn(|| talk(friend, group, &channels, messages / u64::from(FRIENDS)))
            })
            .collect();
        talks
            .into_iter()
            .flat_map(|talk| talk.join())
            .flatten()
            .collect()
    });
    history.sort_by_key(VerifiedEvent::order_key);
    println!("{} events, made in {:?}\n", history.len(), start.elapsed());

    let raws: Vec<SignedEvent> = history.into_iter().map(|event| event.raw).collect();
    let count = raws.len();
    let start = Instant::now();
    for batch in raws.chunks(BATCH) {
        journal.receive(batch.to_vec(), now_ms())?;
    }
    let took = start.elapsed();
    report(
        "take a batch of 256 events",
        count.div_ceil(BATCH) as u32,
        took,
    );
    println!(
        "{:<44} {:>10.0} per second",
        "",
        count as f64 / took.as_secs_f64()
    );
    drop(raws);
    drop(journal);
    let size = std::fs::metadata(&path)?.len();
    println!("{:<44} {:>10.1} MB", "the file", size as f64 / 1e6);

    let open = || Journal::open(Store::open(&path).unwrap(), me.device.id(), now_ms());
    let mut journal = time("open the history", 3, open)?.ok_or("no group")?;
    time("name of the group", 3, || journal.group_name())?;
    time("channels", 3, || journal.channels())?;
    time("people", 3, || journal.people())?;
    time("unread, nothing was ever read", 3, || {
        journal.unread(&me.user())
    })?;
    journal.begin_from_here()?;
    time("unread, everything was read", 3, || {
        journal.unread(&me.user())
    })?;
    time("mark a channel as read", 3, || {
        journal.mark_read(&channels[0])
    })?;
    let shown = time("the whole album", 10, || journal.album(&me.user()))?;
    let shown = shown.ok_or("no album")?.photos.len();
    println!("{:<44} {shown:>10} photos", "");
    let page = time("last 100 messages", 20, || {
        journal.messages(&channels[0], None, 100)
    })?;
    let before = Some((page[0].at, page[0].id));
    time("100 messages before them", 20, || {
        journal.messages(&channels[0], before, 100)
    })?;
    for (what, words) in [
        ("find a word that is everywhere", "сообщение"),
        ("find it while it is being typed", "со"),
        ("find one message of all", "сообщение 777"),
        ("find nothing", "бегемот"),
    ] {
        time(what, 5, || journal.search(words, None, None, 50))?;
    }
    time("write a message", 50, || {
        journal.write(&me, Some(channels[0]), say("привет".into()), now_ms())
    })?;
    let ranges = VersionVector::default().missing_from(journal.have());
    let ids = time("find everything a newcomer needs", 1, || {
        journal.outgoing(&ranges)
    })?;
    time("load 256 events to send", 20, || {
        journal.load(&ids[..BATCH])
    })?;
    let mut seed = 0;
    time("let someone in", 3, || {
        seed += 1;
        let (user, via) = (Actor::new(100 + seed, 100).user.id(), Admission::ByAdmin);
        journal.write(&me, None, Body::MemberAdd { user, via }, now_ms())
    })?;
    let mut may = false;
    time("change what everybody may do", 4, || {
        may = !may;
        let card = RoleCard {
            rights: Rights::NONE.with(Right::MakePlaces, may),
            ..RoleCard::default()
        };
        let edit = RoleChange::Edit { role: None, card };
        journal.change_roles(&me, vec![edit], now_ms())
    })?;
    drop(journal);

    let start = Instant::now();
    let core = Core::open(config(&home, keys, &[]))
        .await?
        .ok_or("no group")?;
    report("start the core", 1, start.elapsed());
    let link = core.invite().await?;
    let start = Instant::now();
    let newcomer = Core::join(config(&other, Arc::default(), &[&core]), &link, "новенький");
    let newcomer = newcomer.await?;
    report("join and get everything", 1, start.elapsed());
    let start = Instant::now();
    newcomer.send(channels[0], "привет", None).await?;
    report("send a message with two in the group", 1, start.elapsed());
    newcomer.stop().await;
    for (what, channel) in [
        ("delete a channel", channels[1]),
        ("delete the one where they talked most", channels[0]),
    ] {
        let start = Instant::now();
        core.delete_channel(channel).await?;
        report(what, 1, start.elapsed());
    }
    core.stop().await;
    Ok(())
}
