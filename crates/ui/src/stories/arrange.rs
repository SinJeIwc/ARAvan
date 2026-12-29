//! Which event a photo belongs to, as far as its day can tell.

use aravan_protocol::{EventId, Taken};

use super::when;
use crate::link::Where;

/// Photos that go to one place.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Pile {
    pub place: Where,
    /// Their numbers, as they were taken one after another.
    pub shots: Vec<usize>,
}

/// `spans` are the events with their first and last days, and one event may
/// have several of them. A photo of the day before or after belongs there as
/// well: people come home after midnight. Others make new events, and days in
/// a row are one event.
pub fn arrange(shots: &[Taken], spans: &[(EventId, i32, i32)]) -> Vec<Pile> {
    let mut order: Vec<usize> = (0..shots.len()).collect();
    order.sort_by_key(|n| when::second(shots[*n]));
    let mut piles: Vec<Pile> = vec![];
    let mut put = |place, shot| match piles.iter_mut().find(|pile| pile.place == place) {
        Some(pile) => pile.shots.push(shot),
        None => piles.push(Pile {
            place,
            shots: vec![shot],
        }),
    };
    let mut newest: Option<(usize, i32)> = None;
    for shot in order {
        let Some(day) = shots[shot].day() else {
            put(Where::Nowhere, shot);
            continue;
        };
        if let Some(story) = nearest(day, spans) {
            put(Where::Story(story), shot);
            continue;
        }
        let number = match newest {
            Some((number, last)) if day.abs_diff(last) <= 1 => number,
            Some((number, _)) => number + 1,
            None => 0,
        };
        newest = Some((number, day));
        put(Where::New(number), shot);
    }
    piles
}

/// If it could be in several of them, the shorter one is about this very day.
fn nearest(day: i32, spans: &[(EventId, i32, i32)]) -> Option<EventId> {
    let away = |(_, first, last): &(EventId, i32, i32)| {
        let before = i64::from(*first) - i64::from(day);
        let after = i64::from(day) - i64::from(*last);
        before.max(after).max(0)
    };
    let near = spans.iter().filter(|span| away(span) <= 1);
    let length = |(_, first, last): &(EventId, i32, i32)| i64::from(*last) - i64::from(*first);
    let nearest = near.min_by_key(|span| (away(span), length(span)));
    nearest.map(|(story, ..)| *story)
}

/// The clock of the camera was wrong by so many minutes. A photo that has only
/// a day moves by whole days.
pub fn shift(taken: Taken, minutes: i64) -> Taken {
    let moved = match taken {
        Taken::Unknown => return taken,
        Taken::Moment(second) => Taken::Moment(second.saturating_add(minutes * 60)),
        Taken::Day(day) => {
            let days = i32::try_from(minutes / (24 * 60)).unwrap_or(0);
            Taken::Day(day.saturating_add(days))
        }
    };
    match moved.is_real() {
        true => moved,
        false => taken,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 24 * 60 * 60;
    const SEA: EventId = EventId([1; 32]);
    const SWIM: EventId = EventId([2; 32]);

    fn places(piles: &[Pile]) -> Vec<(Where, &[usize])> {
        let piles = piles.iter();
        piles.map(|pile| (pile.place, &*pile.shots)).collect()
    }

    fn at(day: i64, hour: i64) -> Taken {
        Taken::Moment(day * DAY + hour * 60 * 60)
    }

    #[test]
    fn batch_goes_to_events_of_its_days() {
        let spans = [(SEA, 100, 106), (SWIM, 103, 103)];
        let shots = [
            at(106, 9),
            // They came home late.
            at(107, 1),
            Taken::Day(99),
            // This is about that very day.
            at(103, 12),
            at(103, 11),
            // Two days after it is something else.
            at(108, 12),
        ];
        let piles = arrange(&shots, &spans);
        let expected: [(Where, &[usize]); 3] = [
            (Where::Story(SEA), &[2, 0, 1]),
            (Where::Story(SWIM), &[4, 3]),
            (Where::New(0), &[5]),
        ];
        assert_eq!(places(&piles), expected);
    }

    #[test]
    fn days_in_a_row_are_one_event() {
        let shots = [
            at(203, 10),
            at(200, 10),
            Taken::Day(201),
            at(202, 23),
            at(210, 8),
            at(205, 8),
        ];
        let piles = arrange(&shots, &[(SEA, 100, 106)]);
        let expected: [(Where, &[usize]); 3] = [
            (Where::New(0), &[1, 2, 3, 0]),
            (Where::New(1), &[5]),
            (Where::New(2), &[4]),
        ];
        assert_eq!(places(&piles), expected);
    }

    #[test]
    fn undated_go_nowhere_by_themselves() {
        let shots = [Taken::Unknown, at(103, 1), Taken::Unknown];
        let piles = arrange(&shots, &[(SEA, 100, 106)]);
        let expected: [(Where, &[usize]); 2] =
            [(Where::Story(SEA), &[1]), (Where::Nowhere, &[0, 2])];
        assert_eq!(places(&piles), expected);
        assert!(arrange(&[], &[(SEA, 100, 106)]).is_empty());
    }

    #[test]
    fn shift_moves_the_whole_batch() {
        assert_eq!(shift(at(100, 23), 90), Taken::Moment(101 * DAY + 30 * 60));
        assert_eq!(shift(at(100, 0), -1), Taken::Moment(100 * DAY - 60));
        // Its hour is unknown, so two hours change nothing.
        assert_eq!(shift(Taken::Day(100), 120), Taken::Day(100));
        assert_eq!(shift(Taken::Day(100), -3 * 24 * 60 - 5), Taken::Day(97));
        assert_eq!(shift(Taken::Unknown, 5000), Taken::Unknown);
        // No calendar has such a day.
        let last = Taken::Moment(i64::MAX);
        assert_eq!(shift(last, 60), last);
        let day = Taken::Day(100);
        assert_eq!(shift(day, i64::from(i32::MAX) * 24 * 60), day);
    }
}
