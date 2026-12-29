//! What the numbers in the look of a channel or a role mean. They are listed
//! in `docs/protocol/events.md`, and one that is not there is as good as zero.

use std::ops::RangeInclusive;

use aravan_protocol::ChannelLook;
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::Icon;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Hsla, div, rgb};

use super::{Ground, dp, written};
use crate::scene::Place;
use crate::words::signs as say;

const ICONS: [IconName; 18] = [
    IconName::MessagesSquare,
    IconName::Sun,
    IconName::Gamepad2,
    IconName::Film,
    IconName::Music,
    IconName::Tent,
    IconName::Flame,
    IconName::Heart,
    IconName::Star,
    IconName::Coffee,
    IconName::Volleyball,
    IconName::Car,
    IconName::PawPrint,
    IconName::BookOpen,
    IconName::Code,
    IconName::Camera,
    IconName::Moon,
    IconName::Leaf,
];

const TONES: [u32; 8] = [
    0xffb765, 0xff8a78, 0xff9ad5, 0xb79cff, 0x8fb4ff, 0x5fd6ea, 0x5fdba0, 0xffe06b,
];

/// The numbers begin with one.
pub fn nth<T: Copy>(all: &[T], number: u8) -> Option<T> {
    let at = usize::from(number).checked_sub(1)?;
    all.get(at).copied()
}

pub fn icons() -> RangeInclusive<u8> {
    1..=ICONS.len() as u8
}

pub fn tones() -> RangeInclusive<u8> {
    1..=TONES.len() as u8
}

pub fn places() -> RangeInclusive<u8> {
    1..=Place::ALL.len() as u8
}

pub fn icon(number: u8, for_voice: bool) -> IconName {
    let usual = match for_voice {
        true => IconName::AudioLines,
        false => IconName::MessagesSquare,
    };
    nth(&ICONS, number).unwrap_or(usual)
}

/// As it is on a button that chooses it. Words on it are another matter.
pub fn tone(number: u8) -> Option<Hsla> {
    nth(&TONES, number).map(|tone| rgb(tone).into())
}

/// That of a role. Every one of them has a colour.
pub fn role_tone(number: u8) -> Hsla {
    rgb(nth(&TONES, number).unwrap_or(TONES[0])).into()
}

/// The number that is the rarest among those that are taken. If there are
/// several, it is the next one from `first` on.
pub fn rarest(first: u8, all: RangeInclusive<u8>, taken: &[u8]) -> u8 {
    let around = (first..=*all.end()).chain(*all.start()..first);
    let count = |number: &u8| taken.iter().filter(|it| *it == number).count();
    around.min_by_key(count).unwrap_or(first)
}

/// The same, but it is seen on this ground as well as words are.
pub fn colour(number: u8, ground: Ground, cx: &App) -> Option<Hsla> {
    tone(number).map(|tone| written(tone, ground, cx))
}

/// The picture beside the name of a channel or a room.
pub struct Emblem {
    pub look: ChannelLook,
    pub for_voice: bool,
    pub ground: Ground,
    /// The colour of one that nobody has chosen a colour for.
    pub usual: Hsla,
}

impl Emblem {
    pub fn draw<I: Into<ElementId>>(self, id: I, size: f32, cx: &App) -> impl IntoElement + use<I> {
        let ChannelLook { icon: number, .. } = self.look;
        let paint = colour(self.look.colour, self.ground, cx).unwrap_or(self.usual);
        let icon = Icon::from(icon(number, self.for_voice)).size(dp(size));
        div()
            .id(id)
            .test_support()
            .aria_label(say::icon(number).unwrap_or(say::USUAL))
            .flex_none()
            .child(icon.text_color(paint))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strange_number_is_drawn_as_usual() {
        for number in [0, 19, 200, u8::MAX] {
            assert_eq!(icon(number, false), IconName::MessagesSquare);
            assert_eq!(icon(number, true), IconName::AudioLines);
            assert_eq!(say::icon(number), None);
        }
        for number in [0, 9, u8::MAX] {
            assert_eq!(tone(number), None);
            assert_eq!(say::tone(number), None);
        }
        assert_eq!((icon(18, true), icons()), (IconName::Leaf, 1..=18));
        assert_eq!(tones(), 1..=8);
    }

    #[test]
    fn everything_has_a_name_of_its_own() {
        let icons: Vec<_> = icons().filter_map(say::icon).collect();
        let tones: Vec<_> = tones().filter_map(say::tone).collect();
        assert_eq!((icons.len(), tones.len()), (ICONS.len(), TONES.len()));
        let mut names = [icons, tones].concat();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), ICONS.len() + TONES.len());
    }
}
