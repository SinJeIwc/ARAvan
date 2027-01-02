//! The window with made-up friends, for working on how it looks: `just look`.
//! Everything that is typed is really shown and even answered, but goes
//! nowhere. With `--first` it is the first screen, as someone without a group
//! sees it, with `--words` there are 24 words to write down, and with
//! `--look FILE` it wears what is written there.
//! `--picture FILE` is what the person has chosen to be behind the window, and
//! with `--long` the first channel has a long history. What the friends have
//! photographed is in `album.rs`. With `--come 7` the
//! friend with that number enters the first room three seconds later. With
//! `--news` there is a new version, see `news.rs`. With `--wall` the firewall
//! of the system turns friends away.

mod album;
mod household;
mod news;
mod voice;

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use aravan_protocol::{BlobHash, ChannelId, ChannelLook, EventId, Hlc, Look, Rights, Role, UserId};
use aravan_ui::link::{
    Album, AlbumSpace, Automatic, Channel, Check, Command, Computer, Counting, Decision, Deed,
    Delivery, Enclosure, File, Find, Group, Invite, Link, Message, Part, Path, Person, Reaction,
    Reply, Shape, Space, Standing, Unread, Update,
};
use aravan_ui::look::{Sheet, Taste};
use aravan_ui::scene::{Hour, Picture, Place, Weather};
use aravan_ui::{AppWindow, look, window_options};
use gpui_kit::{AppContext as _, TaskExt as _, WindowOptions};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

