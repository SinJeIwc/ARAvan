//! The window with made-up friends, for working on how it looks: `just look`.
//! Everything that is typed is really shown and even answered, but goes
//! nowhere. With `--first` it is the first screen, as someone without a group
//! sees it, with `--words` there are 24 words to write down, and with
//! `--look FILE` it wears what is written there.
//! `--picture FILE` is what the person has chosen to be behind the window.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aravan_protocol::{BlobHash, ChannelId, EventId, Hlc, UserId};
use aravan_ui::link::{
    Channel, Command, Delivery, Enclosure, File, Group, Link, Message, Part, Person, Reaction,
    Reply, Shape, Unread, Update,
};
use aravan_ui::scene::Picture;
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
        (8, 58, "В восемь. Кто опоздает, тот играет за медика", None),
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

const PHOTOS: [Photo; 3] = [
    (0, 4, "за_окном.jpg", (3000, 2000), 0.),
    (4, 2, "юрты_утром.jpg", (3000, 2000), 0.35),
    (4, 2, "юрты_вечером.jpg", (1500, 2000), 0.8),
];

fn files_of(talk: usize, message: usize) -> Vec<File> {
    let parcels = PARCELS.into_iter();
    let parcels = parcels
        .filter(|(to, at, ..)| (*to, *at) == (talk, message))
        .map(|(_, _, name, size, danger)| file(name, size << 20, danger));
    let photos = PHOTOS.into_iter();
    let photos = photos
        .filter(|(to, at, ..)| (*to, *at) == (talk, message))
        .map(|(_, _, name, pixels, _)| {
            let preview = BlobHash::of(format!("small {name}").as_bytes());
            let picture = Some(Shape { preview, pixels });
            File {
                picture,
                ..file(name, 3 << 20, None)
            }
        });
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

fn talk(n: usize) -> Vec<Message> {
    let id = |i: usize| {
        let mut id = [n as u8 + 1; 32];
        id[0] = i as u8;
        EventId(id)
    };
    let lines = TALKS[n].iter().enumerate();
    lines
        .map(|(i, (author, ago, text, reply))| Message {
            id: id(i),
            author: user(*author),
            at: Hlc {
                ms: now() - ago * 60_000,
                c: 0,
            },
            text: Some((*text).into()),
            edited: false,
            reply: reply.map(|to| Reply {
                to: id(to),
                author: Some(user(TALKS[n][to].0)),
                text: Some(TALKS[n][to].2.into()),
            }),
            files: files_of(n, i),
            reactions: reactions_of(n, i),
            names: vec![],
            to_me: false,
        })
        .collect()
}

fn group() -> Group {
    Group {
        name: "Наши".into(),
        me: user(ME),
        channels: (0..CHANNELS.len())
            .map(|n| Channel {
                id: channel(n),
                name: CHANNELS[n].into(),
                muted: false,
            })
            .collect(),
        people: (1..)
            .zip(PEOPLE)
            .map(|(n, (name, online))| Person {
                id: user(n),
                name: name.into(),
                admin: n == ME,
                suspended: false,
                online,
                avatar: None,
            })
            .collect(),
    }
}

/// What is written after this word on the command line.
fn after(word: &str) -> Option<String> {
    std::env::args().skip_while(|arg| arg != word).nth(1)
}

/// What the real program keeps on the disk.
struct History {
    updates: UnboundedSender<Update>,
    talks: Vec<Vec<Message>>,
    /// The channel of the last message that was typed, and how many there were.
    last: (usize, u8),
    /// Files on their way: how much has come and how much there is.
    coming: HashMap<BlobHash, (u64, u64)>,
}

impl History {
    fn new(updates: UnboundedSender<Update>) -> History {
        let mut history = History {
            updates,
            talks: (0..TALKS.len()).map(talk).collect(),
            last: (0, 0),
            coming: HashMap::new(),
        };
        let files: Vec<_> = history.files().cloned().collect();
        for file in files {
            let state = match &*file.name {
                "волны_три_часа.flac" => {
                    history.coming.insert(file.hash, (0, file.size));
                    Delivery::Coming(0)
                }
                _ if file.danger.is_some() => Delivery::Absent,
                _ => Delivery::Here,
            };
            history.tell(Update::Files(vec![(file.hash, state)]));
        }
        history
    }

    fn files(&self) -> impl Iterator<Item = &File> {
        let messages = self.talks.iter().flatten();
        messages.flat_map(|message| &message.files)
    }

    /// Everything that is on its way comes a little closer.
    fn carry(&mut self) {
        let mut news = vec![];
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
        if !news.is_empty() {
            self.tell(Update::Files(news));
        }
    }

    fn obey(&mut self, order: Command) {
        match order {
            Command::Load { channel, .. } => {
                let page = Update::Page {
                    channel,
                    messages: self.talks[number(channel)].clone(),
                    whole: true,
                    part: Part::Last,
                };
                self.tell(page);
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
            Command::Fetch(hash) => {
                let size = self.files().find(|file| file.hash == hash);
                if let Some(size) = size.map(|file| file.size) {
                    self.coming.insert(hash, (0, size));
                    self.tell(Update::Files(vec![(hash, Delivery::Coming(0))]));
                }
            }
            Command::See(hash) => {
                let asked = PHOTOS.iter().find_map(|(_, _, name, pixels, hour)| {
                    let small = hash == BlobHash::of(format!("small {name}").as_bytes());
                    let size = if small { 600 } else { 1500 };
                    let size = (size * pixels.0 / pixels.1, size);
                    let is_this = small || hash == BlobHash::of(name.as_bytes());
                    is_this.then(|| photo(*hour, size))
                });
                let (picture, bytes) = (hash, asked);
                self.tell(Update::Seen { picture, bytes });
            }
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
            _ => {}
        }
    }

    /// Somebody is always glad to answer.
    fn answer(&mut self) {
        const ANSWERS: [&str; 5] = ["Ага", "Ну ты даёшь", "Я за", "Ха-ха", "Потом расскажешь"];
        let turn = usize::from(self.last.1);
        let friends = [1, 6, 5, 2, 7];
        let friend = user(friends[turn % friends.len()]);
        self.say(friend, ANSWERS[turn % ANSWERS.len()].into(), None, vec![]);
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
            id: EventId(id),
            author,
            at: Hlc { ms: now(), c: 0 },
            text: Some(text),
            edited: false,
            reply,
            files,
            reactions: vec![],
            names: vec![],
            to_me: false,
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
    let (updates, news) = unbounded_channel();
    if std::env::args().any(|arg| arg == "--first") {
        let _ = updates.send(Update::Outside { trouble: None });
    } else {
        if std::env::args().any(|arg| arg == "--words") {
            let _ = updates.send(Update::Words(WORDS.into()));
        }
        let _ = updates.send(Update::Group(group()));
        let _ = updates.send(Update::Unread(HashMap::from([(
            channel(1),
            Unread {
                messages: 3,
                mentions: 0,
            },
        )])));
    }
    if let Some(file) = after("--picture") {
        let photo = std::fs::read(file).expect("there is no such file");
        let picture = Picture::prepare(&photo).expect("it is not a picture");
        let _ = updates.send(Update::Picture(picture.into()));
    }
    std::thread::spawn(move || {
        let history = Arc::new(Mutex::new(History::new(updates)));
        let road = history.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(300));
                road.lock().unwrap().carry();
            }
        });
        while let Some(order) = orders.blocking_recv() {
            let sent = matches!(order, Command::Send { .. }).then(|| history.clone());
            history.lock().unwrap().obey(order);
            if let Some(history) = sent {
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(1600));
                    history.lock().unwrap().answer();
                });
            }
        }
    });
    let link = Link {
        commands,
        updates: news,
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
