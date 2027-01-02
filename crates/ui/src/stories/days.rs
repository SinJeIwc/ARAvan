//! Which photos were taken on which day, and in which order the events go.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use aravan_protocol::{EventId, Taken};
use gpui_kit::SharedString;
use jiff::civil::Date;

use super::when;
use crate::link::{Album, Photo};

pub struct Day {
    /// `None` is for those that nobody knows the day of.
    pub day: Option<i32>,
    /// Their numbers in the album.
    pub photos: Vec<usize>,
}

/// Those of the photos that are wanted, from the first day to the last one and
/// then without a day. A photo that several friends have added is there once.
pub fn days(album: &Album, wanted: impl Fn(&Photo) -> bool) -> Vec<Day> {
    let mut seen = HashSet::new();
    let photos = album.photos.iter().enumerate();
    let photos = photos.filter(|(_, photo)| wanted(photo) && seen.insert(photo.file.hash));
    let mut known: BTreeMap<i32, Vec<usize>> = BTreeMap::new();
    let mut lost = vec![];
    for (n, photo) in photos {
        match photo.taken.day().filter(|_| photo.taken.is_real()) {
            Some(day) => known.entry(day).or_default().push(n),
            None => lost.push(n),
        }
    }
    let known = known.into_iter().map(|(day, mut photos)| {
        // The rest of the day is as good a place as any if the hour is unknown.
        photos.sort_by_key(|n| when::second(album.photos[*n].taken));
        Day {
            day: Some(day),
            photos,
        }
    });
    let lost = Day {
        day: None,
        photos: lost,
    };
    let lost = (!lost.photos.is_empty()).then_some(lost);
    known.chain(lost).collect()
}

/// An event on the road.
#[derive(Clone, Debug, PartialEq)]
pub struct Stop {
    pub id: EventId,
    /// Its number in the album.
    pub story: usize,
    /// The first day and the last one, if there is anything to know them from.
    pub days: Option<(i32, i32)>,
    /// If nobody knows its days, it is where it was made.
    pub begins: i32,
    /// The same days without the long times when nothing was photographed.
    pub stretches: Vec<(i32, i32)>,
}

impl Stop {
    pub fn days_in_words(&self, today: Date) -> Option<SharedString> {
        let (first, last) = self.days?;
        let days = (when::date_of(first)?, when::date_of(last)?);
        Some(when::span(days, today).into())
    }
}

/// If nothing was photographed for so many days, it was not one trip, or the
/// clock of somebody's camera was wrong.
const BREAK: i32 = 14;

fn stretches(days: BTreeSet<i32>) -> Vec<(i32, i32)> {
    let mut stretches: Vec<(i32, i32)> = vec![];
    for day in days {
        match stretches.last_mut() {
            Some((_, last)) if day - *last <= BREAK => *last = day,
            _ => stretches.push((day, day)),
        }
    }
    stretches
}

/// All events from the first one to the last one.
pub fn road(album: &Album) -> Vec<Stop> {
    let stories = album.stories.iter().enumerate();
    let stops = stories.map(|(story, it)| Stop {
        id: it.id,
        story,
        days: None,
        begins: day_of_making(it.made_ms),
        stretches: vec![],
    });
    let mut stops: Vec<_> = stops.collect();
    let mut days: HashMap<EventId, BTreeSet<i32>> = HashMap::new();
    for photo in &album.photos {
        let day = photo.taken.day().filter(|_| photo.taken.is_real());
        if let (Some(story), Some(day)) = (photo.story, day) {
            days.entry(story).or_default().insert(day);
        }
    }
    for stop in &mut stops {
        let mut days = days.remove(&stop.id).unwrap_or_default();
        // A camera may have a wrong clock, but a person knows when it was.
        let said = Taken::Day(album.stories[stop.story].card.day.unwrap_or(i32::MAX));
        let said = said.day().filter(|_| said.is_real());
        days.extend(said);
        let ends = days.first().copied().zip(days.last().copied());
        stop.days = ends.map(|(first, last)| match said {
            Some(said) => (said, last),
            None => (first, last),
        });
        stop.begins = stop.days.map_or(stop.begins, |(first, _)| first);
        stop.stretches = stretches(days);
    }
    stops.sort_by_key(|stop| {
        let made = album.stories[stop.story].made_ms;
        (stop.begins, made, stop.story)
    });
    stops
}

/// A clock may be wrong, but the line of months needs a day of a calendar.
fn day_of_making(ms: u64) -> i32 {
    const DAY_MS: u64 = 24 * 60 * 60 * 1000;
    let day = i32::try_from(ms / DAY_MS).unwrap_or(i32::MAX);
    match Taken::Day(day).is_real() {
        true => day,
        false => 0,
    }
}

