//! Dates the way cameras, messengers and people write them.

use aravan_protocol::Taken;
use jiff::Timestamp;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;

/// A camera whose battery has died believes that it is 1970 or 1980.
const YEARS: std::ops::RangeInclusive<i16> = 1990..=2100;

/// The first date in a text, with the time if there is one right after it.
pub fn taken(text: &str) -> Taken {
    let runs = runs(text);
    let date = (0..runs.len()).find_map(|at| date(text, &runs[at..]));
    date.unwrap_or(Taken::Unknown)
}

/// By the clock on the wall in this zone.
pub fn here(second: i64, zone: &TimeZone) -> Taken {
    let at = Timestamp::from_second(second).ok();
    let at = at.map(|at| at.to_zoned_datetime(zone.clone()).datetime());
    at.map_or(Taken::Unknown, moment)
}

fn moment(at: DateTime) -> Taken {
    if !YEARS.contains(&at.year()) {
        return Taken::Unknown;
    }
    let at = at.to_zoned_datetime(TimeZone::UTC);
    at.map_or(Taken::Unknown, |at| {
        Taken::Moment(at.timestamp().as_second())
    })
}

/// Digits that stand together.
#[derive(Clone, Copy)]
struct Run<'a> {
    digits: &'a str,
    start: usize,
}

impl Run<'_> {
    fn end(&self) -> usize {
        self.start + self.digits.len()
    }

    fn number(&self, from: usize, to: usize) -> Option<i16> {
        self.digits.get(from..to)?.parse().ok()
    }
}

fn runs(text: &str) -> Vec<Run<'_>> {
    let mut runs = vec![];
    let mut start = None;
    for (at, sign) in text.char_indices().chain([(text.len(), ' ')]) {
        match (start, sign.is_ascii_digit()) {
            (None, true) => start = Some(at),
            (Some(from), false) => {
                let digits = &text[from..at];
                runs.push(Run {
                    digits,
                    start: from,
                });
                start = None;
            }
            _ => {}
        }
    }
    runs
}

fn date(text: &str, runs: &[Run]) -> Option<Taken> {
    let first = runs.first()?;
    let is_split = are_together(text, runs, [4..=4, 2..=2, 2..=2]);
    let (date, time) = match first.digits.len() {
        14 => {
            let time = hms(first, 8, 0);
            return Some(with_time(ymd(first)?, time));
        }
        8 => (ymd(first)?, &runs[1..]),
        _ if is_split => {
            let number = |at: usize| runs[at].number(0, runs[at].digits.len());
            let date = valid(number(0)?, number(1)?, number(2)?)?;
            (date, &runs[3..])
        }
        _ => return None,
    };
    let end = runs[runs.len() - time.len() - 1].end();
    Some(with_time(date, time_after(text, end, time)))
}

fn with_time(date: Date, time: Option<Time>) -> Taken {
    match time {
        Some(time) => moment(date.to_datetime(time)),
        None => {
            let midnight = moment(date.to_datetime(Time::midnight()));
            midnight.day().map_or(Taken::Unknown, Taken::Day)
        }
    }
}

fn ymd(run: &Run) -> Option<Date> {
    valid(run.number(0, 4)?, run.number(4, 6)?, run.number(6, 8)?)
}

fn valid(year: i16, month: i16, day: i16) -> Option<Date> {
    let date = Date::new(year, month as i8, day as i8).ok()?;
    YEARS.contains(&year).then_some(date)
}

fn time_after(text: &str, end: usize, runs: &[Run]) -> Option<Time> {
    let first = runs.first()?;
    // «IMG-20260620-WA0001» has a number there and not the time.
    let between = &text[end..first.start];
    let between = between.trim_matches(|sign: char| sign.is_whitespace() || "_-,T".contains(sign));
    if !matches!(between, "" | "at" | "в") {
        return None;
    }
    if matches!(first.digits.len(), 6 | 9) {
        return hms(first, 0, 0);
    }
    if !are_together(text, runs, [1..=2, 2..=2, 2..=2]) {
        return None;
    }
    let number = |at: usize| runs[at].digits.parse::<i8>().ok();
    let after = text[runs[2].end()..].trim_start().to_ascii_lowercase();
    let hour = match number(0)? {
        12 if after.starts_with("am") => 0,
        hour @ 1..=11 if after.starts_with("pm") => hour + 12,
        hour => hour,
    };
    Time::new(hour, number(1)?, number(2)?, 0).ok()
}

