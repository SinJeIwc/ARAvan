//! Days and hours by the clock of whoever took the photo. There are no time
//! zones here on purpose, see [`Taken`].

use aravan_protocol::Taken;
use jiff::Span;
use jiff::civil::{Date, Time, Weekday, date};

use crate::words::{self, MONTHS};

const FIRST: Date = date(1970, 1, 1);
const DAY: i64 = 24 * 60 * 60;

/// Days since the first of January 1970.
pub fn number(day: Date) -> i32 {
    day.since(FIRST).map_or(0, |since| since.get_days())
}

pub fn date_of(day: i32) -> Option<Date> {
    FIRST.checked_add(Span::new().try_days(day).ok()?).ok()
}

/// `None` also if no calendar has such a day.
pub fn day_of(taken: Taken) -> Option<Date> {
    date_of(taken.day().filter(|_| taken.is_real())?)
}

/// To put photos in order. The end of a day is as good a place as any if the
/// hour is unknown.
pub fn second(taken: Taken) -> i64 {
    match taken {
        Taken::Moment(second) => second,
        _ => match taken.day() {
            Some(day) => (i64::from(day) + 1) * DAY - 1,
            None => i64::MAX,
        },
    }
}

fn time_of(taken: Taken) -> Option<Time> {
    let Taken::Moment(second) = taken else {
        return None;
    };
    let minute = second.rem_euclid(DAY) / 60;
    let [hour, minute] = [minute / 60, minute % 60].map(|part| part as i8);
    Time::new(hour, minute, 0, 0).ok()
}

/// How a day is called over its photos.
pub fn title(day: Date, today: Date) -> String {
    let name = words::day(day, today);
    if !name.starts_with(|sign: char| sign.is_ascii_digit()) {
        return name;
    }
    let weekday = match day.weekday() {
        Weekday::Monday => "понедельник",
        Weekday::Tuesday => "вторник",
        Weekday::Wednesday => "среда",
        Weekday::Thursday => "четверг",
        Weekday::Friday => "пятница",
        Weekday::Saturday => "суббота",
        Weekday::Sunday => "воскресенье",
    };
    format!("{name}, {weekday}")
}

/// The first day and the last one, such as «3–9 августа».
pub fn span((first, last): (Date, Date), today: Date) -> String {
    if first == last {
        return words::day(first, today);
    }
    let end = words::date(last, today);
    let is_short = (first.year(), first.month()) == (last.year(), last.month());
    match is_short {
        true => format!("{}–{end}", first.day()),
        false => format!("{} – {end}", words::date(first, today)),
    }
}

/// When it was taken, as far as anybody knows.
pub fn moment(taken: Taken, today: Date) -> Option<String> {
    let day = words::day(day_of(taken)?, today);
    Some(match time_of(taken) {
        Some(time) => format!("{day}, {}", time.strftime("%H:%M")),
        None => day,
    })
}

/// The same for a field where it can be changed.
pub fn written(taken: Taken) -> String {
    let Some(day) = day_of(taken) else {
        return String::new();
    };
    let day = format!("{:02}.{:02}.{:04}", day.day(), day.month(), day.year());
    match time_of(taken) {
        Some(time) => format!("{day} {}", time.strftime("%H:%M")),
        None => day,
    }
}

/// Of an event, which has no hour.
pub fn day_written(day: i32) -> String {
    written(Taken::Day(day))
}

/// `None` if it cannot be understood. Nothing at all means that nobody knows.
pub fn parse(text: &str, today: Date) -> Option<Taken> {
    let text = text.to_lowercase().replace(',', " ");
    let mut words: Vec<_> = text.split_whitespace().collect();
    words.retain(|word| !["в", "г", "г.", "год", "года"].contains(word));
    let time = words.last().and_then(|last| last.split_once(':'));
    let time = match time {
        Some((hour, minute)) => {
            words.pop();
            Some(Time::new(whole(hour)?, whole(minute)?, 0, 0).ok()?)
        }
        None => None,
    };
    let day = match words[..] {
        [] if time.is_none() => return Some(Taken::Unknown),
        [day] => in_numbers(day, today)?,
        [day, month] => without_year(whole(day)?, by_name(month)?, today)?,
        [day, month, year] => Date::new(year_of(year)?, by_name(month)?, whole(day)?).ok()?,
        _ => return None,
    };
    let taken = match time {
        Some(time) => {
            let minutes = i64::from(time.hour()) * 60 + i64::from(time.minute());
            Taken::Moment(i64::from(number(day)) * DAY + minutes * 60)
        }
        None => Taken::Day(number(day)),
    };
    taken.is_real().then_some(taken)
}

/// Such as 20.06.2026 or 2026-06-20.
fn in_numbers(text: &str, today: Date) -> Option<Date> {
    let parts: Vec<_> = text.split(['.', '/', '-']).collect();
    match parts[..] {
        [year, month, day] if year.len() == 4 => {
            Date::new(year_of(year)?, whole(month)?, whole(day)?).ok()
        }
        [day, month, year] => Date::new(year_of(year)?, whole(month)?, whole(day)?).ok(),
        [day, month] => without_year(whole(day)?, whole(month)?, today),
        _ => None,
    }
}

