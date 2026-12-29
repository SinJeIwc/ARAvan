//! What made-up friends have photographed. With `--fresh` nobody has made the
//! album yet, and with `--tight` the disk is almost full.

use aravan_protocol::{StoryCard, Taken};
use aravan_ui::link::{Album, Photo, Story};
use jiff::civil::date;

use super::*;

/// The number of its channel.
const ALBUM: usize = 40;
const DAY: i64 = 86_400;

/// Its name, the number of its place and of its hour, who was there, its days,
/// and how many photos were taken on each.
type Event = (
    &'static str,
    u8,
    u8,
    &'static [u8],
    &'static [((i16, i8, i8), usize)],
);

const EVENTS: [Event; 7] = [
    (
        "Новый год у Ани",
        2,
        4,
        &[1, 2, 3, 5],
        &[((2025, 12, 31), 7), ((2026, 1, 1), 4)],
    ),
    ("Концерт в парке", 5, 3, &[7, 4], &[((2026, 5, 16), 9)]),
    (
        "Поход к озеру",
        3,
        1,
        &[3, 6, 8, 1],
        &[((2026, 6, 20), 11), ((2026, 6, 21), 7)],
    ),
    (
        "Море",
        4,
        2,
        &[5, 7, 3, 2, 4],
        &[((2026, 8, 3), 6), ((2026, 8, 5), 9), ((2026, 8, 9), 5)],
    ),
    ("Дача у Миры", 3, 3, &[7, 1, 6], &[((2026, 9, 12), 12)]),
    ("Каток", 0, 0, &[], &[]),
    (
        "День рождения Гены",
        1,
        4,
        &[4, 3, 8],
        &[((2026, 12, 5), 10)],
    ),
];
/// Those that belong nowhere.
const ALONE: usize = 3;
/// Every so many of them is a film.
const FILMS: usize = 13;

fn event_id(n: usize) -> EventId {
    EventId([140 + n as u8; 32])
}

/// Days since the first of January 1970.
fn day((year, month, day): (i16, i8, i8)) -> i32 {
    let since = date(year, month, day).since(date(1970, 1, 1));
    since.map_or(0, |span| span.get_days())
}

/// One picture of the album: its number, the event, the day, and which it is on
/// that day of how many.
struct Frame {
    n: usize,
    event: Option<usize>,
    day: Option<i32>,
    turn: (usize, usize),
}

fn frames() -> Vec<Frame> {
    let events = EVENTS.iter().enumerate();
    let taken = events.flat_map(|(event, (.., days))| {
        let days = days.iter();
        days.flat_map(move |(date, count)| {
            (0..*count).map(move |turn| (Some(event), Some(day(*date)), (turn, *count)))
        })
    });
    // Two of the trip have come from a messenger, which forgets the time.
    let lost = (0..2).map(|turn| (Some(2), None, (turn, 2)));
    let alone = (0..ALONE).map(|turn| (None, Some(day((2026, 10, 3))), (turn, ALONE)));
    let all = taken.chain(lost).chain(alone).enumerate();
    all.map(|(n, (event, day, turn))| Frame {
        n,
        event,
        day,
        turn,
    })
    .collect()
}

impl Frame {
    fn name(&self) -> String {
        match self.plays() {
            true => format!("MVI_{:04}.mp4", 2_100 + self.n),
            false => format!("IMG_{:04}.jpg", 2_100 + self.n),
        }
    }

    fn plays(&self) -> bool {
        self.n % FILMS == 5
    }

    fn pixels(&self) -> (u32, u32) {
        const SIDES: [(u32, u32); 7] = [
            (4000, 3000),
            (3000, 2000),
            (3000, 4000),
            (4000, 2250),
            (3000, 3000),
            (4000, 3000),
            (2250, 4000),
        ];
        match self.plays() {
            true => (1920, 1080),
            false => SIDES[self.n * 5 % SIDES.len()],
        }
    }

    /// From the morning to the night, as [`photo`] understands it.
    fn hour(&self) -> f32 {
        self.turn.0 as f32 / self.turn.1.max(2) as f32
    }

