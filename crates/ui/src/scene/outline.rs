//! Outlines of things as they are written in SVG.

use super::easel::Pen;

pub(super) type Spot = [f32; 2];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Step {
    Start(Spot),
    Line(Spot),
    Cubic(Spot, Spot, Spot),
}

impl Step {
    pub fn map(self, at: impl Fn(Spot) -> Spot) -> Step {
        match self {
            Step::Start(to) => Step::Start(at(to)),
            Step::Line(to) => Step::Line(at(to)),
            Step::Cubic(a, b, to) => Step::Cubic(at(a), at(b), at(to)),
        }
    }

    pub fn end(self) -> Spot {
        match self {
            Step::Start(to) | Step::Line(to) | Step::Cubic(_, _, to) => to,
        }
    }

    pub fn draw(self, pen: &mut Pen) {
        match self {
            Step::Start([x, y]) => pen.start(x, y),
            Step::Line([x, y]) => pen.line(x, y),
            Step::Cubic(a, b, to) => pen.cubic(a, b, to),
        }
    }
}

/// Draws an outline, every point of which lands where `at` puts it.
pub(super) fn trace(outline: &str, pen: &mut Pen, at: impl Fn(Spot) -> Spot) {
    for step in steps(outline) {
        step.map(&at).draw(pen);
    }
}

/// The same outline of short lines only.
pub(super) fn fine(steps: impl Iterator<Item = Step>) -> impl Iterator<Item = Step> {
    const PARTS: u8 = 16;
    let mut from = [0.; 2];
    steps.flat_map(move |step| {
        let start = std::mem::replace(&mut from, step.end());
        let parts = if let Step::Start(_) = step { 1 } else { PARTS };
        (1..=parts).map(move |part| {
            let t = f32::from(part) / f32::from(parts);
            let mix = |a: Spot, b: Spot| [0, 1].map(|i| a[i] + (b[i] - a[i]) * t);
            match step {
                Step::Start(_) => step,
                Step::Line(to) => Step::Line(mix(start, to)),
                Step::Cubic(a, b, to) => {
                    let (first, middle, last) = (mix(start, a), mix(a, b), mix(b, to));
                    Step::Line(mix(mix(first, middle), mix(middle, last)))
                }
            }
        })
    })
}

/// Only what our drawings need: `M`, `L`, `H`, `V`, `C` and `Z`.
///
/// # Panics
///
/// If the outline has anything else. They are all a part of the program.
pub(super) fn steps(outline: &str) -> impl Iterator<Item = Step> {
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
    fn short_lines_follow_the_curve() {
        let curve = "M0 0C0 40 100 40 100 0V-32";
        let spots: Vec<_> = fine(steps(curve)).map(Step::end).collect();
        assert_eq!(spots.len(), 33);
        assert_eq!(spots[8], [50., 30.]);
        assert_eq!(spots[16], [100., 0.]);
        assert_eq!(spots[17], [100., -2.]);
        assert_eq!(spots[32], [100., -32.]);
    }

    #[test]
    #[should_panic(expected = "Q")]
    fn unknown_letter_is_noticed() {
        read("M0 0Q1 2 3 4");
    }
}
