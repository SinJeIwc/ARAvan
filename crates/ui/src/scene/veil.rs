//! Some words lie right on the landscape. The light behind them is dimmed just
//! enough to read them, and where nothing is written it shines as it is.

use gpui_kit::{Hsla, white};

use super::Backdrop;
use super::easel::{Easel, blend};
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
    /// How soon the light comes back to the right of the column.
    pub fade: f32,
    /// There is a name to the right of this and above that. The edge of the
    /// sheet hides that of the veil here too.
    pub hall: Option<[f32; 2]>,
}

/// The veil is counted at these heights and changes evenly between them.
const HEIGHTS: [f32; 9] = [0., 0.1, 0.2, 0.327, 0.45, 0.55, 0.636, 0.86, 1.];
/// White text is read well when nothing behind it is brighter than this lets.
const LEAST: f32 = 7.4;
/// How soon the light comes back below the bar and at the road.
const EDGE: f32 = 0.1;
const STEPS: usize = 6;
/// How high the rows are where the light comes back from left to right, in
/// pixels.
const THIN: f32 = 3.;

pub(super) struct Veil {
    dense: [Hsla; HEIGHTS.len()],
    words: Option<Words>,
}

impl Veil {
    pub fn over(backdrop: &dyn Backdrop, words: Option<Words>) -> Veil {
        let dense = std::array::from_fn(|k| {
            // As dark as it takes, but of the colour of what it covers, or it
            // looks like dirt.
            let colour = deep(backdrop.tone(HEIGHTS[k]));
            let next = (k + 1).min(HEIGHTS.len() - 1);
            let reach = [HEIGHTS[k.saturating_sub(1)], HEIGHTS[next]];
            let behind = backdrop.behind(HEIGHTS[k], reach).into_iter();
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
        let column = match x - words.column {
            beside if beside < 0. => words.beside(y),
            beside if beside < words.fade => words.beside(y) * (1. - beside / words.fade),
            _ => 0.,
        };
        let hall = words.hall.filter(|[left, _]| x >= *left);
        let hall = hall.map_or(0., |[_, bottom]| 1. - (y - bottom) / EDGE);
        let written = bar.max(column).max(hall).clamp(0., 1.);
        written * written * (3. - 2. * written)
    }

    fn fade(&self, [from, to]: [f32; 2], easel: &mut Easel) {
        let rows = (1. / easel.pixels(THIN)).ceil().max(1.);
        for row in 0..rows as usize {
            let down = [row, row + 1].map(|row| row as f32 / rows);
            let middle = (down[0] + down[1]) / 2.;
            for step in 0..STEPS {
                let x = |step| from + (to - from) * step as f32 / STEPS as f32;
                let across = [x(step), x(step + 1)];
                let [left, right] = across.map(|x| self.at(x, middle));
                easel.strip(across, down, left, right);
            }
        }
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
            heights.extend(words.hall.map(|[_, bottom]| bottom + EDGE * part));
        }
        heights.retain(|height| (0. ..=1.).contains(height));
        heights.sort_by(f32::total_cmp);
        let hall = words.hall.map_or(easel.width, |[left, _]| left);
        let dark = words.column.min(easel.width);
        let lit = (words.column + words.fade).clamp(dark, easel.width);
        let hall = hall.clamp(lit, easel.width);
        if dark < lit {
            self.fade([dark, lit], easel);
        }
        let columns = [[0., dark], [lit, hall], [hall, easel.width]];
        for across in columns.into_iter().filter(|[from, to]| from < to) {
            for height in heights.windows(2) {
                let [from, to] = [height[0], height[1]];
                let at = |y| self.at(across[0], y);
                easel.patch(across, [from, to], at(from), at(to));
            }
        }
    }
}

impl Words {
    /// They are only to the left of it.
    pub fn until(column: f32) -> Words {
        Words {
            bar: -1.,
            column,
            road: [1., 1.],
            fade: 0.9,
            hall: None,
        }
    }

