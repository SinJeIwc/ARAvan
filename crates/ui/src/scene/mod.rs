//! The road the group travels. Every channel is a place on it, and the sky
//! follows the clock. Here is only where things are and what colour they have;
//! nothing is painted.

mod backdrop;
mod badge;
mod camel;
mod caravan;
mod easel;
mod garland;
mod hour;
mod logo;
mod outline;
mod paint;
mod picture;
mod place;
mod scenery;
mod trail;
mod veil;
mod view;
mod vista;
mod weather;

use gpui_kit::{Hsla, Rgba, rgb};

use hour::Light;
use place::Tones;

pub use backdrop::Backdrop;
pub use badge::{Badge, still};
pub(crate) use camel::{Pose, camels};
pub use caravan::{Walker, rug};
pub(crate) use easel::{Easel, Pen, blend};
pub use garland::Garland;
pub use hour::Hour;
pub use logo::Logo;
pub use picture::Picture;
pub(crate) use place::chance;
pub use place::{Place, Weather};
pub use trail::Trail;
pub use view::{Landscape, look_out};
pub use vista::{Vista, round_corners};

#[cfg(test)]
pub(crate) use picture::tests::worst as worst_pictures;

/// From the farthest hills to the ground under the feet.
pub const LAYERS: usize = 5;

/// The caravan walks on this one.
const ROAD: usize = 3;

/// The foot of every layer, in heights of the window from the top.
const FOOT: [f64; LAYERS] = [0.74, 0.79, 0.845, 0.90, 1.];
/// How fast a layer goes by. The far ones hardly move.
const NEARNESS: [f64; LAYERS] = [0.05, 0.12, 0.26, 0.55, 1.];
/// How much of a layer is lost in the haze.
const HAZE: [f32; LAYERS] = [0.62, 0.42, 0.22, 0.07, 0.];

/// Heights of the window that the camera goes in a second.
const WALK: f64 = 0.022;
const RUN: f64 = 1.43;
const TRAVEL_SECONDS: f32 = 1.25;
const SUNSET_SECONDS: f32 = 1.1;

/// Or the moon.
pub struct Sun {
    /// In widths of the window; everything else is in its heights.
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub disc: Hsla,
    pub halo: Hsla,
}

pub struct Scene {
    camera: f64,
    places: Blend<{ Place::ALL.len() }>,
    hours: Blend<{ Hour::ALL.len() }>,
    /// The camera runs back when the channel is above the last one.
    forward: bool,
    room: Room,
}

/// The caravan walks between the words, so the ground under it has to fit in
/// there.
struct Room {
    /// How much lower than usual the ground is.
    lower: f64,
    /// How much is left of the hills on the road.
    hills: f64,
}

impl Room {
    const WIDE: Room = Room {
        lower: 0.,
        hills: 1.,
    };
}

impl Scene {
    pub fn new(place: Place, hour: Hour) -> Scene {
        Scene {
            camera: 2.,
            places: Blend::still(place as usize),
            hours: Blend::still(hour as usize),
            forward: true,
            room: Room::WIDE,
        }
    }

    /// The same, but nobody walks there, so the ground is as high as it wants
    /// to be.
    fn deserted(&self) -> Scene {
        Scene {
            camera: self.camera,
            places: self.places.clone(),
            hours: self.hours.clone(),
            forward: self.forward,
            room: Room::WIDE,
        }
    }

    /// The caravan may walk only between these heights. In a large window that
    /// changes nothing.
    pub fn make_room(&mut self, [top, bottom]: [f32; 2]) {
        let (top, bottom) = (f64::from(top), f64::from(bottom));
        let hills = Place::ALL.map(|place| place.land().height(ROAD));
        let highest = hills.into_iter().fold(0., f64::max);
        let hills = ((bottom - top) / highest).clamp(0., 1.);
        let foot = FOOT[ROAD].max(top + hills * highest).min(bottom);
        self.room = Room {
            lower: foot - FOOT[ROAD],
            hills,
        };
    }

    pub fn go(&mut self, place: Place, forward: bool) {
        if self.place() != place {
            self.places.turn(place as usize);
            self.forward = forward;
        }
    }

    pub fn turn_to(&mut self, hour: Hour) {
        self.hours.turn(hour as usize);
    }

