//! Some words lie right on the landscape. The light behind them is dimmed just
//! enough to read them, and where nothing is written it shines as it is.

use gpui_kit::{Hsla, white};

use super::easel::{Easel, blend};
use super::{LAYERS, Scene};
use crate::look::contrast::{brightness, contrast, over};

/// Where the words are, in heights of the window.
#[derive(Clone, Copy)]
pub(super) struct Words {
    /// The bar at the top is this high.
    pub bar: f32,
    /// The channels and the friends are to the left of it, and to the right is
    /// the sheet. There nothing has to be dimmed, and its edge hides that of
    /// the veil.
    pub column: f32,
    /// Nothing is written in the column from here to there.
    pub road: [f32; 2],
}

/// The veil is counted at these heights and changes evenly between them.
const HEIGHTS: [f32; 9] = [0., 0.1, 0.2, 0.327, 0.45, 0.55, 0.636, 0.86, 1.];
/// The highest mountains begin here.
const LAND: f32 = 0.45;
/// No sky can be seen below that.
const HORIZON: f32 = 0.87;
/// White text is read well when nothing behind it is brighter than this lets.
const LEAST: f32 = 7.4;
/// How soon the light comes back below the bar and at the road.
const EDGE: f32 = 0.1;
const STEPS: usize = 6;

pub(super) struct Veil {
    dense: [Hsla; HEIGHTS.len()],
    words: Option<Words>,
}

impl Veil {
    pub fn over(scene: &Scene, words: Option<Words>) -> Veil {
        let land: [Hsla; LAYERS] = std::array::from_fn(|layer| scene.colour(layer));
        let dense = HEIGHTS.map(|y| {
            // As dark as it takes, but of the colour of what it covers, or it
            // looks like dirt.
            let colour = deep(match y {
                ..0.6 => scene.sky()[0],
                ..0.8 => land[1],
                ..0.9 => land[3],
                _ => land[4],
            });
            let sky = (y < HORIZON).then(|| scene.sky_at(y));
            let land = land.iter().filter(|_| y >= LAND).copied();
            let behind = sky.into_iter().chain(land);
            let dense = behind.map(|behind| enough(colour, behind));
            colour.opacity(dense.fold(0., f32::max))
        });
        Veil { dense, words }
    }

    pub fn at(&self, x: f32, y: f32) -> Hsla {
        self.full(y).opacity(self.written(x, y))
    }

    /// Something brighter than the sky around it, such as the moon, fades into
    /// that sky.
    pub fn dimmed(&self, x: f32, y: f32, disc: Hsla, sky: Hsla) -> Hsla {
        let written = self.written(x, y);
        if written == 0. {
            return disc;
        }
        let mut dims = (0..50).map(|part| blend(disc, sky, part as f32 / 50.));
        let dim = dims.find(|dim| is_read(over(self.full(y), *dim)));
        blend(disc, dim.unwrap_or(sky), written)
    }

    /// Whether there are words, from 0 to 1.
    pub fn written(&self, x: f32, y: f32) -> f32 {
        let Some(words) = self.words else {
            return 0.;
        };
        let bar = 1. - (y - words.bar) / EDGE;
        let column = if x < words.column {
            words.beside(y)
        } else {
            0.
        };
        let written = bar.max(column).clamp(0., 1.);
        written * written * (3. - 2. * written)
    }

    fn full(&self, y: f32) -> Hsla {
        let next = HEIGHTS.iter().position(|height| *height >= y);
        let next = next.unwrap_or(HEIGHTS.len() - 1).max(1);
        let (top, bottom) = (HEIGHTS[next - 1], HEIGHTS[next]);
        let part = ((y - top) / (bottom - top)).clamp(0., 1.);
        blend(self.dense[next - 1], self.dense[next], part)
    }

    pub fn paint(&self, easel: &mut Easel) {
        let Some(words) = self.words else {
            return;
        };
        let mut heights = HEIGHTS.to_vec();
        let ([top, bottom], edge) = (words.road, words.edge());
        for part in (0..=STEPS).map(|k| k as f32 / STEPS as f32) {
            let lit = words.bar + EDGE * part;
            heights.extend([lit, top + edge * part, bottom - edge * part]);
        }
        heights.retain(|height| (0. ..=1.).contains(height));
        heights.sort_by(f32::total_cmp);
        for across in [[0., words.column], [words.column, easel.width]] {
            for height in heights.windows(2) {
                let [from, to] = [height[0], height[1]];
                let at = |y| self.at(across[0], y);
                easel.patch(across, [from, to], at(from), at(to));
            }
        }
    }
}

