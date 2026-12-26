//! A name in the two colours of its owner.

use gpui_kit::{App, HighlightStyle, Hsla, SharedString, StyledText};

use super::Guise;
use crate::look::{Ground, written};
use crate::scene::blend;

/// How many steps there are from one colour to the other.
pub const SHADES: usize = 13;

/// All of them can be read there.
pub fn shades([from, to]: [Hsla; 2], on: Ground, cx: &App) -> [Hsla; SHADES] {
    std::array::from_fn(|step| {
        let part = step as f32 / (SHADES - 1) as f32;
        written(blend(from, to, part), on, cx)
    })
}

/// There and back again: at 0 and at 1 it is the first colour, and in the
/// middle it is the second one.
fn shade(shades: &[Hsla; SHADES], along: f32) -> Hsla {
    let part = 1. - (2. * along.rem_euclid(1.) - 1.).abs();
    shades[(part * (SHADES - 1) as f32).round() as usize]
}

pub fn nick(name: SharedString, guise: &Guise, on: Ground, cx: &App) -> StyledText {
    let shades = shades(guise.colours, on, cx);
    let last = name.chars().count().saturating_sub(1).max(1) as f32;
    let letters = name.char_indices().enumerate().map(|(at, (from, letter))| {
        let style = HighlightStyle {
            color: Some(shade(&shades, at as f32 / last)),
            ..Default::default()
        };
        (from..from + letter.len_utf8(), style)
    });
    let letters: Vec<_> = letters.collect();
    StyledText::new(name).with_highlights(letters)
}