/// The last time that there was such a day.
fn without_year(day: i8, month: i8, today: Date) -> Option<Date> {
    let this = Date::new(today.year(), month, day).ok();
    this.filter(|day| *day <= today)
        .or_else(|| Date::new(today.year() - 1, month, day).ok())
}

fn by_name(month: &str) -> Option<i8> {
    let start = |name: &str| name.chars().take(3).collect::<String>();
    let month = match &*start(month) {
        "май" => "мая".into(),
        start => String::from(start),
    };
    let found = MONTHS.iter().position(|name| start(name) == month)?;
    i8::try_from(found + 1).ok()
}

fn year_of(year: &str) -> Option<i16> {
    let number: i16 = whole(year)?;
    match year.len() {
        2 => Some(2000 + number),
        4 => Some(number),
        _ => None,
    }
}

/// Without a sign, which would be read as well.
fn whole<T: std::str::FromStr>(text: &str) -> Option<T> {
    let is_number = text.bytes().all(|sign| sign.is_ascii_digit());
    text.parse().ok().filter(|_| is_number)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_of_an_event_are_said_once() {
        let today = date(2026, 12, 29);
        for (first, last, said) in [
            (date(2026, 6, 20), date(2026, 6, 20), "20 июня"),
            (date(2026, 8, 3), date(2026, 8, 9), "3–9 августа"),
            (date(2026, 7, 31), date(2026, 8, 2), "31 июля – 2 августа"),
            (
                date(2024, 12, 30),
                date(2025, 1, 2),
                "30 декабря 2024 – 2 января 2025",
            ),
            (date(2024, 5, 1), date(2024, 5, 9), "1–9 мая 2024"),
            (date(2026, 12, 27), date(2026, 12, 29), "27–29 декабря"),
        ] {
            assert_eq!(span((first, last), today), said);
        }
    }

    const TODAY: Date = date(2026, 12, 29);

    fn days(year: i16, month: i8, day: i8) -> i32 {
        number(date(year, month, day))
    }

    fn at(day: i32, hour: i64, minute: i64) -> Taken {
        Taken::Moment((i64::from(day) * 24 + hour) * 3_600 + minute * 60)
    }

    #[test]
    fn dates_are_read_as_people_write_them() {
        let june = days(2026, 6, 20);
        for (text, taken) in [
            ("20.06.2026 15:30", at(june, 15, 30)),
            ("20.6.26", Taken::Day(june)),
            (" 20 июня 2026", Taken::Day(june)),
            ("20 Июн 2026, 9:05", at(june, 9, 5)),
            ("20 июня 2026 г. в 15:30", at(june, 15, 30)),
            ("20 июня", Taken::Day(june)),
            // The next one has not come yet.
            ("31 декабря", Taken::Day(days(2025, 12, 31))),
            ("2026-06-20 15:30", at(june, 15, 30)),
            ("20/06/2026", Taken::Day(june)),
            ("1.5.1987", Taken::Day(days(1987, 5, 1))),
            ("  ", Taken::Unknown),
        ] {
            assert_eq!(parse(text, TODAY), Some(taken), "{text}");
        }
        for text in [
            "31.02.2026",
            "20.06.2026 25:00",
            "20.06.2026 15:30 и потом",
            "июнь",
            "20",
            "завтра",
            "20 брюмера 2026",
            "99999.99999.99999",
            "20.06.0000",
        ] {
            assert_eq!(parse(text, TODAY), None, "{text}");
        }
    }

    #[test]
    fn what_is_written_is_read_back() {
        let june = days(2026, 6, 20);
        for taken in [
            Taken::Unknown,
            Taken::Day(june),
            at(june, 0, 0),
            at(june, 23, 59),
        ] {
            assert_eq!(parse(&written(taken), TODAY), Some(taken));
        }
        assert_eq!(written(at(june, 9, 5)), "20.06.2026 09:05");
    }

    /// Half of Europe did not have this half of an hour at all.
    #[test]
    fn time_of_a_shot_is_the_same_everywhere() {
        let night = at(days(2026, 3, 29), 2, 30);
        assert_eq!(moment(night, TODAY).unwrap(), "29 марта, 02:30");
        let old = at(days(1969, 12, 31), 23, 59);
        assert_eq!(moment(old, TODAY).unwrap(), "31 декабря 1969, 23:59");
        let day = Taken::Day(days(2026, 3, 29));
        assert_eq!(moment(day, TODAY).unwrap(), "29 марта");
        assert_eq!(moment(Taken::Unknown, TODAY), None);
    }

    /// Friends may send any number.
    #[test]
    fn day_that_no_calendar_has_is_not_known() {
        for taken in [
            Taken::Day(i32::MAX),
            Taken::Day(i32::MIN),
            Taken::Moment(i64::MAX),
            Taken::Moment(i64::MIN),
        ] {
            assert_eq!(moment(taken, TODAY), None, "{taken:?}");
            assert_eq!(day_of(taken), None, "{taken:?}");
        }
    }

    #[test]
    fn day_is_called_with_its_weekday() {
        for (day, said) in [
            (date(2026, 6, 20), "20 июня, суббота"),
            (date(2025, 12, 31), "31 декабря 2025, среда"),
            (TODAY, "Сегодня"),
        ] {
            assert_eq!(title(day, TODAY), said);
        }
    }
}