    /// They are only under this height.
    pub fn below(top: f32, width: f32) -> Words {
        Words {
            bar: -1.,
            column: width,
            road: [-1., top],
            fade: 0.,
            hall: None,
        }
    }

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

pub(super) fn is_read(on: Hsla) -> bool {
    contrast(white(), on) >= LEAST
}

/// Of the same colour, but as dark as a night.
pub(super) fn deep(colour: Hsla) -> Hsla {
    let mut deep = Hsla {
        // Grey stays grey.
        s: (3. * colour.s).min(colour.s.max(0.5)),
        l: 0.6,
        ..colour
    };
    while brightness(deep) > 0.03 {
        deep.l -= 0.01;
    }
    deep
}

/// How dense a veil of this colour must be for words to be read.
pub(super) fn enough(veil: Hsla, behind: Hsla) -> f32 {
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
pub(super) mod tests {
    use gpui_kit::{Hsla, white};

    use super::super::{Hour, LAYERS, Place, Scene};
    use super::*;
    use crate::look::contrast::{contrast, over};
    use crate::look::mark;

    pub const WORDS: Option<Words> = Some(Words {
        bar: 0.06,
        column: 0.32,
        road: [0.68, 0.9],
        fade: 0.,
        hall: Some([1.2, 0.2]),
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
                        let open = contrast(white(), over(mark(), on));
                        assert!(open >= 7., "{place:?} {hour:?} {x} {y}: {open} on the mark");
                        for (opacity, least) in [(1., 7.), (0.84, 4.5), (0.7, 3.)] {
                            let contrast = contrast(white().opacity(opacity), on);
                            let here = format!("{place:?} {hour:?} {x} {y} {opacity}");
                            assert!(contrast >= least, "{here}: {contrast}");
                        }
                    }
                }
                for y in (0..=20).map(|y| y as f32 / 100.) {
                    let on = over(veil.at(1.3, y), behind(&scene, 1.3, y));
                    assert!(contrast(white(), on) >= 7., "{place:?} {hour:?} {y}");
                }
            }
        }
    }

    #[test]
    fn words_at_the_bottom_are_read_and_the_sky_is_lit() {
        let views = Place::ALL.map(|place| Hour::ALL.map(|hour| (place, hour)));
        // One line on a dialog, and two on the cover of an event.
        let views = [0.65, 0.4, 0.2].map(|top| (top, views));
        let views = { views }
            .into_iter()
            .flat_map(|(top, views)| views.into_iter().flatten().map(move |it| (top, it)));
        for (top, (place, hour)) in views {
            let scene = Scene::new(place, hour);
            let veil = Veil::over(&scene, Some(Words::below(top, 4.)));
            for (x, y) in (0..=10).flat_map(|x| (0..=20).map(move |y| (x, y))) {
                let (x, y) = (4. * x as f32 / 10.01, y as f32 / 20.);
                let on = over(veil.at(x, y), behind(&scene, x, y));
                if y >= top {
                    let read = contrast(white(), on);
                    assert!(read >= 7., "{top} {place:?} {hour:?} {x} {y}: {read}");
                } else if y < top - 0.1 {
                    assert_eq!(veil.at(x, y).a, 0.);
                }
            }
        }
    }

    #[test]
    fn words_on_a_card_are_read_and_the_rest_is_lit() {
        const END: f32 = 2.;
        for (place, hour) in Place::ALL
            .into_iter()
            .flat_map(|place| Hour::ALL.map(|hour| (place, hour)))
        {
            let scene = Scene::new(place, hour);
            let veil = Veil::over(&scene, Some(Words::until(END)));
            for (x, y) in (0..=10).flat_map(|x| (0..=20).map(move |y| (x, y))) {
                let (x, y) = (END * x as f32 / 10.01, y as f32 / 20.);
                let on = over(veil.at(x, y), behind(&scene, x, y));
                let read = contrast(white(), on);
                assert!(read >= 7., "{place:?} {hour:?} {x} {y}: {read}");
                assert_eq!(veil.at(END + 1., y).a, 0.);
            }
        }
    }

    #[test]
    fn light_is_left_alone_where_nothing_is_written() {
        let scene = Scene::new(Place::Dunes, Hour::Day);
        let veil = Veil::over(&scene, WORDS);
        assert_eq!(veil.at(0.1, 0.79).a, 0., "over the caravan");
        assert_eq!(veil.at(1., 0.5).a, 0., "far from the column");
        assert_eq!(veil.at(1., 0.18).a, 0., "to the left of the hall");
        assert_eq!(veil.at(1.3, 0.5).a, 0., "under the hall");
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
            for (x, y) in steps.flat_map(|y| [(0.1, y), (1., y), (1.3, y)]) {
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
