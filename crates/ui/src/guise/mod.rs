//! How friends see a person: the frame around their picture, the colours of
//! their name, and what happens when they enter a room.

mod entrance;
mod finery;
mod frames;
mod name;
mod plays;

use aravan_protocol::{Look, UserId};
use gpui_kit::{Hsla, Rgba, SharedString, rgb, white};

pub use finery::{Finery, Layer};
pub use frames::REACH;
#[cfg(test)]
pub(crate) use name::shades;
pub use plays::{Arena, Plays};

use crate::scene::{blend, rug};

/// The order is that of the numbers in docs/protocol.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Frame {
    None,
    Caravan,
    Fire,
    Orbit,
    Aurora,
    Snow,
    Petals,
    Pixels,
}

/// The same for what is seen when a friend enters a voice room.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Entrance {
    Quiet,
    Sparks,
    Salute,
    Bolt,
    Blizzard,
    Camel,
}

impl Frame {
    pub const ALL: [Frame; 8] = [
        Frame::None,
        Frame::Caravan,
        Frame::Fire,
        Frame::Orbit,
        Frame::Aurora,
        Frame::Snow,
        Frame::Petals,
        Frame::Pixels,
    ];

    pub fn number(self) -> u16 {
        self as u16
    }

    pub fn of(number: u16) -> Frame {
        known(&Self::ALL, number)
    }
}

impl Entrance {
    pub const ALL: [Entrance; 6] = [
        Entrance::Quiet,
        Entrance::Sparks,
        Entrance::Salute,
        Entrance::Bolt,
        Entrance::Blizzard,
        Entrance::Camel,
    ];

    pub fn number(self) -> u16 {
        self as u16
    }

    pub fn of(number: u16) -> Entrance {
        known(&Self::ALL, number)
    }
}

/// A newer program may send a number that this one has never heard of.
fn known<T: Copy>(all: &[T], number: u16) -> T {
    all.get(usize::from(number)).copied().unwrap_or(all[0])
}

#[derive(Clone, PartialEq, Debug)]
pub struct Guise {
    pub frame: Frame,
    /// As they were sent: black on black, for all we know.
    pub colours: [Hsla; 2],
    pub shines: bool,
    pub entrance: Entrance,
    pub status: SharedString,
}

impl Guise {
    /// Whoever has chosen nothing gets a colour by their number, so that
    /// everybody sees the same one.
    pub fn new(user: UserId, look: Option<&Look>) -> Guise {
        let Some(look) = look else {
            let own = rug(user);
            return Guise {
                frame: Frame::None,
                colours: [own, blend(own, white(), 0.35)],
                shines: false,
                entrance: Entrance::Quiet,
                status: SharedString::default(),
            };
        };
        Guise {
            frame: Frame::of(look.frame),
            colours: look.colours.map(paint),
            shines: look.shines,
            entrance: Entrance::of(look.entrance),
            // A friend may send several lines, and there is place for one.
            status: words(&look.status).into(),
        }
    }

    /// What a person who has chosen nothing begins with.
    pub fn look(&self) -> Look {
        Look {
            frame: self.frame.number(),
            colours: self.colours.map(bytes),
            shines: self.shines,
            entrance: self.entrance.number(),
            status: self.status.to_string(),
        }
    }

    /// The colour of this person wherever there is place for only one.
    pub fn own(&self) -> Hsla {
        self.colours[0]
    }
}

fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn paint([r, g, b]: [u8; 3]) -> Hsla {
    rgb(u32::from_be_bytes([0, r, g, b])).into()
}

pub fn bytes(colour: Hsla) -> [u8; 3] {
    let Rgba { r, g, b, .. } = colour.into();
    [r, g, b].map(|part| (part * 255.).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_numbers_are_nothing_special() {
        for frame in Frame::ALL {
            assert_eq!(Frame::of(frame.number()), frame);
        }
        for entrance in Entrance::ALL {
            assert_eq!(Entrance::of(entrance.number()), entrance);
        }
        for number in [8, 700, u16::MAX] {
            assert_eq!(Frame::of(number), Frame::None);
            assert_eq!(Entrance::of(number), Entrance::Quiet);
        }
    }

    #[test]
    fn status_is_one_line() {
        let look = Look {
            status: " ем\n\r плов\u{2028}\t".into(),
            ..Look::default()
        };
        let guise = Guise::new(UserId([1; 32]), Some(&look));
        assert_eq!(guise.status, "ем плов");
    }

    #[test]
    fn colours_come_back_as_they_were() {
        for n in 0..=255_u8 {
            let colour = [n, n.wrapping_mul(7), 255 - n];
            assert_eq!(bytes(paint(colour)), colour);
        }
    }

    #[test]
    fn who_has_not_chosen_has_a_colour() {
        let [anya, borya] = [1, 2].map(|n| UserId([n; 32]));
        let guise = Guise::new(anya, None);
        assert_eq!(guise.own(), rug(anya));
        assert_ne!(guise.own(), Guise::new(borya, None).own());
        let look = Look {
            colours: [[255, 0, 0], [0, 0, 255]],
            ..Look::default()
        };
        let red = Hsla::from(rgb(0xff0000));
        assert_eq!(Guise::new(anya, Some(&look)).own(), red);
    }
}