fn hms(run: &Run, from: usize, nanos: i32) -> Option<Time> {
    let number = |at: usize| run.number(from + at, from + at + 2);
    let (hour, minute, second) = (number(0)?, number(2)?, number(4)?);
    Time::new(hour as i8, minute as i8, second as i8, nanos).ok()
}

/// Whether the text begins with three numbers of such lengths and one sign
/// between them.
fn are_together(text: &str, runs: &[Run], lens: [std::ops::RangeInclusive<usize>; 3]) -> bool {
    let is_close = |pair: &[Run]| {
        let between = &text[pair[0].end()..pair[1].start];
        between.len() == 1 && "-_.: ".contains(between)
    };
    let Some(three) = runs.get(..3) else {
        return false;
    };
    let mut fits = three.iter().zip(lens);
    fits.all(|(run, len)| len.contains(&run.digits.len())) && three.windows(2).all(is_close)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The twentieth of June 2026.
    const DAY: i32 = 20_624;

    fn at(hour: i64, minute: i64, second: i64) -> Taken {
        Taken::Moment(i64::from(DAY) * 86_400 + hour * 3600 + minute * 60 + second)
    }

    #[test]
    fn name_tells_when_it_was() {
        for name in [
            "IMG_20260620_153012.jpg",
            "PXL_20260620_153012345.MP.jpg",
            "VID_20260620_153012.mp4",
            "WIN_20260620_15_30_12_Pro.jpg",
            "20260620_153012.heic",
            "20260620153012.jpg",
            "Screenshot_2026-06-20-15-30-12.png",
            "Screenshot 2026-06-20 at 15.30.12.png",
            "Screenshot 2026-06-20 at 3.30.12\u{202f}PM.png",
            "Снимок экрана 2026-06-20 153012.png",
            "Снимок экрана 2026-06-20 в 15.30.12.png",
            "photo_2026-06-20_15-30-12 (2).jpg",
            "WhatsApp Image 2026-06-20 at 15.30.12.jpeg",
            "2026:06:20 15:30:12",
            "2026-06-20T15:30:12+0300",
        ] {
            assert_eq!(taken(name), at(15, 30, 12), "{name}");
        }
        for name in [
            "IMG-20260620-WA0001.jpg",
            "дача 2026-06-20.jpg",
            "IMG_20260620_7.jpg",
            "20260620_995959.jpg",
            "2026:06:20 24:00:00",
        ] {
            assert_eq!(taken(name), Taken::Day(DAY), "{name}");
        }
        assert_eq!(taken("2026-06-20 at 12.05.00 AM"), at(0, 5, 0));
        assert_eq!(taken("2026-06-20 at 12.05.00 PM"), at(12, 5, 0));
        for name in [
            "DSC_0042.jpg",
            "99999999.jpg",
            "20261340_1.jpg",
            "2026-02-30.jpg",
            "0000:00:00 00:00:00",
            "1970:01:01 00:00:00",
            "1718890212345.jpg",
            "2026-06.jpg",
            "",
        ] {
            assert_eq!(taken(name), Taken::Unknown, "{name}");
        }
    }

    #[test]
    fn world_time_becomes_the_time_on_the_wall() {
        let zone = TimeZone::fixed(jiff::tz::offset(3));
        let Taken::Moment(there) = at(15, 30, 12) else {
            unreachable!()
        };
        assert_eq!(here(there - 3 * 3600, &zone), at(15, 30, 12));
        assert_eq!(here(-2_082_844_800, &zone), Taken::Unknown);
        assert_eq!(here(i64::MAX, &zone), Taken::Unknown);
    }
}
