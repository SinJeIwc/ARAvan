//! The album of the group: events and when the photos in them were taken.

use serde::{Deserialize, Serialize};

use crate::ids::{BlobHash, EventId};

pub const MAX_STORY_SIGNS: usize = 60;

const DAY_SECONDS: i64 = 24 * 60 * 60;
/// From the first day of the year 1 to the last one of the year 9999.
const DAYS: std::ops::RangeInclusive<i32> = -719_162..=2_932_896;

/// What everybody sees of an event before its photos. The numbers are in
/// docs/protocol; zero is as usual, and so is one that a program does not know.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct StoryCard {
    pub name: String,
    /// When it was, if somebody has said so. Counted like in [`Taken`].
    pub day: Option<i32>,
    pub place: u8,
    pub hour: u8,
}

/// A picture that somebody has chosen for an event instead of the usual one.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Cover {
    pub picture: BlobHash,
    /// The photo that it was cut out of. If that is deleted, so is the cover.
    pub photo: Option<EventId>,
}

/// When a photo was taken, by the clock of the one who took it. There is no time
/// zone on purpose: half past three has to stay half past three for everyone.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Taken {
    Unknown,
    /// Days since the first of January 1970.
    Day(i32),
    /// Seconds since the midnight that began that day.
    Moment(i64),
}

impl Taken {
    pub fn day(self) -> Option<i32> {
        match self {
            Taken::Unknown => None,
            Taken::Day(day) => Some(day),
            Taken::Moment(second) => i32::try_from(second.div_euclid(DAY_SECONDS)).ok(),
        }
    }

    /// Whether a calendar has such a day.
    pub fn is_real(self) -> bool {
        self == Taken::Unknown || self.day().is_some_and(is_real_day)
    }
}

impl StoryCard {
    pub(crate) fn has_real_day(&self) -> bool {
        self.day.is_none_or(is_real_day)
    }
}

fn is_real_day(day: i32) -> bool {
    DAYS.contains(&day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photo_belongs_to_the_day_on_its_own_clock() {
        for (taken, day) in [
            (Taken::Unknown, None),
            (Taken::Day(20_624), Some(20_624)),
            (Taken::Moment(0), Some(0)),
            (Taken::Moment(DAY_SECONDS - 1), Some(0)),
            (Taken::Moment(DAY_SECONDS), Some(1)),
            // An old picture from the family album.
            (Taken::Moment(-1), Some(-1)),
        ] {
            assert_eq!(taken.day(), day, "{taken:?}");
            assert!(taken.is_real(), "{taken:?}");
        }
    }

    #[test]
    fn day_that_no_calendar_has_is_not_real() {
        for taken in [
            Taken::Day(i32::MIN),
            Taken::Day(i32::MAX),
            Taken::Moment(i64::MIN),
            Taken::Moment(i64::MAX),
            Taken::Day(DAYS.end() + 1),
        ] {
            assert!(!taken.is_real(), "{taken:?}");
        }
    }
}
