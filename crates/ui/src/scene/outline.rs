//! Outlines of things as they are written in SVG.

use super::easel::Pen;

pub(super) type Spot = [f32; 2];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Step {
    Start(Spot),
    Line(Spot),
    Cubic(Spot, Spot, Spot),
}

/// Draws an outline, every point of which lands where `at` puts it.
pub(super) fn trace(outline: &str, pen: &mut Pen, at: impl Fn(Spot) -> Spot) {
    for step in steps(outline) {
        match step {
            Step::Start(to) => {
                let [x, y] = at(to);
                pen.start(x, y);
            }
            Step::Line(to) => {
                let [x, y] = at(to);
                pen.line(x, y);
            }
            Step::Cubic(a, b, to) => pen.cubic(at(a), at(b), at(to)),
        }
    }
}

/// Only what our drawings need: `M`, `L`, `H`, `V`, `C` and `Z`.
///
/// # Panics
///
/// If the outline has anything else. They are all a part of the program.
fn steps(outline: &str) -> impl Iterator<Item = Step> {
    let mut rest = outline.trim_start();
    let (mut letter, mut start, mut at) = (' ', [0.; 2], [0.; 2]);
    std::iter::from_fn(move || {
        let first = rest.chars().next()?;
        if first.is_ascii_alphabetic() {
            letter = first;
            rest = &rest[1..];
        }
        let step = match letter {
            'M' => {
                start = spot(&mut rest);
                (letter, at) = ('L', start);
                Step::Start(start)
            }
            'L' => {
                at = spot(&mut rest);
                Step::Line(at)
            }
            'H' => {
                at[0] = number(&mut rest);
                Step::Line(at)
            }
            'V' => {
                at[1] = number(&mut rest);
                Step::Line(at)
            }
            'C' => {
                let (a, b) = (spot(&mut rest), spot(&mut rest));
                at = spot(&mut rest);
                Step::Cubic(a, b, at)
            }
            'Z' => {
                (letter, at) = (' ', start);
                Step::Line(start)
            }
            other => panic!("{other:?} is not for our outlines"),
        };
        rest = rest.trim_start();
        Some(step)
    })
}

fn spot(rest: &mut &str) -> Spot {
    [number(rest), number(rest)]
}

fn number(rest: &mut &str) -> f32 {
    let from = rest.trim_start();
    let inside = |(at, c): (usize, char)| c.is_ascii_digit() || c == '.' || at == 0 && c == '-';
    let end = from.char_indices().find(|step| !inside(*step));
    let (number, left) = from.split_at(end.map_or(from.len(), |(at, _)| at));
    *rest = left;
    number.parse().expect("a number in an outline")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(outline: &str) -> Vec<Step> {
        steps(outline).collect()
    }

    #[test]
    fn outline_is_read() {
        use Step::*;
        assert_eq!(
            read("M10 20L30 -4.5H7V8C1 2 3 4 5 6Z"),
            [
                Start([10., 20.]),
                Line([30., -4.5]),
                Line([7., -4.5]),
                Line([7., 8.]),
                Cubic([1., 2.], [3., 4.], [5., 6.]),
                Line([10., 20.]),
            ]
        );
    }

    #[test]
    fn letter_need_not_be_repeated() {
        use Step::*;
        let twice = [Start([0., 0.]), Line([1., 2.]), Line([3., 4.])];
        assert_eq!(read("M0 0L1 2 3 4"), twice);
        assert_eq!(read("M0 0L1 2L3 4"), twice);
    }

    #[test]
    #[should_panic(expected = "Q")]
    fn unknown_letter_is_noticed() {
        read("M0 0Q1 2 3 4");
    }
}
