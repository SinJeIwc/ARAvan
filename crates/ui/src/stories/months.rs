//! The line of months under the road.

use jiff::Span;
use jiff::civil::Date;

use super::when;

/// How much room one name needs, in points.
const NAME: f32 = 46.;
/// So many months may be between two names.
const STEPS: [i32; 6] = [1, 2, 3, 6, 12, 60];

const NAMES: [&str; 12] = [
    "янв", "фев", "мар", "апр", "май", "июн", "июл", "авг", "сен", "окт", "ноя", "дек",
];

/// Everything is at a share of the line, from 0 to 1.
#[derive(Default)]
pub struct Months {
    pub names: Vec<(f32, String)>,
    pub stops: Vec<f32>,
}

/// `days` go one after another, `width` is in points.
pub fn months(days: &[i32], width: f32) -> Months {
    let ends = days.first().zip(days.last());
    let ends = ends.and_then(|(first, last)| {
        let first = when::date_of(*first)?.first_of_month();
        let last = when::date_of(*last)?.last_of_month().tomorrow().ok()?;
        Some((first, last))
    });
    let Some((first, last)) = ends else {
        return Months::default();
    };
    let (start, end) = (when::number(first), when::number(last));
    let share = |day: i32| (day - start) as f32 / (end - start) as f32;
    let count = since_zero(last) - since_zero(first);
    let fits = |step: &i32| (count / step) as f32 * NAME <= width;
    let step = STEPS.into_iter().find(fits).unwrap_or(STEPS[5]);
    let names = (0..count).filter_map(|n| {
        let month = first.checked_add(Span::new().try_months(n).ok()?).ok()?;
        let is_named = since_zero(month) % step == 0;
        is_named.then(|| (share(when::number(month)), name(month)))
    });
    Months {
        names: names.collect(),
        stops: days.iter().map(|day| share(*day)).collect(),
    }
}

fn since_zero(month: Date) -> i32 {
    i32::from(month.year()) * 12 + i32::from(month.month()) - 1
}

/// The first month of a year tells which one it is.
fn name(month: Date) -> String {
    match month.month() {
        1 => month.year().to_string(),
        month => NAMES[month as usize - 1].into(),
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn day(year: i16, month: i8, day: i8) -> i32 {
        when::number(date(year, month, day))
    }

    fn names(months: &Months) -> Vec<&str> {
        months.names.iter().map(|(_, name)| &**name).collect()
    }

    #[test]
    fn months_stand_by_their_time() {
        let line = months(
            &[day(2025, 11, 16), day(2026, 1, 1), day(2026, 2, 28)],
            600.,
        );
        assert_eq!(names(&line), ["ноя", "дек", "2026", "фев"]);
        // 30, 31, 31 and 28 days.
        let places: Vec<_> = line.names.iter().map(|(place, _)| *place).collect();
        assert_eq!(places, [0., 30. / 120., 61. / 120., 92. / 120.]);
        assert_eq!(line.stops, [15. / 120., 61. / 120., 119. / 120.]);
    }

    #[test]
    fn long_road_names_fewer_months() {
        let line = months(&[day(2024, 5, 9), day(2026, 8, 3)], 500.);
        assert_eq!(names(&line)[..4], ["июл", "окт", "2025", "апр"]);
        let line = months(&[day(2024, 5, 9), day(2026, 8, 3)], 150.);
        assert_eq!(names(&line), ["2025", "2026"]);
        for width in [300., 500., 900.] {
            let line = months(&[day(1998, 1, 1), day(2026, 8, 3)], width);
            let (all, most) = (line.names.len() as f32, width / NAME + 1.);
            assert!((1. ..=most).contains(&all), "{width}: {all}");
        }
    }

    #[test]
    fn one_event_has_a_line_too() {
        let line = months(&[day(2026, 8, 3)], 500.);
        assert_eq!(names(&line), ["авг"]);
        assert_eq!(line.stops, [2. / 31.]);
        assert!(months(&[], 500.).stops.is_empty());
        // Such days are not in any calendar.
        assert!(months(&[i32::MAX], 500.).stops.is_empty());
    }
}
