//! What made-up friends have photographed. With `--fresh` nobody has made the
//! album yet, and with `--tight` the disk is almost full. With `--batch` some
//! photos have been chosen already when the person wants to add them. With
//! `--strays` somebody else has made an album at the same moment. With
//! `--years` it all has happened again and again, and there are 5000 photos;
//! with `--busy` a friend adds more, so the window hears about it all the time.

use aravan_protocol::{BlobHash, Cover, StoryCard, Taken};
use aravan_ui::link::{self, Adding, Album, Photo, Story, Where};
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
/// The day, the first hour and how many there are.
type Roll = (Option<(i16, i8, i8)>, i64, usize);

/// What `--batch` has.
const BATCH: [Roll; 4] = [
    (Some((2026, 9, 13)), 9, 6),
    (Some((2026, 12, 19)), 15, 22),
    (Some((2026, 12, 20)), 11, 12),
    (None, 0, 3),
];

/// How often everything has happened.
fn times() -> usize {
    if says("--years") { 64 } else { 1 }
}

/// Days between one time and the next.
const APART: i32 = 17;

fn says(word: &str) -> bool {
    std::env::args().any(|arg| arg == word)
}

fn numbered(kind: u8, n: usize) -> EventId {
    let mut id = [kind; 32];
    id[1..3].copy_from_slice(&(n as u16).to_be_bytes());
    EventId(id)
}

fn event_id(n: usize) -> EventId {
    numbered(140, n)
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
    let once = &once();
    let again = (0..times()).flat_map(|time| {
        once.iter().map(move |frame| Frame {
            n: frame.n + time * once.len(),
            event: frame.event.map(|event| event + time * EVENTS.len()),
            day: frame.day.map(|day| day - time as i32 * APART),
            turn: frame.turn,
        })
    });
    again.collect()
}

fn once() -> Vec<Frame> {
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
        let event = self.event.map(|event| EVENTS[event % EVENTS.len()]);
        let who = event.map_or(&[1u8, 6][..], |event| event.3);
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
        Photo {
            id: numbered(240, self.n),
            author,
            added_ms: now() - (10_000 - self.n as u64) * 3_600_000,
            story: self.event.map(event_id),
            file,
            taken: match self.day {
                Some(day) => Taken::Moment(i64::from(day) * DAY + second),
                None => Taken::Unknown,
            },
            seconds: self.plays().then_some(17 + self.n as u32),
            copies: vec![],
        }
    }
}

/// What is drawn in them.
pub fn shots() -> impl Iterator<Item = Shot> {
    let added = batch().into_iter().map(|(name, _, n)| Shot {
        name,
        pixels: BATCHED,
        hour: hour_of(n),
    });
    let shown = frames().into_iter().map(|frame| Shot {
        name: frame.name(),
        pixels: frame.pixels(),
        hour: frame.hour(),
    });
    shown.chain(added)
}

const BATCHED: (u32, u32) = (4000, 3000);

fn hour_of(n: usize) -> f32 {
    n as f32 * 0.37 % 1.
}

/// Their names, when they were taken, and their numbers.
fn batch() -> Vec<(String, Taken, usize)> {
    let days = BATCH.into_iter().flat_map(|(date, hour, count)| {
        (0..count as i64).map(move |turn| match date {
            Some(date) => {
                let second = (hour * 60 + turn * 17) * 60;
                Taken::Moment(i64::from(day(date)) * DAY + second)
            }
            None => Taken::Unknown,
        })
    });
    let all = days.enumerate();
    all.map(|(n, taken)| match taken {
        Taken::Unknown => (format!("photo_{n}@telegram.jpg"), taken, n),
        _ => (format!("DSC_{:04}.jpg", 7_000 + n), taken, n),
    })
    .collect()
}