#[cfg(test)]
mod tests {
    use aravan_protocol::{BlobHash, ChannelId, StoryCard, UserId};

    use super::*;
    use crate::link::{File, Story};

    const DAY: i64 = 86_400;

    fn album(photos: &[(u8, Taken)]) -> Album {
        let photos = photos.iter().enumerate();
        let photos = photos.map(|(n, (file, taken))| Photo {
            id: EventId([n as u8; 32]),
            author: UserId([1; 32]),
            added_ms: n as u64,
            story: None,
            file: File {
                hash: BlobHash([*file; 32]),
                name: String::new(),
                size: 1,
                picture: None,
                danger: None,
                pretends: false,
                blocked: false,
                voice: false,
            },
            taken: *taken,
            seconds: None,
            copies: vec![],
        });
        Album {
            channel: ChannelId(EventId([9; 32])),
            muted: false,
            author: UserId([1; 32]),
            stories: vec![],
            photos: photos.collect(),
            strays: 0,
            is_tight: false,
        }
    }

    /// The day that somebody has named, the day it was made, and the days of
    /// its photos.
    fn events(events: &[(Option<i32>, u64, &[Taken])]) -> Album {
        let photos = events.iter().enumerate().flat_map(|(n, (.., photos))| {
            let photos = photos.iter().enumerate();
            photos.map(move |(m, taken)| (n, (n * 10 + m) as u8, *taken))
        });
        let photos: Vec<_> = photos.collect();
        let taken: Vec<_> = photos
            .iter()
            .map(|(_, file, taken)| (*file, *taken))
            .collect();
        let mut album = album(&taken);
        let id = |n: usize| EventId([100 + n as u8; 32]);
        for (photo, (event, ..)) in album.photos.iter_mut().zip(&photos) {
            photo.story = Some(id(*event));
        }
        let events = events.iter().enumerate();
        album.stories = events
            .map(|(n, (day, made, _))| Story {
                id: id(n),
                author: UserId([1; 32]),
                card: StoryCard {
                    day: *day,
                    ..StoryCard::default()
                },
                cover: None,
                made_ms: made * DAY as u64 * 1000,
            })
            .collect();
        album
    }

    #[test]
    fn events_go_by_their_days_and_not_by_when_they_were_made() {
        let album = events(&[
            (
                None,
                900,
                &[Taken::Day(505), Taken::Day(500), Taken::Unknown],
            ),
            // It has no photos yet.
            (None, 600, &[]),
            (Some(400), 901, &[]),
            // Its camera believes that it is 1970.
            (Some(700), 902, &[Taken::Day(3), Taken::Day(702)]),
            (Some(i32::MAX), 100, &[Taken::Moment(i64::MIN)]),
        ]);
        let stops = road(&album).into_iter();
        let stops: Vec<_> = stops.map(|stop| (stop.story, stop.days)).collect();
        let expected = [
            (4, None),
            (2, Some((400, 400))),
            (0, Some((500, 505))),
            (1, None),
            (3, Some((700, 702))),
        ];
        assert_eq!(stops, expected);
    }

    #[test]
    fn event_falls_apart_where_nothing_was_for_long() {
        let days = [510, 500, 3, 524, 539].map(Taken::Day);
        let album = events(&[(None, 900, &days), (Some(400), 900, &[Taken::Day(402)])]);
        let stops = road(&album);
        assert_eq!(stops[0].stretches, [(3, 3), (500, 524), (539, 539)]);
        assert_eq!(stops[1].stretches, [(400, 402)]);
    }

    fn numbers(album: &Album) -> Vec<(Option<i32>, Vec<usize>)> {
        let days = days(album, |_| true).into_iter();
        days.map(|day| (day.day, day.photos)).collect()
    }

    #[test]
    fn photos_of_a_day_go_by_the_clock() {
        let album = album(&[
            (1, Taken::Unknown),
            (2, Taken::Moment(5 * DAY + 70)),
            // Only the day is known, and not the hour.
            (3, Taken::Day(5)),
            (4, Taken::Moment(5 * DAY + 60)),
            (5, Taken::Moment(DAY)),
            // Taken in one burst: they stay as they were added.
            (6, Taken::Moment(5 * DAY + 60)),
            (7, Taken::Moment(i64::MAX)),
        ]);
        let expected = [
            (Some(1), vec![4]),
            (Some(5), vec![3, 5, 1, 2]),
            (None, vec![0, 6]),
        ];
        assert_eq!(numbers(&album), expected);
    }

    #[test]
    fn same_photo_is_shown_once() {
        let moment = Taken::Moment(DAY);
        let album = album(&[(1, moment), (2, moment), (1, moment), (1, Taken::Unknown)]);
        assert_eq!(numbers(&album), [(Some(1), vec![0, 1])]);
    }
}