    fn photo(&self) -> Photo {
        let who = self.event.map_or(&[1u8, 6][..], |event| EVENTS[event].3);
        let author = user(who[(self.n * 3 + self.n / 4) % who.len()]);
        let name = self.name();
        let mut file = pictured(&name, self.pixels());
        if self.plays() {
            file.size = 86 << 20;
            file.picture = file.picture.map(|shape| Shape {
                plays: true,
                ..shape
            });
        }
        let second = 9 * 3_600 + (self.hour() * 13. * 3_600.) as i64;
        let mut id = [240; 32];
        id[1] = self.n as u8;
        Photo {
            id: EventId(id),
            author,
            added_ms: now() - (400 - self.n as u64) * 3_600_000,
            story: self.event.map(event_id),
            file,
            taken: match self.day {
                Some(day) => Taken::Moment(i64::from(day) * DAY + second),
                None => Taken::Unknown,
            },
            seconds: self.plays().then_some(17 + self.n as u32),
        }
    }
}

/// What is drawn in them.
pub fn shots() -> impl Iterator<Item = Shot> {
    frames().into_iter().map(|frame| Shot {
        name: frame.name(),
        pixels: frame.pixels(),
        hour: frame.hour(),
    })
}

pub fn first() -> Option<Album> {
    let says = |word: &str| std::env::args().any(|arg| arg == word);
    if says("--fresh") {
        return None;
    }
    let events = EVENTS.iter().enumerate();
    let stories = events.map(|(n, (name, place, hour, ..))| Story {
        id: event_id(n),
        author: user(EVENTS[n].3.first().copied().unwrap_or(ME)),
        card: StoryCard {
            name: (*name).into(),
            // Nobody has taken anything there yet.
            day: EVENTS[n].4.is_empty().then(|| day((2026, 11, 21))),
            place: *place,
            hour: *hour,
        },
        made_ms: now() - (500 - n as u64) * 3_600_000,
    });
    let photos = frames().iter().map(Frame::photo).collect();
    Some(Album {
        stories: stories.collect(),
        photos,
        is_tight: says("--tight"),
        ..empty()
    })
}

fn empty() -> Album {
    Album {
        channel: channel(ALBUM),
        muted: false,
        author: user(ME),
        stories: vec![],
        photos: vec![],
        strays: 0,
        is_tight: false,
    }
}

impl History {
    pub fn tell_the_album(&self) {
        self.tell(Update::Album(self.album.clone().map(Arc::new)));
    }

    /// Returns the command if it is not about the album.
    pub fn keep_stories(&mut self, order: Command) -> Option<Command> {
        let mut shown = None;
        match (order, &mut self.album) {
            (Command::MakeStories, album) => {
                *album = Some(empty());
                shown = Some(Update::Show(channel(ALBUM)));
            }
            (Command::DeleteChannel(gone), album) if gone == channel(ALBUM) => *album = None,
            (Command::Mute { channel, muted }, Some(album)) if channel == album.channel => {
                album.muted = muted;
            }
            (Command::AddStory(card), Some(album)) => {
                let id = event_id(EVENTS.len() + album.stories.len());
                album.stories.push(Story {
                    id,
                    author: user(ME),
                    card,
                    made_ms: now(),
                });
                shown = Some(Update::ShowStory(id));
            }
            (Command::ChangeStory { story, card }, Some(album)) => {
                let story = album.stories.iter_mut().find(|it| it.id == story);
                story.into_iter().for_each(|it| it.card = card.clone());
            }
            (Command::DeleteStory(story), Some(album)) => {
                album.stories.retain(|it| it.id != story);
                let photos = album.photos.iter_mut();
                let left = photos.filter(|photo| photo.story == Some(story));
                left.for_each(|photo| photo.story = None);
            }
            (Command::DeletePhotos(gone), Some(album)) => {
                album.photos.retain(|photo| !gone.contains(&photo.id));
            }
            (Command::ChangePhotos(changes), Some(album)) => {
                for change in changes {
                    let mut photos = album.photos.iter_mut();
                    if let Some(photo) = photos.find(|photo| photo.id == change.photo) {
                        (photo.story, photo.taken) = (change.story, change.taken);
                    }
                }
            }
            (Command::AskKeepers(file), _) => {
                self.tell(Update::Keepers {
                    file,
                    by: vec![user(5)],
                });
                return None;
            }
            (Command::Keep(file), _) => return Some(Command::Fetch(file)),
            (Command::SaveStory { folder, .. }, _) => {
                let folder = folder.file_name().unwrap_or_default();
                self.tell(Update::StorySaved {
                    folder: folder.to_string_lossy().into(),
                    saved: 18,
                    absent: 2,
                });
                return None;
            }
            (order, _) => return Some(order),
        }
        self.tell_the_album();
        shown.into_iter().for_each(|update| self.tell(update));
        None
    }
}
