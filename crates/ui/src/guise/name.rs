//! A name in the two colours of its owner.

use gpui_kit::{App, HighlightStyle, Hsla, SharedString, StyledText};

use super::Guise;
use crate::look::{Ground, written};
use crate::scene::blend;

/// How many steps there are from one colour to the other.
const SHADES: usize = 13;

/// All of them can be read there.
pub type Shades = [Hsla; SHADES];

/// How long the light takes to run over a name, in seconds.
const PERIOD: f64 = 3.4;
/// In a name that shines, both ways are so many names long.
const SPREAD: f32 = 2.2;

pub fn shades([from, to]: [Hsla; 2], on: Ground, cx: &App) -> Shades {
    std::array::from_fn(|step| {
        let part = step as f32 / (SHADES - 1) as f32;
        written(blend(from, to, part), on, cx)
    })
}

/// There and back again: at 0 and at 1 it is the first colour, and in the
/// middle it is the second one.
fn shade(shades: &Shades, along: f32) -> Hsla {
    let part = 1. - (2. * along.rem_euclid(1.) - 1.).abs();
    shades[(part * (SHADES - 1) as f32).round() as usize]
}

/// The colour of a letter in a name that lies still.
fn still(shades: &Shades, letter: usize, count: usize) -> Hsla {
    shade(
        shades,
        letter as f32 / count.saturating_sub(1).max(1) as f32,
    )
}

/// And in one over which the light runs.
pub fn shining(shades: &Shades, letter: usize, count: usize, time: f64) -> Hsla {
    let light = (time / PERIOD).rem_euclid(1.) as f32;
    shade(shades, letter as f32 / count as f32 / SPREAD - light)
}

pub fn nick(name: SharedString, shades: &Shades) -> StyledText {
    let count = name.chars().count();
    let letters = name.char_indices().enumerate().map(|(at, (from, letter))| {
        let style = HighlightStyle {
            color: Some(still(shades, at, count)),
            ..Default::default()
        };
        (from..from + letter.len_utf8(), style)
    });
    let letters: Vec<_> = letters.collect();
    StyledText::new(name).with_highlights(letters)
}

impl Guise {
    /// Light runs over a name only when it was asked for and may run.
    pub fn shines(&self, name: &str, cx: &App) -> bool {
        let all = crate::look::taste(cx).motion.allowed(cx) == crate::motion::Motion::All;
        // A name of several lines is not a name, but a friend may send one.
        self.shines && all && !name.contains('\n')
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::hsla;

    use super::*;

    #[test]
    fn light_runs_over_a_name() {
        let shades: Shades = std::array::from_fn(|n| hsla(n as f32 / 20., 1., 0.5, 1.));
        let name = |time| -> Vec<_> {
            let letters = 0..5;
            letters.map(|at| shining(&shades, at, 5, time)).collect()
        };
        assert_ne!(name(0.), name(0.5));
        assert_eq!(name(0.), name(PERIOD), "it comes back");
        for time in [0., 0.3, 1e7] {
            for colour in name(time) {
                assert!(shades.contains(&colour), "it can be read all the time");
            }
        }
        // Both colours are seen in a name that lies still.
        assert_eq!(still(&shades, 0, 5), shades[0]);
        assert_eq!(still(&shades, 2, 5), shades[SHADES - 1]);
        assert_eq!(still(&shades, 0, 1), shades[0]);
    }
}
