//! The shape of the ground. The numbers were chosen by eye in
//! `docs/design/mockup/window/scene.js`, so look there before changing them.

use std::f64::consts::{FRAC_PI_2, PI};
use std::sync::LazyLock;

use aravan_protocol::{ChannelId, ChannelLook, EventId};
use serde::{Deserialize, Serialize};

use super::LAYERS;
use crate::look::signs::nth;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Place {
    Dunes,
    Peaks,
    Forest,
    Sea,
    Steppe,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Weather {
    Clear,
    Snow,
    Rain,
    Fireflies,
    Petals,
    Embers,
}

impl Weather {
    pub const ALL: [Weather; 6] = [
        Weather::Clear,
        Weather::Snow,
        Weather::Rain,
        Weather::Fireflies,
        Weather::Petals,
        Weather::Embers,
    ];
}

impl Place {
    pub const ALL: [Place; 5] = [
        Place::Dunes,
        Place::Peaks,
        Place::Forest,
        Place::Sea,
        Place::Steppe,
    ];

    /// All friends see a channel in the same place, and if nobody has chosen
    /// one, it is still always the same.
    pub fn of(channel: &ChannelId, look: ChannelLook) -> Place {
        Place::chosen(look.place, &channel.0)
    }

    /// The same for an event of the stories.
    pub fn chosen(number: u8, whose: &EventId) -> Place {
        let own = Place::ALL[usize::from(whose.0[0]) % Place::ALL.len()];
        nth(&Place::ALL, number).unwrap_or(own)
    }

    /// In the look of a channel.
    pub fn number(self) -> u8 {
        self as u8 + 1
    }

    pub fn weather(self) -> Weather {
        match self {
            Place::Dunes | Place::Sea => Weather::Clear,
            Place::Peaks => Weather::Snow,
            Place::Forest => Weather::Fireflies,
            Place::Steppe => Weather::Petals,
        }
    }

    pub(super) fn land(self) -> &'static Land {
        &LAND[self as usize]
    }
}

pub(super) struct Land {
    pub tones: Tones,
    /// How tall every layer is, and what it looks like from the side.
    layers: [(f64, Shape); LAYERS],
}

impl Land {
    pub fn shape(&self, layer: usize) -> &Shape {
        &self.layers[layer].1
    }

    /// Of the highest hill, in heights of the window.
    pub fn height(&self, layer: usize) -> f64 {
        self.layers[layer].0
    }

    /// How much the ground rises above the foot of its layer, in heights of
    /// the window.
    pub fn rise(&self, layer: usize, x: f64) -> f64 {
        let (height, shape) = &self.layers[layer];
        height * shape.at(x)
    }
}

/// The colours of the layers at noon and without any haze.
pub(super) enum Tones {
    /// From the farthest layer to the nearest.
    Between(u32, u32),
    Each([u32; LAYERS]),
}

/// The first number is the seed, the second is the width in heights of the
/// window.
pub(super) enum Shape {
    Dune(f64, f64),
    Peaks(f64, f64),
    Hill(f64, f64),
    Flat(f64, f64),
    Island,
    Water,
    Waves,
}

use Shape::{Dune, Flat, Hill, Island, Peaks, Water, Waves};