const ME: u8 = 3;
const PEOPLE: [(&str, bool); 8] = [
    ("Аня", true),
    ("Боря", true),
    ("Вася", true),
    ("Гена", false),
    ("Даша", true),
    ("Эржан", true),
    ("Мира", true),
    ("Лёша", false),
];
/// A frame, two colours, whether the name shines, an entrance and a few words.
type Dress = (u16, [u32; 2], bool, u16, &'static str);

/// How they want to be seen. One of them has never chosen anything.
const LOOKS: [Option<Dress>; 8] = [
    Some((2, [0xff7aa8, 0xffb36b], true, 2, "слушает музыку")),
    Some((7, [0x6f9bff, 0x8fe0ff], false, 3, "")),
    Some((1, [0xff9a4c, 0xffd36b], true, 5, "в пути")),
    Some((3, [0x46c7b2, 0xb5efc9], false, 1, "спит")),
    Some((4, [0xb79cff, 0xff9ad5], true, 1, "")),
    None,
    Some((6, [0xff9fb8, 0xffe3a0], false, 4, "")),
    Some((5, [0x5fd6ea, 0xa7b8ff], false, 4, "")),
];
/// Not anybody's key, only words of the usual length.
const WORDS: &str = "camel desert ocean ladder velvet bamboo window castle honey pepper \
    tunnel garden silver rocket basket winter orange puzzle lizard market copper island \
    summer blanket";
const CHANNELS: [&str; 5] = ["Общий", "Игры", "Кино", "Музыка", "Поездка"];

/// Who, how many minutes ago, what, and which message from the top it answers.
type Line = (u8, u64, &'static str, Option<usize>);

const TALKS: [&[Line]; 5] = [
    &[
        (
            7,
            1530,
            "Нашла у родителей коробку со старыми фотками. Мы там такие смешные",
            None,
        ),
        (6, 1526, "Сканируй всё, даже то, где я с усами", Some(0)),
        (
            5,
            48,
            "Кто вечером заходит? Я до одиннадцати свободна",
            None,
        ),
        (2, 47, "Я буду, только поем", None),
        (1, 45, "Смотрите, что у меня за окном", None),
        (6, 44, "Это ты где вообще?", None),
        (3, 42, "Захожу в голос через пять минут", None),
        (3, 41, "Возьму чай", None),
    ],
    &[
        (
            8,
            92,
            "Вчера в конце у меня отвалился звук, а вы так и не заметили",
            None,
        ),
        (3, 87, "Заметили. Было хорошо", Some(0)),
        (2, 70, "Поставил новую карту, весит всего ничего", None),
        (8, 66, "Скинь сюда, у меня с сайта не качается", None),
        (2, 64, "", None),
        (3, 59, "Качаю. Собираемся в восемь?", None),
        (
            8,
            58,
            "В восемь. @Вася, кто опоздает, тот играет за медика",
            None,
        ),
    ],
    &[
        (
            7,
            1600,
            "Голосуем за пятницу: старая фантастика или детектив",
            None,
        ),
        (4, 1590, "Детектив, фантастика была два раза подряд", None),
        (5, 1585, "Я за детектив, но с чаем и печеньем", None),
    ],
    &[
        (
            4,
            200,
            "Нашёл запись, где волны и больше ничего. Под неё отлично работается",
            None,
        ),
        (1, 196, "Положи в комнату, вместе послушаем", None),
        (4, 195, "", None),
        (2, 180, "Лови табы, вдруг соберёмся сыграть", None),
        (6, 171, "Под это я уснул прямо за столом", None),
    ],
    &[
        (2, 460, "Машина готова, резина новая, музыка с меня", None),
        (7, 445, "Юрты свободны с десятого по четырнадцатое", None),
        (7, 444, "", None),
        (8, 438, "Берём две, нас же восемь", None),
        (2, 417, "Я за рулём туда, обратно кто-нибудь другой", None),
        (3, 416, "Обратно я", None),
    ],
];

/// In which message of which talk, its name, how many megabytes it has and why
/// it is dangerous.
type Parcel = (usize, usize, &'static str, u64, Option<&'static str>);

const PARCELS: [Parcel; 3] = [
    (
        1,
        4,
        "карта_ущелье.zip",
        412,
        Some("это архив, внутри может быть что угодно"),
    ),
    (3, 2, "волны_три_часа.flac", 388, None),
    (3, 3, "табы_для_комуза.pdf", 2, None),
];

/// In which message of which talk, its name, width and height, and the hour of
/// the day in it.
type Photo = (usize, usize, &'static str, (u32, u32), f32);

const PHOTOS: [Photo; 6] = [
    (0, 4, "за_окном.jpg", (3000, 2000), 0.),
    (4, 2, "юрты_утром.jpg", (3000, 2000), 0.35),
    (4, 2, "юрты_вечером.jpg", (3000, 2000), 0.8),
    (4, 2, "дорога.jpg", (1500, 2000), 0.1),
    (4, 2, "перевал.jpg", (3000, 2000), 0.55),
    (4, 2, "костёр.jpg", (2000, 2000), 1.),
];

/// So many photos are in each of the messages that `--packs` shows.
const PACKS: [usize; 5] = [1, 2, 3, 5, 10];

struct Shot {
    name: String,
    pixels: (u32, u32),
    hour: f32,
}

fn shots(count: usize) -> impl Iterator<Item = Shot> {
    let sides = [(3000, 2000), (1500, 2000), (3000, 2000), (2000, 2000)];
    (0..count).map(move |n| Shot {
        name: format!("{count}_{n}.jpg"),
        pixels: sides[n % sides.len()],
        hour: n as f32 / 9.,
    })
}

fn packs() -> Vec<Message> {
    let packs = PACKS.into_iter().enumerate();
    packs
        .map(|(n, count)| {
            let author = user(if n == 2 { ME } else { n as u8 + 1 });
            let ms = now() - (50 - n as u64) * 60_000;
            let shots = shots(count).map(|shot| pictured(&shot.name, shot.pixels));
            let mut files: Vec<_> = shots.collect();
            if count == 5 {
                let picture = Some(Shape {
                    preview: None,
                    pixels: None,
                    plays: true,
                });
                files[4] = File {
                    picture,
                    ..file("спуск.mp4", 86 << 20, None)
                };
            }
            Message {
                files,
                ..message(EventId([200 + n as u8; 32]), author, ms, String::new())
            }
        })
        .collect()
}

/// A paper nobody has pressed, one that cannot come, and a program that is
/// called a picture. They come after [`packs`].
fn papers() -> Vec<Message> {
    let cat = File {
        pretends: true,
        ..file("котик.jpg", 1_258_291, Some("это программа"))
    };
    let papers = [
        (3, file("смета.xlsx", 84 << 10, None)),
        (8, file("маршрут.gpx", 2 << 20, None)),
        (4, cat),
    ];
    let papers = papers.into_iter().enumerate();
    papers
        .map(|(n, (author, file))| {
            let ms = now() - (40 - n as u64) * 60_000;
            Message {
                files: vec![file],
                ..message(
                    EventId([220 + n as u8; 32]),
                    user(author),
                    ms,
                    String::new(),
                )
            }
        })
        .collect()
}

fn small(name: &str) -> BlobHash {
    BlobHash::of(format!("small {name}").as_bytes())
}

fn pictured(name: &str, pixels: (u32, u32)) -> File {
    let picture = Some(Shape {
        preview: Some(small(name)),
        pixels: Some(pixels),
        plays: false,
    });
    File {
        picture,
        ..file(name, 3 << 20, None)
    }
}

fn files_of(talk: usize, message: usize) -> Vec<File> {
    let parcels = PARCELS.into_iter();
    let parcels = parcels
        .filter(|(to, at, ..)| (*to, *at) == (talk, message))
        .map(|(_, _, name, size, danger)| file(name, size << 20, danger));
    let photos = PHOTOS.into_iter();
    let photos = photos
        .filter(|(to, at, ..)| (*to, *at) == (talk, message))
        .map(|(_, _, name, pixels, _)| pictured(name, pixels));
    parcels.chain(photos).collect()
}

/// In which message of which talk, and who has put it.
const REACTIONS: [(usize, usize, &str, &[u8]); 7] = [
    (0, 0, "😂", &[2, 5, 6]),
    (0, 4, "❤️", &[2, 5, 7, 3]),
    (0, 4, "🔥", &[6]),
    (1, 4, "🙏", &[8, 3]),
    (1, 7, "😎", &[2]),
    (4, 2, "👀", &[1, 2, 5, 6]),
    (4, 6, "🐫", &[2, 7, 8]),
];

fn reactions_of(talk: usize, message: usize) -> Vec<Reaction> {
    let all = REACTIONS.into_iter();
    all.filter(|(to, at, ..)| (*to, *at) == (talk, message))
        .map(|(_, _, emoji, by)| Reaction {
            emoji: emoji.into(),
            by: by.iter().copied().map(user).collect(),
        })
        .collect()
}

/// Many of them look the same, and drawing one takes longer than showing it.
fn drawn(hash: BlobHash) -> Option<Arc<[u8]>> {
    type Look = (u32, (u32, u32));
    static KNOWN: LazyLock<HashMap<BlobHash, Look>> = LazyLock::new(|| {
        let known = PHOTOS.into_iter().map(|(_, _, name, pixels, hour)| Shot {
            name: name.into(),
            pixels,
            hour,
        });
        let packs = PACKS.into_iter().flat_map(shots);
        let looks = known.chain(packs).chain(album::shots()).flat_map(|shot| {
            let size = |high| (high * shot.pixels.0 / shot.pixels.1, high);
            let look = |high| (shot.hour.to_bits(), size(high));
            let whole = BlobHash::of(shot.name.as_bytes());
            [(small(&shot.name), look(600)), (whole, look(1500))]
        });
        looks.collect()
    });
    static DRAWN: LazyLock<Mutex<HashMap<Look, Arc<[u8]>>>> = LazyLock::new(Mutex::default);
    let look = *KNOWN.get(&hash)?;
    if let Some(bytes) = DRAWN.lock().unwrap().get(&look) {
        return Some(bytes.clone());
    }
    let bytes = photo(f32::from_bits(look.0), look.1);
    DRAWN.lock().unwrap().insert(look, bytes.clone());
    Some(bytes)
}

/// A valley with a lake, because there are no real photos to show.
fn photo(hour: f32, (width, height): (u32, u32)) -> Arc<[u8]> {
    let mix = |a: [f32; 3], b: [f32; 3], part: f32| {
        let part = part.clamp(0., 1.);
        [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * part)
    };
    let ridge = |x: f32, n: f32| {
        let waves = [
            (2.1, 0.5),
            (5.3, 0.27),
            (11.7, 0.13),
            (27., 0.06),
            (61., 0.03),
        ];
        let heights = waves.map(|(often, high)| (x * often + n * 9.7 + often).sin().abs() * high);
        heights.iter().sum::<f32>()
    };
    let top = mix([64., 122., 196.], [38., 34., 92.], hour);
    let low = mix([250., 214., 170.], [255., 132., 92.], hour);
    let wide = width as f32 / height as f32;
    let above = |x: f32, y: f32| {
        let mut colour = mix(top, low, y / 0.58);
        let far = ((x - 0.68 * wide).powi(2) + (y - 0.3).powi(2)).sqrt();
        colour = mix(colour, [255., 240., 205.], (0.045 - far) * 200.);
        colour = mix(colour, [255., 226., 180.], 0.5 - far * 1.6);
        for n in 0..4 {
            let near = n as f32 / 3.;
            let edge =
                0.36 + near * 0.16 - ridge(x * (0.7 + near * 0.5), near) * (0.24 - near * 0.17);
            let hill = mix(
                low,
                mix([40., 72., 84.], [38., 24., 62.], hour),
                0.42 + near * 0.5,
            );
            colour = mix(colour, hill, (y - edge) * height as f32);
        }
        colour
    };
    let picture = image::RgbImage::from_fn(width, height, |x, y| {
        let [x, y] = [x, y].map(|side| side as f32 / height as f32);
        const SHORE: f32 = 0.6;
        let colour = match y < SHORE {
            true => above(x, y),
            false => {
                let deep = (y - SHORE) / (1. - SHORE);
                let wave = (y * 420. + (x * 23.).sin() * 2.).sin() * 0.012 * deep;
                let seen = above(x + wave, SHORE - (y - SHORE) * 0.95 + wave);
                mix(
                    seen,
                    mix([22., 66., 96.], [30., 20., 60.], hour),
                    0.22 + deep * 0.4,
                )
            }
        };
        image::Rgb(colour.map(|part| part.clamp(0., 255.) as u8))
    });
    let mut jpeg = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90)
        .encode_image(&picture)
        .expect("it is a picture");
    jpeg.into()
}

fn file(name: &str, size: u64, danger: Option<&'static str>) -> File {
    File {
        hash: BlobHash::of(name.as_bytes()),
        name: name.into(),
        size,
        picture: None,
        danger,
        pretends: false,
        blocked: false,
    }
}

fn user(n: u8) -> UserId {
    UserId([n; 32])
}

fn channel(n: usize) -> ChannelId {
    ChannelId(EventId([n as u8; 32]))
}

fn number(channel: ChannelId) -> usize {
    channel.0.0[0].into()
}

fn now() -> u64 {
    std::time::UNIX_EPOCH
        .elapsed()
        .map_or(0, |time| time.as_millis() as u64)
}

/// Where friends are called by name.
fn names(text: &str) -> Vec<Range<usize>> {
    let called = PEOPLE.iter().flat_map(|(name, _)| {
        let sign = format!("@{name}");
        let found: Vec<_> = text.match_indices(&sign).map(|(at, _)| at).collect();
        found.into_iter().map(move |at| at..at + sign.len())
    });
    called.collect()
}

fn calls_me(text: &str) -> bool {
    text.contains(&format!("@{}", PEOPLE[usize::from(ME) - 1].0))
}

/// Something to scroll through and to look for.
fn long_talk() -> Vec<Message> {
    let lines = TALKS.iter().flat_map(|talk| talk.iter()).cycle().take(900);
    let lines = lines.filter(|(_, _, text, _)| !text.is_empty()).enumerate();
    lines
        .map(|(i, (author, _, text, _))| {
            let mut id = [99; 32];
            id[..2].copy_from_slice(&(i as u16).to_be_bytes());
            let ms = now() - (2000 - i as u64) * 47 * 60_000;
            Message {
                names: names(text),
                to_me: calls_me(text),
                ..message(EventId(id), user(*author), ms, (*text).into())
            }
        })
        .collect()
}

fn message(id: EventId, author: UserId, ms: u64, text: String) -> Message {
    Message {
        id,
        author,
        at: Hlc { ms, c: 0 },
        names: names(&text),
        to_me: author != user(ME) && calls_me(&text),
        text: Some(text),
        edited: false,
        reply: None,
        files: vec![],
        reactions: vec![],
    }
}

fn talk(n: usize) -> Vec<Message> {
    let id = |i: usize| {
        let mut id = [n as u8 + 1; 32];
        id[0] = i as u8;
        EventId(id)
    };
    let lines = TALKS[n].iter().enumerate();
    lines
        .map(|(i, (author, ago, text, reply))| Message {
            reply: reply.map(|to| Reply {
                to: id(to),
                author: Some(user(TALKS[n][to].0)),
                text: Some(TALKS[n][to].2.into()),
            }),
            files: files_of(n, i),
            reactions: reactions_of(n, i),
            ..message(id(i), user(*author), now() - ago * 60_000, (*text).into())
        })
        .collect()
}

fn group() -> Group {
    // Nobody but the first one may decide about her.
    let am_admin = !std::env::args().any(|arg| arg == "--member");
    Group {
        name: "Наши".into(),
        me: user(ME),
        channels: (0..CHANNELS.len())
            .map(|n| Channel {
                id: channel(n),
                name: CHANNELS[n].into(),
                look: worn(n),
                muted: n == 2,
            })
            .collect(),
        rooms: voice::rooms(),
        people: (1..)
            .zip(PEOPLE)
            .map(|(n, (name, online))| Person {
                id: user(n),
                name: name.into(),
                role: household::role_of(n, am_admin),
                is_under_us: am_admin && n != 1 && n != ME,
                suspended: false,
                online,
                avatar: None,
                look: LOOKS[usize::from(n) - 1].map(dressed),
            })
            .collect(),
        gone: household::gone(),
        standing: household::standing(),
        can: match am_admin {
            true => Rights::ALL,
            false => Rights::OF_EVERYONE,
        },
        roles: household::roles(),
        everyone: Rights::OF_EVERYONE,
        founder: Some(user(1)),
        computers: household::computers(),
    }
}

fn dressed((frame, colours, shines, entrance, status): Dress) -> Look {
    Look {
        frame,
        colours: colours.map(|colour| {
            let [_, r, g, b] = colour.to_be_bytes();
            [r, g, b]
        }),
        shines,
        entrance,
        status: status.into(),
    }
}

/// What is written after this word on the command line.
fn after(word: &str) -> Option<String> {
    std::env::args().skip_while(|arg| arg != word).nth(1)
}

/// What the real program keeps on the disk.
struct History {
    updates: UnboundedSender<Update>,
    group: Group,
    talks: Vec<Vec<Message>>,
    /// The channel of the last message that was typed, and how many there were.
    last: (usize, u8),
    /// Files on their way: how much has come and how much there is.
    coming: HashMap<BlobHash, (u64, u64)>,
    /// Files and their small pictures.
    here: HashSet<BlobHash>,
    /// Covers that were chosen here.
    covers: HashMap<BlobHash, Vec<u8>>,
    /// Pictures the window waits for.
    awaited: HashSet<BlobHash>,
    unread: HashMap<ChannelId, Unread>,
    invites: Vec<Invite>,
    decisions: Vec<Decision>,
    space: Space,
    album: Option<Album>,
}

fn own_sets() -> Vec<look::Set> {
    let rainy = Taste {
        place: Some(Place::Forest),
        hour: Some(Hour::Morning),
        weather: Some(Weather::Rain),
        accent: Some(0x5fd38d),
        glass: 88,
        ..Taste::default()
    };
    let bright = Taste {
        place: Some(Place::Steppe),
        hour: Some(Hour::Day),
        sheet: Sheet::Light,
        accent: Some(0xa97bff),
        radius: 0,
        ..Taste::default()
    };
    let set = |name: &str, taste| look::Set {
        name: name.into(),
        taste,
    };
    vec![set("Лес под дождём", rainy), set("Степь", bright)]
}

impl History {
    fn new(updates: UnboundedSender<Update>) -> History {
        let mut history = History {
            updates,
            group: group(),
            talks: (0..TALKS.len()).map(talk).collect(),
            last: (0, 0),
            coming: HashMap::new(),
            here: HashSet::new(),
            covers: HashMap::new(),
            awaited: HashSet::new(),
            album: album::first(),
            invites: household::invites(),
            decisions: household::decisions(),
            space: Space {
                taken: 3_435_973_837,
                limit: 10 << 30,
                automatic: Automatic::Nothing,
                washes: true,
                album: AlbumSpace {
                    taken: 5_046_586_573,
                    coming: 14,
                    is_tight: std::env::args().any(|arg| arg == "--tight"),
                    originals: true,
                },
            },
            unread: HashMap::from([(
                channel(1),
                Unread {
                    messages: 3,
                    mentions: 1,
                },
            )]),
        };
        if std::env::args().any(|arg| arg == "--long") {
            history.talks[0].splice(..0, long_talk());
        }
        if std::env::args().any(|arg| arg == "--packs") {
            history.talks[0] = packs();
            history.talks[0].extend(papers());
        }
        let files: Vec<_> = history.files().cloned().collect();
        for file in files {
            let state = match &*file.name {
                "волны_три_часа.flac" => {
                    history.coming.insert(file.hash, (0, file.size));
                    Delivery::Coming(0)
                }
                "смета.xlsx" => Delivery::Absent,
                "маршрут.gpx" => Delivery::Waiting,
                "за_окном.jpg" | "1_0.jpg" | "котик.jpg" => Delivery::Here,
                name if name.starts_with("2_") => Delivery::Here,
                // Nobody has pressed these films yet.
                "MVI_2144.mp4" | "MVI_2183.mp4" => Delivery::Absent,
                name if name.starts_with("IMG_") || name.starts_with("MVI_") => Delivery::Here,
                _ if file.danger.is_some() || file.picture.is_some() => Delivery::Absent,
                _ => Delivery::Here,
            };
            if state == Delivery::Here || file.name.starts_with("MVI_") {
                history.arrives(small(&file.name));
            }
            if state == Delivery::Here {
                history.arrives(file.hash);
            }
            history.tell(Update::Files(vec![(file.hash, state)]));
        }
        history.tell_the_album();
        history.tell(Update::Unread(history.unread.clone()));
        history.tell(Update::Sets(own_sets()));
        history
    }

    fn files(&self) -> impl Iterator<Item = &File> {
        let messages = self.talks.iter().flatten();
        let photos = self.album.iter().flat_map(|album| &album.photos);
        let sent = messages.flat_map(|message| &message.files);
        sent.chain(photos.map(|photo| &photo.file))
    }

    /// Everything that is on its way comes a little closer.
    fn carry(&mut self) {
        let mut news = vec![];
        let named = self.files().map(|file| (file.hash, small(&file.name)));
        let named: HashMap<_, _> = named.collect();
        self.coming.retain(|file, (come, size)| {
            *come += *size / 40 + 1;
            let is_here = *come >= *size;
            let state = match is_here {
                true => Delivery::Here,
                false => Delivery::Coming(*come),
            };
            news.push((*file, state));
            !is_here
        });
        for (file, state) in &news {
            // The small picture comes long before the file.
            self.arrives(named[file]);
            if *state == Delivery::Here {
                self.arrives(*file);
            }
        }
        if !news.is_empty() {
            self.tell(Update::Files(news));
        }
    }

    fn arrives(&mut self, file: BlobHash) {
        self.here.insert(file);
        if self.awaited.remove(&file) {
            self.see(file);
        }
    }

    fn see(&mut self, hash: BlobHash) {
        if let Some(cover) = self.covers.get(&hash) {
            let bytes = Some(cover.clone().into());
            let picture = hash;
            return self.tell(Update::Seen { picture, bytes });
        }
        if !self.here.contains(&hash) {
            self.awaited.insert(hash);
            return;
        }
        let updates = self.updates.clone();
        std::thread::spawn(move || {
            let bytes = drawn(hash);
            let picture = hash;
            let _ = updates.send(Update::Seen { picture, bytes });
        });
    }

    /// These messages of the channel.
    fn page(&self, channel: ChannelId, shown: Range<usize>, part: impl FnOnce(bool) -> Part) {
        let talk = &self.talks[number(channel)];
        self.tell(Update::Page {
            channel,
            messages: talk[shown.clone()].to_vec(),
            whole: shown.start == 0,
            part: part(shown.end == talk.len()),
        });
    }

    fn place_of(&self, channel: ChannelId, id: EventId) -> usize {
        let mut talk = self.talks[number(channel)].iter();
        let place = talk.position(|message| message.id == id);
        place.expect("the window knows it from here")
    }

    fn search(
        &self,
        words: String,
        channel: Option<ChannelId>,
        before: Option<(Hlc, EventId)>,
        find: Find,
    ) {
        let lower = |text: &str| text.to_lowercase().replace('ё', "е");
        let asked = lower(&words);
        let is_here = |n: usize| channel.is_none_or(|channel| number(channel) == n);
        let talks = self.talks.iter().enumerate().filter(|(n, _)| is_here(*n));
        let all = talks.flat_map(|(n, talk)| talk.iter().map(move |message| (n, message)));
        // There is no model here, so by meaning this counts the words that
        // are somewhere in the message, wherever that is. Enough to see how
        // the panel behaves; the real one is in the core.
        let met = |message: &Message| {
            let text = lower(message.text.as_deref().unwrap_or_default());
            let asked = asked.split_whitespace();
            let met = |word: &str| match find {
                Find::Words => text.split(' ').any(|begun| begun.starts_with(word)),
                Find::Meaning => text.contains(word),
            };
            asked.filter(|word| met(word)).count()
        };
        let enough = |met: usize| match find {
            Find::Words => met == asked.split_whitespace().count(),
            Find::Meaning => met > 0,
        };
        let mut messages: Vec<_> = all
            .filter(|(_, message)| enough(met(message)))
            .filter(|(_, message)| {
                find == Find::Meaning
                    || before.is_none_or(|before| (message.at, message.id) < before)
            })
            .map(|(n, message)| (self::channel(n), message.clone()))
            .collect();
        match find {
            Find::Words => {
                messages.sort_by_key(|(_, message)| std::cmp::Reverse((message.at, message.id)));
            }
            Find::Meaning => messages.sort_by_key(|(_, message)| std::cmp::Reverse(met(message))),
        }
        let more = find == Find::Words && messages.len() > 30;
        messages.truncate(30);
        self.tell(Update::Found {
            words,
            channel,
            find,
            messages,
            more,
            first: before.is_none(),
        });
    }

    fn obey(&mut self, order: Command) {
        let Some(order) = self.keep_stories(order) else {
            return;
        };
        match order {
            Command::Look(Some(channel)) if self.unread.remove(&channel).is_some() => {
                self.tell(Update::Unread(self.unread.clone()));
            }
            Command::Load { channel, count } => {
                let end = self.talks[number(channel)].len();
                self.page(channel, end.saturating_sub(count.max(50))..end, |_| {
                    Part::Last
                });
            }
            Command::Older { channel, before } => {
                let end = self.place_of(channel, before.1);
                self.page(channel, end.saturating_sub(50)..end, |_| Part::Older {
                    before,
                });
            }
            Command::Newer { channel, after } => {
                let start = self.place_of(channel, after.1) + 1;
                let end = self.talks[number(channel)].len().min(start + 50);
                self.page(channel, start..end, |last| Part::Newer { after, last });
            }
            Command::Around { channel, message } => {
                let place = self.place_of(channel, message);
                let end = self.talks[number(channel)].len().min(place + 25);
                self.page(channel, place.saturating_sub(25)..end, |last| {
                    Part::Around { message, last }
                });
            }
            Command::Search {
                words,
                channel,
                before,
                find,
            } => self.search(words, channel, before, find),
            Command::AskCounting => {
                let counted = self.talks.iter().map(Vec::len).sum();
                self.tell(Update::Counting(Some(Counting { counted, left: 0 })));
            }
            Command::Mute { channel, muted } => {
                self.group.channels[number(channel)].muted = muted;
                self.tell(Update::Group(self.group.clone()));
            }
            Command::Send {
                draft,
                channel,
                text,
                reply_to,
                files,
            } => {
                self.last = (number(channel), self.last.1 + 1);
                self.tell(Update::Sent { draft });
                let files: Vec<_> = files.into_iter().map(enclosed).collect();
                let here = files.iter().map(|file| (file.hash, Delivery::Here));
                self.tell(Update::Files(here.collect()));
                self.say(user(ME), text, reply_to, files);
            }
            Command::Fetch(hash) | Command::Take(File { hash, .. }) => {
                let size = self.files().find(|file| file.hash == hash);
                if let Some(size) = size.map(|file| file.size) {
                    self.coming.insert(hash, (0, size));
                    self.tell(Update::Files(vec![(hash, Delivery::Coming(0))]));
                }
            }
            Command::Stop(hash) => {
                self.coming.remove(&hash);
                self.tell(Update::Files(vec![(hash, Delivery::Absent)]));
            }
            Command::LookInside(path) if path.ends_with("котик.jpg") => {
                self.tell(Update::Disguised {
                    path,
                    danger: "это программа",
                });
            }
            Command::See(hash) => self.see(hash),
            Command::Edit { draft, id, text } => {
                self.tell(Update::Sent { draft });
                self.change(id, |message| {
                    (message.text, message.edited) = (Some(text), true);
                });
            }
            Command::React {
                message,
                emoji,
                put,
            } => self.change(message, |message| {
                let all = &mut message.reactions;
                for reaction in all.iter_mut() {
                    reaction.by.retain(|who| *who != user(ME));
                }
                match all.iter_mut().find(|reaction| reaction.emoji == emoji) {
                    Some(reaction) if put => reaction.by.push(user(ME)),
                    None if put => all.push(Reaction {
                        emoji,
                        by: vec![user(ME)],
                    }),
                    _ => {}
                }
                all.retain(|reaction| !reaction.by.is_empty());
            }),
            Command::Delete(id) => self.change(id, |message| message.text = None),
            Command::Picture(picture) => self.tell(Update::Picture(picture.into())),
            Command::Wear(look) => {
                let me = user(ME);
                let mut people = self.group.people.iter_mut();
                if let Some(person) = people.find(|person| person.id == me) {
                    person.look = Some(look);
                }
                self.tell(Update::Group(self.group.clone()));
            }
            other => self.manage(other),
        }
    }

    /// Somebody is always glad to answer, and types for a while.
    fn answering(&self) -> UserId {
        let friends = [1, 6, 5, 2, 7];
        user(friends[usize::from(self.last.1) % friends.len()])
    }

    fn type_answer(&self) {
        let (channel, _) = self.last;
        self.tell(Update::Typing(vec![(
            self::channel(channel),
            self.answering(),
        )]));
    }

    fn answer(&mut self) {
        const ANSWERS: [&str; 5] = [
            "Ага",
            "Ну ты даёшь",
            "@Вася, я за",
            "Ха-ха",
            "Потом расскажешь",
        ];
        let turn = usize::from(self.last.1);
        self.tell(Update::Typing(vec![]));
        let answer = ANSWERS[turn % ANSWERS.len()].into();
        self.say(self.answering(), answer, None, vec![]);
    }

    fn say(&mut self, author: UserId, text: String, to: Option<EventId>, files: Vec<File>) {
        let (channel, _) = self.last;
        let talk = &mut self.talks[channel];
        let mut id = [200 + channel as u8; 32];
        id[0] = talk.len() as u8;
        let reply = to.map(|to| {
            let answered = talk.iter().find(|message| message.id == to);
            Reply {
                to,
                author: answered.map(|message| message.author),
                text: answered.and_then(|message| message.text.clone()),
            }
        });
        let message = Message {
            reply,
            files,
            ..message(EventId(id), author, now(), text)
        };
        talk.push(message.clone());
        self.tell(Update::Message {
            channel: self::channel(channel),
            message,
            new: true,
        });
    }

    fn change(&mut self, id: EventId, change: impl FnOnce(&mut Message)) {
        for n in 0..self.talks.len() {
            let message = self.talks[n].iter_mut().find(|message| message.id == id);
            if let Some(message) = message {
                change(message);
                let message = message.clone();
                self.tell(Update::Message {
                    channel: self::channel(n),
                    message,
                    new: false,
                });
                return;
            }
        }
    }

    fn tell(&self, update: Update) {
        // The window may be gone already.
        let _ = self.updates.send(update);
    }
}

fn enclosed(enclosure: Enclosure) -> File {
    match enclosure {
        Enclosure::File(path) => {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let size = std::fs::metadata(&path).map_or(0, |about| about.len());
            file(&name, size, None)
        }
        Enclosure::Snapshot { name, png } => file(&name, png.len() as u64, None),
    }
}

fn main() {
    let (commands, mut orders) = unbounded_channel();
    let (updates, told) = unbounded_channel();
    let _ = updates.send(Update::Version("0.1.0".into()));
    if let Some(news) = news::first(after("--news")) {
        let _ = updates.send(news);
    }
    if std::env::args().any(|arg| arg == "--first") {
        let _ = updates.send(Update::Outside {
            trouble: None,
            has_group: false,
        });
    } else {
        if std::env::args().any(|arg| arg == "--words") {
            let _ = updates.send(Update::Words(WORDS.into()));
        }
        let _ = updates.send(Update::Group(group()));
        let _ = updates.send(Update::Autostart(true));
    }
    if let Some(file) = after("--picture") {
        let photo = std::fs::read(file).expect("there is no such file");
        let picture = Picture::prepare(&photo).expect("it is not a picture");
        let _ = updates.send(Update::Picture(picture.into()));
    }
    std::thread::spawn(move || {
        let late = after("--come").and_then(|who| who.parse().ok());
        let hall = voice::Hall::new(updates.clone(), late);
        let hall = Arc::new(Mutex::new(hall));
        let history = Arc::new(Mutex::new(History::new(updates.clone())));
        let talk = hall.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(100));
                talk.lock().unwrap().talk();
            }
        });
        let road = history.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(300));
                let mut road = road.lock().unwrap();
                road.carry();
                road.add_one();
            }
        });
        while let Some(order) = orders.blocking_recv() {
            let sent = matches!(order, Command::Send { .. }).then(|| history.clone());
            match order {
                Command::Enter(_)
                | Command::Leave
                | Command::Hush { .. }
                | Command::Sound(_)
                | Command::BeginTrial
                | Command::ListenToTrial
                | Command::EndTrial
                | Command::AskDevices
                | Command::ChooseKey(_)
                | Command::Screens
                | Command::ShowScreen { .. }
                | Command::StopScreen
                | Command::Watch(_) => hall.lock().unwrap().obey(order),
                Command::FetchNews => news::fetch(updates.clone()),
                order => history.lock().unwrap().obey(order),
            }
            if let Some(history) = sent {
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(600));
                    history.lock().unwrap().type_answer();
                    std::thread::sleep(Duration::from_millis(3000));
                    history.lock().unwrap().answer();
                });
            }
        }
    });
    let link = Link {
        commands,
        updates: told,
    };
    let app = gpui_kit::application().with_assets(look::Icons);
    app.run(move |cx| {
        look::init(cx);
        if let Some(file) = after("--look") {
            let saved = std::fs::read_to_string(file).expect("there is no such file");
            look::change(cx, |taste| *taste = look::Taste::from_json(&saved));
        }
        let behind = std::env::args().any(|arg| arg == "--behind");
        let options = WindowOptions {
            focus: !behind,
            show: !behind,
            ..window_options(cx)
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| AppWindow::new(link, window, cx))
        })
        .detach_and_log_err(cx);
    });
}

/// Most of them have something of their own, the first one is as it was made.
fn worn(channel: usize) -> ChannelLook {
    let [icon, colour, place] = [[0, 0, 0], [3, 5, 3], [4, 8, 2], [5, 3, 5], [12, 7, 1]][channel];
    ChannelLook {
        icon,
        colour,
        place,
    }
}