    /// `pace` is how fast the caravan walks: 1 is as usual, 0 is standing.
    pub fn advance(&mut self, seconds: f32, pace: f32) {
        self.places.advance(seconds / TRAVEL_SECONDS);
        self.hours.advance(seconds / SUNSET_SECONDS);
        let rush = RUN * f64::from((self.places.done * std::f32::consts::PI).sin().max(0.));
        let run = if self.forward { rush } else { -rush };
        self.camera += f64::from(seconds) * (WALK * f64::from(pace) + run);
    }

    /// Where the caravan is or is heading for.
    pub fn place(&self) -> Place {
        Place::ALL[self.places.to]
    }

    /// The hour it is or is about to be.
    pub fn hour(&self) -> Hour {
        Hour::ALL[self.hours.to]
    }

    pub fn is_travelling(&self) -> bool {
        self.places.done < 1.
    }

    /// How much faster than usual everybody walks on the way to another place.
    pub fn hurry(&self) -> f32 {
        1. + 2.2 * (self.places.done * std::f32::consts::PI).sin().max(0.)
    }

    /// 1 when the caravan goes on and -1 when it goes back.
    pub fn heading(&self) -> f32 {
        match self.is_travelling() && !self.forward {
            true => -1.,
            false => 1.,
        }
    }

    /// The caravan is on its way or the sun is going up or down.
    pub fn is_changing(&self) -> bool {
        self.is_travelling() || self.hours.done < 1.
    }

    /// How much there is of every place that can be seen, one in all.
    pub fn shown(&self) -> impl Iterator<Item = (Place, f32)> {
        let places = Place::ALL.into_iter().zip(self.places.shares());
        places.filter(|(_, share)| *share > 0.)
    }

    /// How much of a layer has gone by, in heights of the window.
    fn passed(&self, layer: usize) -> f64 {
        self.camera * NEARNESS[layer] * 1.2
    }

    /// Where the lowest ground of a layer is.
    fn foot(&self, layer: usize) -> f64 {
        // What is behind the road can stay, and what is in front of it may
        // not hide it.
        let lower = if layer < ROAD { 0. } else { self.room.lower };
        FOOT[layer] + lower
    }

    /// How far from the top the ground of a layer is. Both this and `x` are
    /// counted in heights of the window.
    pub fn ground(&self, layer: usize, x: f32) -> f32 {
        let x = f64::from(x) + self.passed(layer);
        let rise = |place: Place| place.land().rise(layer, x);
        let rises = self
            .shown()
            .map(|(place, share)| rise(place) * f64::from(share));
        let hills = if layer == ROAD { self.room.hills } else { 1. };
        (self.foot(layer) - hills * rises.sum::<f64>()) as f32
    }

    pub fn colour(&self, layer: usize) -> Hsla {
        let depth = layer as f32 / (LAYERS - 1) as f32;
        let land = self
            .places
            .mix(Place::ALL.map(|place| match place.land().tones {
                Tones::Between(far, near) => mix(parts(far), parts(near), depth),
                Tones::Each(tones) => parts(tones[layer]),
            }));
        let colour = self.hours.mix(Hour::ALL.map(|hour| {
            let light = hour.light();
            let lit = std::array::from_fn(|k| land[k] * light.tint[k]);
            mix(lit, parts(light.haze), HAZE[layer])
        }));
        let wet = self
            .shown()
            .filter(|(place, _)| place.land().shape(layer).is_water());
        let water: f32 = wet.map(|(_, share)| share).sum();
        // The sky is seen in the water.
        let sky = self.by_hour(|hour| hour.light().sky[1]);
        paint(mix(colour, sky, 0.5 * water))
    }

    /// The coats of the camels. They are lighter than all around, so that they
    /// can be seen at night too.
    fn coat(&self) -> Hsla {
        let coat = parts(0xfff3de);
        paint(self.hours.mix(Hour::ALL.map(|hour| {
            let light = hour.light();
            let coat = mix(coat, parts(light.haze), 0.12);
            std::array::from_fn(|k| coat[k] * light.tint[k].max(0.55))
        })))
    }

    /// What a thing of this colour looks like at this hour.
    pub fn lit(&self, colour: u32) -> Hsla {
        let tint = self.hours.mix(Hour::ALL.map(|hour| hour.light().tint));
        let colour = parts(colour);
        paint(std::array::from_fn(|k| colour[k] * tint[k]))
    }

