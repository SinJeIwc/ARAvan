//! The shared album, as the program would tell about it.

use aravan_protocol::{BlobHash, EventId, Right, Rights, StoryCard, Taken};
use aravan_ui::link::{Album, File, Photo, Shape, Story, Update};
use gpui_kit::{ElementId, TestAppContext};

use super::{BORYA, Desk, ME, NOON, channel_id, group, id, open_group, user};

pub const ALBUM: u8 = 40;
pub const HOUR: i64 = 3_600;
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
        cover: None,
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
            voice: false,
        },
        taken: Taken::Unknown,
        seconds: None,
        copies: vec![],
    }
}

/// `second` is counted from the midnight that began this day.
pub fn taken(day: i32, second: i64, photo: Photo) -> Photo {
    Photo {
        taken: Taken::Moment(i64::from(day) * 86_400 + second),
        ..photo
    }
}

/// Two of the third of August, one of the fifth, and one that nobody knows the
/// day of. The first is ours.
pub fn four() -> Album {
    let photos = vec![
        taken(AUGUST, 10 * HOUR, photo(1, ME, 1)),
        taken(AUGUST, 12 * HOUR + 1_800, photo(2, BORYA, 1)),
        photo(3, BORYA, 1),
        taken(AUGUST + 2, 9 * HOUR, photo(4, BORYA, 2)),
    ];
    album(vec![story(1, "Море"), story(2, "Дача")], photos)
}

pub fn open_with(cx: &mut TestAppContext, album: Album) -> Desk<'_> {
    let mut desk = open_group(cx);
    desk.resize(1200., 900.);
    desk.hear(Update::Album(Some(album.into())));
    desk.orders();
    desk
}

/// The photo on the wall.
pub fn frame(n: u8) -> ElementId {
    id("photo", photo_id(n).0)
}

pub fn with_rights(rights: &[Right]) -> Update {
    let mut group = group();
    group.can = Rights::of(rights);
    Update::Group(group)
}

/// The window names the year only when it is not the current one.
pub fn august(words: &str) -> String {
    match jiff::ZonedDateTime::now().year() {
        2026 => words.into(),
        _ => { ["августа", "сентября"].iter() }.fold(words.into(), |words: String, month| {
            words.replace(month, &format!("{month} 2026"))
        }),
    }
}

/// From the road to all photos.
pub fn open_all(desk: &mut Desk) {
    desk.click("stories");
    desk.settle();
    desk.click(("stories-view", 1usize));
    desk.settle();
}
