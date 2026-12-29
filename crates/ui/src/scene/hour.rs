//! The sky and the light at different times of the day.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Hour {
    Morning,
    Day,
    Evening,
    Night,
}

impl Hour {
    pub const ALL: [Hour; 4] = [Hour::Morning, Hour::Day, Hour::Evening, Hour::Night];

    /// On the card of an event.
    pub fn number(self) -> u8 {
        self as u8 + 1
    }

    /// By the hour on the clock, from 0 to 23.
    pub fn at(hour: i8) -> Hour {
        match hour {
            5..11 => Hour::Morning,
            11..17 => Hour::Day,
            17..22 => Hour::Evening,
            _ => Hour::Night,
        }
    }

    pub fn now() -> Hour {
        Hour::at(jiff::ZonedDateTime::now().hour())
    }

    pub(super) fn light(self) -> &'static Light {
        &LIGHT[self as usize]
    }
}

pub(super) struct Light {
    /// From the top to the horizon.
    pub sky: [u32; 4],
    /// What is far away fades into it.
    pub haze: u32,
    /// What the light leaves of red, green and blue.
    pub tint: [f32; 3],
    /// On something dark and on something light.
    pub accents: [u32; 2],
    /// How well the stars are seen.
    pub stars: f32,
    pub sun: Sun,
}

/// Or the moon.
pub(super) struct Sun {
    /// From the left in widths of the window, from the top in its heights.
    pub at: [f32; 2],
    /// In heights of the window.
    pub radius: f32,
    pub disc: u32,
    pub halo: u32,
}

static LIGHT: [Light; 4] = [
    Light {
        sky: [0x33406f, 0x8d6a9d, 0xf0a08c, 0xffdfb0],
        haze: 0xf6bd9f,
        tint: [0.98, 0.80, 0.80],
        accents: [0xffc09a, 0xb04a63],
        stars: 0.12,
        sun: Sun {
            at: [0.24, 0.60],
            radius: 0.042,
            disc: 0xfff3d6,
            halo: 0xffcf9a,
        },
    },
    Light {
        sky: [0x2b76be, 0x4f9ddb, 0x9ccdec, 0xe3f2ee],
        haze: 0xbcdeea,
        tint: [1., 1., 1.],
        accents: [0xffd873, 0x1f69ad],
        stars: 0.,
        sun: Sun {
            at: [0.70, 0.20],
            radius: 0.036,
            disc: 0xfffdf0,
            halo: 0xfff3c4,
        },
    },
    Light {
        sky: [0x271a49, 0x6d2b66, 0xe2553f, 0xffb95e],
        haze: 0xf07f4c,
        tint: [1., 0.60, 0.56],
        accents: [0xffb765, 0xbf4329],
        stars: 0.25,
        sun: Sun {
            at: [0.155, 0.655],
            radius: 0.062,
            disc: 0xfff0c2,
            halo: 0xffb14d,
        },
    },
    Light {
        sky: [0x060a1c, 0x0d1735, 0x1a2c58, 0x345189],
        haze: 0x2b467a,
        tint: [0.30, 0.36, 0.60],
        accents: [0xa9c1ff, 0x3b58a6],
        stars: 1.,
        sun: Sun {
            at: [0.16, 0.17],
            radius: 0.030,
            disc: 0xf4f1dc,
            halo: 0x93a9dc,
        },
    },
];