pub fn first() -> Option<Album> {
    if says("--fresh") {
        return None;
    }
    let events = EVENTS.iter().cycle().take(times() * EVENTS.len());
    let stories = events
        .enumerate()
        .map(|(n, (name, place, hour, who, days))| {
            let time = (n / EVENTS.len()) as i32;
            Story {
                id: event_id(n),
                author: user(who.first().copied().unwrap_or(ME)),
                card: StoryCard {
                    name: (*name).into(),
                    // Nobody has taken anything there yet.
                    day: (days.is_empty()).then(|| day((2026, 11, 21)) - time * APART),
                    place: *place,
                    hour: *hour,
                },
                cover: None,
                made_ms: now() - (11_000 - n as u64) * 3_600_000,
            }
        });
    let photos = frames().iter().map(Frame::photo).collect();
    Some(Album {
        stories: stories.collect(),
        photos,
        is_tight: says("--tight"),
        strays: if says("--strays") { 12 } else { 0 },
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

fn chosen() -> Vec<link::Shot> {
    let shots = batch().into_iter().map(|(name, taken, n)| link::Shot {
        id: n as u64,
        name,
        trouble: None,
        taken,
        seconds: (n == 9).then_some(24),
        plays: n == 9,
        preview: Some(photo(hour_of(n), (240, 180))),
        pixels: Some(BATCHED),
    });
    let words = link::Shot {
        id: 1_000,
        name: "список покупок.txt".into(),
        trouble: Some(
            "«список покупок.txt» — не снимок и не видео, а в «Историях» только они.".into(),
        ),
        taken: Taken::Unknown,
        seconds: None,
        plays: false,
        preview: None,
        pixels: None,
    };
    shots.chain([words]).collect()
}

impl History {
    /// A photo more, three times a second.
    pub fn add_one(&mut self) {
        if let Some(album) = self.album.as_mut().filter(|_| says("--busy")) {
            let mut photo = album.photos[album.photos.len() / 2].clone();
            photo.id = numbered(242, album.photos.len());
            photo.file.hash = BlobHash(photo.id.0);
            album.photos.push(photo);
            self.tell_the_album();
        }
    }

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
                    cover: None,
                    made_ms: now(),
                });
                shown = Some(Update::ShowStory(id));
            }
            (Command::ChangeStory { story, card }, Some(album)) => {
                let story = album.stories.iter_mut().find(|it| it.id == story);
                story.into_iter().for_each(|it| it.card = card.clone());
            }
            (Command::SetCover { story, cover }, Some(album)) => {
                let story = album.stories.iter_mut().find(|it| it.id == story);
                let cover = cover.map(|new| {
                    let picture = BlobHash([200 + self.covers.len() as u8; 32]);
                    self.covers.insert(picture, new.picture);
                    let photo = new.photo;
                    Cover { picture, photo }
                });
                story.into_iter().for_each(|it| it.cover = cover);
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
            (Command::AskSpace, Some(_)) if says("--batch") => {
                let updates = self.updates.clone();
                std::thread::spawn(move || {
                    let _ = updates.send(Update::Shots {
                        shots: chosen(),
                        left: 0,
                    });
                });
                return Some(Command::AskSpace);
            }
            (Command::GatherStrays, Some(album)) => album.strays = 0,
            (Command::ExamineFile { .. }, Some(_)) => {
                let shots = chosen().into_iter().take(1).collect();
                self.tell(Update::Shots { shots, left: 0 });
                return None;
            }
            (Command::KeepOriginals(originals), _) => {
                self.space.album.originals = originals;
                self.tell(Update::Space(self.space));
                return None;
            }
            (Command::Wash(washes), _) => {
                self.space.washes = washes;
                self.tell(Update::Space(self.space));
                return None;
            }
            (Command::AddShots { stories, shots, .. }, Some(album)) => {
                let new: Vec<_> = (0..stories.len())
                    .map(|n| event_id(EVENTS.len() + album.stories.len() + n))
                    .collect();
                let cards = new.iter().zip(stories);
                album.stories.extend(cards.map(|(id, card)| Story {
                    id: *id,
                    author: user(ME),
                    card,
                    cover: None,
                    made_ms: now(),
                }));
                let names = batch();
                let all = shots.len();
                let photos = shots.into_iter().filter_map(|shot| {
                    let (name, _, n) = names.get(shot.shot as usize)?;
                    Some(Photo {
                        id: numbered(241, *n),
                        author: user(ME),
                        added_ms: now(),
                        story: match shot.to {
                            Where::Story(story) => Some(story),
                            Where::New(n) => new.get(n).copied(),
                            Where::Nowhere => None,
                        },
                        file: pictured(name, BATCHED),
                        taken: shot.taken,
                        seconds: None,
                        copies: vec![],
                    })
                });
                album.photos.extend(photos);
                let files = album.photos.iter().map(|photo| photo.file.clone());
                let small = files.filter_map(|file| file.picture?.preview);
                self.here.extend(small);
                let updates = self.updates.clone();
                std::thread::spawn(move || {
                    for done in 0..=all {
                        let _ = updates.send(Update::Adding(Adding {
                            all,
                            done,
                            ..Adding::default()
                        }));
                        std::thread::sleep(Duration::from_millis(180));
                    }
                });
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
