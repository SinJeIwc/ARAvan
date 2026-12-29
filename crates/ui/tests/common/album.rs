//! The shared album, as the program would tell about it.

use aravan_protocol::{BlobHash, EventId, StoryCard, Taken};
use aravan_ui::link::{Album, File, Photo, Shape, Story};

use super::{BORYA, NOON, channel_id, user};

pub const ALBUM: u8 = 40;
/// Days since the first of January 1970: the third of August 2026.
pub const AUGUST: i32 = 20_668;

pub fn album(stories: Vec<Story>, photos: Vec<Photo>) -> Album {
    Album {
        channel: channel_id(ALBUM),
        muted: false,
        author: user(BORYA),
        stories,
        photos,
        strays: 0,
        is_tight: false,
    }
}

pub fn story_id(n: u8) -> EventId {
    EventId([100 + n; 32])
}

pub fn story(n: u8, name: &str) -> Story {
    Story {
        id: story_id(n),
        author: user(BORYA),
        card: StoryCard {
            name: name.into(),
            ..StoryCard::default()
        },
        made_ms: NOON + u64::from(n),
    }
}

pub fn photo_id(n: u8) -> EventId {
    EventId([n; 32])
}

/// Nobody knows when it was taken, and it belongs to the event `story`.
pub fn photo(n: u8, author: u8, story: u8) -> Photo {
    let picture = Shape {
        pixels: Some((1200, 900)),
        preview: Some(BlobHash([n; 32])),
        plays: false,
    };
    Photo {
        id: photo_id(n),
        author: user(author),
        added_ms: NOON + u64::from(n),
        story: Some(story_id(story)),
        file: File {
            hash: BlobHash([200 - n; 32]),
            name: format!("IMG_{n}.jpg"),
            size: 3 << 20,
            picture: Some(picture),
            danger: None,
            pretends: false,
            blocked: false,
        },
        taken: Taken::Unknown,
        seconds: None,
    }
}

/// `second` is counted from the midnight that began this day.
pub fn taken(day: i32, second: i64, photo: Photo) -> Photo {
    Photo {
        taken: Taken::Moment(i64::from(day) * 86_400 + second),
        ..photo
    }
}