impl Words {
    fn beside(&self, y: f32) -> f32 {
        let [top, bottom] = self.road;
        let inside = (y - top).min(bottom - y);
        1. - (inside / self.edge()).clamp(0., 1.)
    }

    /// Even a short road is lit in the middle.
    fn edge(&self) -> f32 {
        let [top, bottom] = self.road;
        (0.42 * (bottom - top)).clamp(0.001, EDGE)
    }
}

fn is_read(on: Hsla) -> bool {
    contrast(white(), on) >= LEAST
}

/// Of the same colour, but as dark as a night.
pub(super) fn deep(colour: Hsla) -> Hsla {
    let mut deep = Hsla {
        s: colour.s.max(0.5),
        l: 0.6,
        ..colour
    };
    while brightness(deep) > 0.03 {
        deep.l -= 0.01;
    }
    deep
}

/// How dense a veil of this colour must be for words to be read.
fn enough(veil: Hsla, behind: Hsla) -> f32 {
    if is_read(behind) {
        return 0.;
    }
    let (mut thin, mut dense) = (0., 1.);
    for _ in 0..10 {
        let middle = (thin + dense) / 2.;
        match is_read(over(veil.opacity(middle), behind)) {
            true => dense = middle,
            false => thin = middle,
        }
    }
    dense
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Hsla, white};

    use super::super::{Hour, LAYERS, Place, Scene};
    use super::*;
    use crate::look::contrast::{contrast, over};

    const WORDS: Option<Words> = Some(Words {
        bar: 0.06,
        column: 0.32,
        road: [0.68, 0.9],
    });

    /// What is really painted there: the nearest ground or the sky.
    fn behind(scene: &Scene, x: f32, y: f32) -> Hsla {
        let ground = (0..LAYERS).rev().find(|layer| scene.ground(*layer, x) < y);
        ground.map_or_else(|| scene.sky_at(y), |layer| scene.colour(layer))
    }

    #[test]
    fn words_in_the_air_are_read_everywhere() {
        for place in Place::ALL {
            for hour in Hour::ALL {
                let scene = Scene::new(place, hour);
                let veil = Veil::over(&scene, WORDS);
                for x in [0.02, 0.1, 0.2, 0.3] {
                    let above = (0..=68).chain(90..100);
                    for y in above.map(|y| y as f32 / 100.) {
                        let on = over(veil.at(x, y), behind(&scene, x, y));
                        for (opacity, least) in [(1., 7.), (0.84, 4.5), (0.7, 3.)] {
                            let contrast = contrast(white().opacity(opacity), on);
                            let here = format!("{place:?} {hour:?} {x} {y} {opacity}");
                            assert!(contrast >= least, "{here}: {contrast}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn light_is_left_alone_where_nothing_is_written() {
        let scene = Scene::new(Place::Dunes, Hour::Day);
        let veil = Veil::over(&scene, WORDS);
        assert_eq!(veil.at(0.1, 0.79).a, 0., "over the caravan");
        assert_eq!(veil.at(1., 0.5).a, 0., "far from the column");
        assert!(veil.at(1., 0.03).a > 0., "the bar is as wide as the window");
        assert_eq!(Veil::over(&scene, None).at(0.1, 0.1).a, 0.);
        let night = Veil::over(&Scene::new(Place::Dunes, Hour::Night), WORDS);
        assert!(night.at(0.1, 0.1).a < 0.1, "it is dark already");
    }

    /// A line would be seen where it begins.
    #[test]
    fn veil_has_no_edges() {
        for hour in Hour::ALL {
            let veil = Veil::over(&Scene::new(Place::Sea, hour), WORDS);
            let steps = (0..1000).map(|y| y as f32 / 1000.);
            for (x, y) in steps.flat_map(|y| [(0.1, y), (1., y)]) {
                let jump = (veil.at(x, y).a - veil.at(x, y + 0.001).a).abs();
                assert!(jump < 0.03, "{hour:?} {x} {y} {jump}");
            }
        }
    }

    #[test]
    fn moon_does_not_blind_whoever_reads() {
        for hour in Hour::ALL {
            let scene = Scene::new(Place::Peaks, hour);
            let veil = Veil::over(&scene, WORDS);
            let (disc, sky) = (scene.sun().disc, scene.sky_at(0.3));
            let shown = over(veil.at(0.1, 0.3), veil.dimmed(0.1, 0.3, disc, sky));
            assert!(contrast(white(), shown) >= 7., "{hour:?}");
            assert_eq!(veil.dimmed(0.1, 0.79, disc, sky), disc);
        }
    }
}
