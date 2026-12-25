//! What can be behind the words: a landscape or a picture of one's own. The
//! sheet, the veil and the main colour are chosen by this and nothing else.

use gpui_kit::Hsla;

use super::{LAYERS, Scene};

/// The highest mountains begin here.
const LAND: f32 = 0.45;
/// No sky can be seen below that.
const HORIZON: f32 = 0.87;

/// Heights are counted from the top, and the whole window is 1.
pub trait Backdrop {
    /// Everything large that can be seen.
    fn colours(&self) -> Vec<Hsla>;

    /// What may be at this height. Whatever is chosen by that is still seen,
    /// though less and less, as far as `reach`.
    fn behind(&self, y: f32, reach: [f32; 2]) -> Vec<Hsla>;

    /// The main colour at this height.
    fn tone(&self, y: f32) -> Hsla;

    /// For what should stand out on something dark and on something light.
    fn accents(&self) -> [Hsla; 2];

    /// What to tint a dark sheet and a light one with, so that they belong
    /// here.
    fn tints(&self) -> [Hsla; 2];
}

impl Backdrop for Scene {
    fn colours(&self) -> Vec<Hsla> {
        self.sky().into_iter().chain(self.land()).collect()
    }

    /// Here the colours change as evenly as the veil does.
    fn behind(&self, y: f32, _: [f32; 2]) -> Vec<Hsla> {
        let sky = (y < HORIZON).then(|| self.sky_at(y));
        let land = self.land().into_iter().filter(|_| y >= LAND);
        sky.into_iter().chain(land).collect()
    }

    fn tone(&self, y: f32) -> Hsla {
        match y {
            ..0.6 => self.sky()[0],
            ..0.8 => self.colour(1),
            ..0.9 => self.colour(3),
            _ => self.colour(4),
        }
    }

    fn accents(&self) -> [Hsla; 2] {
        [0, 1].map(|on| self.by_the_clock(|light| light.accents[on]))
    }

    /// The ground under the feet, and the haze that everything fades into.
    fn tints(&self) -> [Hsla; 2] {
        let haze = self.by_the_clock(|light| light.haze);
        [self.colour(LAYERS - 1), haze]
    }
}