static LAND: [Land; 5] = [
    Land {
        tones: Tones::Between(0xf3c58b, 0xb4632f),
        layers: [
            (0.10, Dune(1., 0.62)),
            (0.13, Dune(2., 0.8)),
            (0.13, Dune(3., 0.95)),
            (0.10, Dune(4., 1.25)),
            (0.09, Dune(5., 1.5)),
        ],
    },
    Land {
        tones: Tones::Between(0xa9bfd8, 0x33503f),
        layers: [
            (0.30, Peaks(2., 0.19)),
            (0.24, Peaks(5., 0.24)),
            (0.12, Hill(3., 0.35)),
            (0.09, Hill(4., 0.55)),
            (0.08, Hill(5., 0.7)),
        ],
    },
    Land {
        tones: Tones::Between(0x9fc4b4, 0x1c4a3b),
        layers: [
            (0.17, Hill(1., 0.5)),
            (0.16, Hill(2., 0.45)),
            (0.13, Hill(6., 0.5)),
            (0.10, Hill(4., 0.65)),
            (0.08, Hill(8., 0.8)),
        ],
    },
    Land {
        // The water has nothing to do with the sand in front of it.
        tones: Tones::Each([0x7fa8b8, 0x2f93b8, 0x1f7fa8, 0xeac893, 0xd9a468]),
        layers: [
            (0.10, Island),
            (0.05, Water),
            (0.02, Waves),
            (0.07, Flat(4., 0.6)),
            (0.08, Dune(8., 1.6)),
        ],
    },
    Land {
        tones: Tones::Between(0xbcd6a0, 0x4b7a34),
        layers: [
            (0.24, Peaks(9., 0.26)),
            (0.13, Hill(2., 0.6)),
            (0.12, Hill(7., 0.7)),
            (0.09, Flat(4., 0.8)),
            (0.08, Hill(3., 0.9)),
        ],
    },
];

impl Shape {
    pub fn is_water(&self) -> bool {
        matches!(self, Water | Waves)
    }

    fn at(&self, x: f64) -> f64 {
        match *self {
            Dune(seed, width) => {
                let (dune, part) = split(x / width + seed);
                let height = 0.5 + 0.5 * hash(seed, dune);
                // The wind makes one side long and the other one steep.
                height
                    * match part < 0.62 {
                        true => (part / 0.62 * FRAC_PI_2).sin().powf(1.7),
                        false => ((part - 0.62) / 0.38 * FRAC_PI_2).cos().max(0.).powf(1.25),
                    }
            }
            Peaks(seed, width) => {
                let x = x / width + seed;
                let (peak, part) = split(x);
                let height = |k: f64| match k.rem_euclid(2.) == 0. {
                    true => 0.6 + 0.4 * hash(seed, k),
                    false => 0.12 + 0.25 * hash(seed, k),
                };
                let slope = height(peak) + (height(peak + 1.) - height(peak)) * part;
                slope + 0.035 * (noise(2, x * 9.) - 0.5)
            }
            Hill(seed, width) => 0.25 + 0.75 * noise(0, x / width + seed * 7.),
            Flat(seed, width) => 0.35 + 0.18 * noise(1, x / width + seed * 5.),
            Island => (Hill(9., 0.3).at(x) * 1.6 - 0.9).max(0.),
            // Up to the horizon, where the islands begin.
            Water => 1.,
            Waves => 0.2 * (x * 22. % (2. * PI)).sin(),
        }
    }
}

fn split(x: f64) -> (f64, f64) {
    (x.floor(), x - x.floor())
}

/// A number from 0 to 1 that looks accidental and is always the same.
pub(super) fn hash(seed: f64, i: f64) -> f64 {
    let x = (i * 127.1 + seed * 311.7).sin() * 43758.5453;
    x - x.floor()
}

pub(crate) fn chance(seed: u16, i: usize) -> f32 {
    hash(f64::from(seed), i as f64) as f32
}

pub(super) fn noise(table: usize, x: f64) -> f64 {
    static TABLES: LazyLock<[[f64; 256]; 3]> = LazyLock::new(|| [3, 8, 21].map(accidental));
    let (i, part) = split(x);
    let at = |i: f64| TABLES[table][i.rem_euclid(256.) as usize];
    let smooth = part * part * (3. - 2. * part);
    at(i) * (1. - smooth) + at(i + 1.) * smooth
}

fn accidental(mut seed: u32) -> [f64; 256] {
    std::array::from_fn(|_| {
        seed = seed.wrapping_add(0x6d2b_79f5);
        let mut t = (seed ^ (seed >> 15)).wrapping_mul(1 | seed);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        f64::from(t ^ (t >> 14)) / 4_294_967_296.
    })
}
