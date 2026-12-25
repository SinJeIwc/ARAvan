//! The window with made-up friends, for working on how it looks: `just look`.
//! Everything that is typed is really shown, but goes nowhere. With `--first`
//! it is the first screen, as someone without a group sees it, and with
//! `--look FILE` it wears what is written there. `--picture FILE` is what the
//! person has chosen to be behind the window.

use std::collections::HashMap;

use aravan_protocol::{ChannelId, EventId, Hlc, UserId};
use aravan_ui::link::{Channel, Command, Group, Link, Message, Person, Reply, Update};
use aravan_ui::scene::Picture;
use aravan_ui::{AppWindow, look, window_options};
use gpui_kit::{AppContext as _, TaskExt as _, WindowOptions};
use tokio::sync::mpsc::unbounded_channel;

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

fn user(n: u8) -> UserId {
    UserId([n; 32])
}

fn channel(n: usize) -> ChannelId {
    ChannelId(EventId([n as u8; 32]))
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

fn main() {
    let (commands, mut orders) = unbounded_channel();
    let (updates, news) = unbounded_channel();
    if std::env::args().any(|arg| arg == "--first") {
        let _ = updates.send(Update::Outside { trouble: None });
    } else {
        let _ = updates.send(Update::Group(group()));
        let _ = updates.send(Update::Unread(HashMap::from([(channel(1), 3)])));
    }
    if let Some(file) = after("--picture") {
        let photo = std::fs::read(file).expect("there is no such file");
        let picture = Picture::prepare(&photo).expect("it is not a picture");
        let _ = updates.send(Update::Picture(picture.into()));
    }
    std::thread::spawn(move || {
        let mut sent = 0;
        while let Some(order) = orders.blocking_recv() {
            let answer = match order {
                Command::Load { channel: at, .. } => Update::Page {
                    channel: at,
                    messages: talk(usize::from(at.0.0[0])),
                    whole: true,
                    older: false,
                },
                Command::Send {
                    draft,
                    channel,
                    text,
                    ..
                } => {
                    sent += 1;
                    let _ = updates.send(Update::Sent { draft });
                    let message = Message {
                        id: EventId([100 + sent; 32]),
                        author: user(ME),
                        at: Hlc { ms: now(), c: 0 },
                        text: Some(text),
                        edited: false,
                        reply: None,
                    };
                    Update::Message { channel, message }
                }
                Command::Picture(picture) => Update::Picture(picture.into()),
                _ => continue,
            };
            if updates.send(answer).is_err() {
                return;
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