    /// From the top to the horizon.
    pub fn sky(&self) -> [Hsla; 4] {
        std::array::from_fn(|k| paint(self.by_hour(|hour| hour.light().sky[k])))
    }

    pub fn sky_at(&self, y: f32) -> Hsla {
        let sky = self.sky();
        let band = paint::SKY.windows(2).position(|band| y <= band[1]);
        let Some(band) = band else {
            return sky[3];
        };
        let (top, bottom) = (paint::SKY[band], paint::SKY[band + 1]);
        easel::blend(sky[band], sky[band + 1], (y - top) / (bottom - top))
    }

    fn land(&self) -> [Hsla; LAYERS] {
        std::array::from_fn(|layer| self.colour(layer))
    }

    /// How well the stars are seen, from 0 to 1.
    pub fn stars(&self) -> f32 {
        let [stars, ..] = self
            .hours
            .mix(Hour::ALL.map(|hour| [hour.light().stars; 3]));
        stars
    }

    pub fn sun(&self) -> Sun {
        let [x, y, radius] = self.hours.mix(Hour::ALL.map(|hour| {
            let sun = &hour.light().sun;
            [sun.at[0], sun.at[1], sun.radius]
        }));
        Sun {
            x,
            y,
            radius,
            disc: paint(self.by_hour(|hour| hour.light().sun.disc)),
            halo: paint(self.by_hour(|hour| hour.light().sun.halo)),
        }
    }

    fn by_hour(&self, colour: impl Fn(Hour) -> u32) -> [f32; 3] {
        self.hours.mix(Hour::ALL.map(|hour| parts(colour(hour))))
    }

    fn by_the_clock(&self, colour: impl Fn(&Light) -> u32) -> Hsla {
        paint(self.by_hour(|hour| colour(hour.light())))
    }
}

/// One of several things that slowly gives way to another. When it is hurried,
/// it goes on from the mixture it has reached.
#[derive(Clone)]
struct Blend<const N: usize> {
    from: [f32; N],
    to: usize,
    done: f32,
}

impl<const N: usize> Blend<N> {
    fn still(at: usize) -> Self {
        let from = std::array::from_fn(|k| if k == at { 1. } else { 0. });
        Blend {
            from,
            to: at,
            done: 1.,
        }
    }

    fn turn(&mut self, to: usize) {
        if self.to != to {
            self.from = self.shares();
            (self.to, self.done) = (to, 0.);
        }
    }

    fn advance(&mut self, part: f32) {
        self.done = (self.done + part).min(1.);
    }

    /// How much there is of each, one in all.
    fn shares(&self) -> [f32; N] {
        let gone = ease(self.done);
        let target = |k| if k == self.to { gone } else { 0. };
        std::array::from_fn(|k| self.from[k] * (1. - gone) + target(k))
    }

    fn mix(&self, colours: [[f32; 3]; N]) -> [f32; 3] {
        let shares = self.shares();
        std::array::from_fn(|k| (0..N).map(|n| colours[n][k] * shares[n]).sum())
    }
}

fn ease(t: f32) -> f32 {
    match t < 0.5 {
        true => 4. * t.powi(3),
        false => 1. - (2. - 2. * t).powi(3) / 2.,
    }
}

fn mix(a: [f32; 3], b: [f32; 3], part: f32) -> [f32; 3] {
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * part)
}

fn parts(colour: u32) -> [f32; 3] {
    let Rgba { r, g, b, .. } = rgb(colour);
    [r, g, b]
}

fn paint([r, g, b]: [f32; 3]) -> Hsla {
    Rgba { r, g, b, a: 1. }.into()
}

#[cfg(test)]
mod tests {
    use aravan_protocol::{ChannelId, ChannelLook, EventId};

    use super::*;

    const FRAME: f32 = 1. / 30.;

    fn channel(first: u8) -> ChannelId {
        let mut id = [9; 32];
        id[0] = first;
        ChannelId(EventId(id))
    }

    /// The ground of all layers at some points of the window.
    fn ground(scene: &Scene) -> Vec<f32> {
        let points = (0..LAYERS).flat_map(|layer| (0..20).map(move |x| (layer, x)));
        points
            .map(|(layer, x)| scene.ground(layer, x as f32 / 10.))
            .collect()
    }

