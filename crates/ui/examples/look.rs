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
    Channel, Command, Delivery, Enclosure, File, Group, Link, Message, Part, Person, Reply, Unread,
    Update,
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

fn files_of(talk: usize, message: usize) -> Vec<File> {
    let all = PARCELS.into_iter();
    all.filter(|(to, at, ..)| (*to, *at) == (talk, message))
        .map(|(_, _, name, size, danger)| file(name, size << 20, danger))
        .collect()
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
            reactions: vec![],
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
            Command::Edit { draft, id, text } => {
                self.tell(Update::Sent { draft });
                self.change(id, |message| {
                    (message.text, message.edited) = (Some(text), true);
                });
            }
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