    fn furthest(before: &[f32], after: &[f32]) -> f32 {
        let moved = before.iter().zip(after).map(|(b, a)| (b - a).abs());
        moved.fold(0., f32::max)
    }

    #[test]
    fn everyone_sees_the_same_place() {
        let usual = ChannelLook::default();
        let places = [0, 1, 7, 254, 255].map(|first| Place::of(&channel(first), usual));
        use Place::*;
        assert_eq!(places, [Dunes, Peaks, Forest, Steppe, Dunes]);
        let chosen = |place| Place::of(&channel(7), ChannelLook { place, ..usual });
        for place in Place::ALL {
            assert_eq!(chosen(place.number()), place);
        }
        assert_eq!(
            [Dunes, Steppe].map(Place::number),
            [1, 5],
            "as they are sent"
        );
        assert_eq!(
            [6, 255].map(chosen),
            [Forest; 2],
            "a newer program knows more"
        );
    }

    #[test]
    fn hours_cover_the_whole_day() {
        use Hour::*;
        let hours = [0, 4, 5, 10, 11, 16, 17, 21, 22, 23].map(Hour::at);
        let expected = [
            Night, Night, Morning, Morning, Day, Day, Evening, Evening, Night, Night,
        ];
        assert_eq!(hours, expected);
    }

    #[test]
    fn ground_never_leaves_the_window() {
        for place in Place::ALL {
            let scene = Scene::new(place, Hour::Day);
            for layer in 0..LAYERS {
                for x in 0..2000 {
                    let ground = scene.ground(layer, x as f32 / 50.);
                    assert!(
                        (0.3..=1.).contains(&ground),
                        "{place:?} {layer} {x} {ground}"
                    );
                }
            }
        }
    }

    #[test]
    fn ground_has_no_steps() {
        for place in Place::ALL {
            let scene = Scene::new(place, Hour::Day);
            for layer in 0..LAYERS {
                for x in 0..5000 {
                    let at = |x: i32| scene.ground(layer, x as f32 * 0.002);
                    let step = (at(x) - at(x + 1)).abs();
                    assert!(step < 0.02, "{place:?} {layer} {x} {step}");
                }
            }
        }
    }

    #[test]
    fn hurried_travel_ends_at_the_last_place() {
        let mut scene = Scene::new(Place::Dunes, Hour::Day);
        let mut before = ground(&scene);
        let mut watch = |scene: &mut Scene, frames: usize| {
            for _ in 0..frames {
                scene.advance(FRAME, 1.);
                let now = ground(scene);
                let moved = furthest(&before, &now);
                assert!(moved < 0.08, "the ground has jumped by {moved}");
                before = now;
            }
        };
        for turn in 0..10 {
            scene.go(Place::ALL[(turn * 2 + 1) % 5], turn % 3 != 0);
            watch(&mut scene, 3);
        }
        assert!(scene.is_travelling());
        watch(&mut scene, 60);
        assert!(!scene.is_travelling());
        assert_eq!(scene.place(), Place::ALL[19 % 5]);
        assert_eq!(scene.colour(4), colour_of(Place::Steppe, Hour::Day));
    }

    fn colour_of(place: Place, hour: Hour) -> gpui_kit::Hsla {
        Scene::new(place, hour).colour(4)
    }

    #[test]
    fn sky_turns_without_a_flash() {
        let mut scene = Scene::new(Place::Sea, Hour::Night);
        scene.turn_to(Hour::Day);
        let bright = |scene: &Scene| scene.sky()[3].l;
        let (night, mut before) = (bright(&scene), bright(&scene));
        for _ in 0..60 {
            scene.advance(FRAME, 1.);
            let now = bright(&scene);
            assert!(
                now >= before - 0.02 && now - before < 0.12,
                "{before} {now}"
            );
            before = now;
        }
        assert!(before > night + 0.3);
        assert_eq!(scene.sky(), Scene::new(Place::Sea, Hour::Day).sky());
    }

    #[test]
    fn camera_goes_on_for_years() {
        let mut scene = Scene::new(Place::Peaks, Hour::Day);
        scene.advance(1e8, 1.);
        let before = ground(&scene);
        scene.advance(FRAME, 1.);
        let moved = furthest(&before, &ground(&scene));
        assert!(moved > 0. && moved < 0.01, "{moved}");
    }
}
