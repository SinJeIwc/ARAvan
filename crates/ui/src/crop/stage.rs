//! Where the picture and the frame lie on the screen. The whole picture is
//! seen, and the frame goes over it.

use gpui_kit::{Bounds, Pixels, Point, point, px, size};

use super::cut::{Cut, Shapes};

/// The shorter side of the widest frame, in parts of the shorter side of the
/// room. A very long picture is shown larger than the room for that.
const FIRST: f32 = 0.5;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stage {
    pub picture: Bounds<Pixels>,
    pub frame: Bounds<Pixels>,
    /// How much of the picture the frame passes for one pixel of the hand.
    passes: [f32; 2],
}

impl Stage {
    /// `least` is for the shorter side of the frame: a smaller one is hard to
    /// hold.
    pub fn new(room: Bounds<Pixels>, least: Pixels, cut: &Cut, shapes: Shapes) -> Stage {
        let sides = [room.size.width, room.size.height].map(f32::from);
        let short = sides[0].min(sides[1]);
        let (corner, inside) = cut.frame(shapes);
        let shorter = |inside: [f32; 2]| inside[0] * (1. / shapes.frame).min(1.);
        let wide = [
            sides[0].min(sides[1] * shapes.picture),
            short * FIRST / shorter(Cut::whole().frame(shapes).1),
            f32::from(least).min(short) / shorter(inside),
        ];
        let wide = wide.into_iter().fold(1., f32::max);
        let whole = [wide, wide / shapes.picture];
        // When not all of the picture is seen, it goes the other way under the
        // frame, and both come to their ends at once.
        let along = [0, 1].map(|k| {
            let frame = inside[k] * whole[k];
            let seen = whole[k].min(sides[k]);
            let (free, way) = (1. - inside[k], seen - frame);
            let is_free = free > 1e-4 && way > 1e-2;
            let part = if is_free { corner[k] / free } else { 0.5 };
            let start = (sides[k] - seen) / 2. + part * way;
            let passes = if is_free { free / way } else { 0. };
            (start - corner[k] * whole[k], start, frame, passes)
        });
        let at = |x: f32, y: f32| room.origin + point(px(x), px(y));
        let [x, y] = along;
        Stage {
            picture: Bounds::new(at(x.0, y.0), size(px(whole[0]), px(whole[1]))),
            frame: Bounds::new(at(x.1, y.1), size(px(x.2), px(y.2))),
            passes: [x.3, y.3],
        }
    }

    /// The hand has gone so far. How far the frame goes, in parts of the
    /// picture.
    pub fn passed(&self, by: Point<Pixels>) -> [f32; 2] {
        [
            f32::from(by.x) * self.passes[0],
            f32::from(by.y) * self.passes[1],
        ]
    }

    /// Where it is in the picture, in parts of that.
    pub fn part(&self, place: Point<Pixels>) -> [f32; 2] {
        let far = place - self.picture.origin;
        [
            far.x / self.picture.size.width,
            far.y / self.picture.size.height,
        ]
    }

    /// From the middle of the frame, in frames.
    pub fn off_the_middle(&self, place: Point<Pixels>) -> [f32; 2] {
        let far = place - self.frame.center();
        [
            far.x / self.frame.size.width,
            far.y / self.frame.size.height,
        ]
    }

    /// The corners of the frame, and which way from its middle each is.
    pub fn corners(&self) -> [(Point<Pixels>, [f32; 2]); 4] {
        [
            (self.frame.origin, [-1., -1.]),
            (self.frame.top_right(), [1., -1.]),
            (self.frame.bottom_left(), [-1., 1.]),
            (self.frame.bottom_right(), [1., 1.]),
        ]
    }

    /// The corner that is not farther than `reach`.
    pub fn corner(&self, place: Point<Pixels>, reach: Pixels) -> Option<[f32; 2]> {
        let far = |corner: &Point<Pixels>| (place - *corner).magnitude() as f32;
        let near = self.corners().into_iter();
        let near = near.filter(|(corner, _)| far(corner) <= reach.into());
        let nearest = near.min_by(|(one, _), (other, _)| far(one).total_cmp(&far(other)));
        nearest.map(|(_, way)| way)
    }

    /// The hand pulls this corner so far. How many times larger the frame is
    /// then.
    pub fn stretched(&self, corner: [f32; 2], by: Point<Pixels>) -> f32 {
        let [wide, high] = [self.frame.size.width, self.frame.size.height].map(f32::from);
        // Only what goes along the diagonal counts.
        let along = corner[0] * f32::from(by.x) * wide + corner[1] * f32::from(by.y) * high;
        (1. + along / (wide * wide + high * high)).max(0.01)
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const LEAST: Pixels = px(50.);

    fn room() -> Bounds<Pixels> {
        Bounds::new(point(px(100.), px(40.)), size(px(400.), px(300.)))
    }

    fn stage(cut: &Cut, picture: f32) -> Stage {
        Stage::new(room(), LEAST, cut, shapes(picture))
    }

    fn shapes(picture: f32) -> Shapes {
        Shapes { picture, frame: 1. }
    }

    fn area(x: f32, y: f32, wide: f32, high: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(wide), px(high)))
    }

    #[test]
    fn whole_picture_is_seen_with_the_frame_over_it() {
        let whole = stage(&Cut::whole(), 1.6);
        assert_eq!(whole.picture, area(100., 65., 400., 250.));
        assert_eq!(whole.frame, area(175., 65., 250., 250.));
        assert_eq!(whole.part(point(px(100.), px(315.))), [0., 1.]);
        assert_eq!(whole.off_the_middle(point(px(425.), px(65.))), [0.5, -0.5]);
    }

    #[test]
    fn hand_and_frame_go_together() {
        for picture in [1.6, 0.4, 9.] {
            let before = stage(&Cut::whole(), picture);
            let by = if picture > 1. { [20., 0.] } else { [0., 20.] };
            let by = point(px(by[0]), px(by[1]));
            let cut = Cut::whole().moved(before.passed(by), shapes(picture));
            let gone = stage(&cut, picture).frame.origin - before.frame.origin;
            assert!((gone - by).magnitude() < 0.1, "{picture}: {gone:?}");
        }
    }

    #[test]
    fn very_long_picture_goes_under_the_frame() {
        let middle = stage(&Cut::whole(), 0.1);
        assert_eq!(middle.frame.size.width, px(150.));
        assert_eq!(middle.frame.center(), room().center());
        let top = Cut::whole().moved([0., -1.], shapes(0.1));
        let top = stage(&top, 0.1);
        assert_eq!(top.frame.top(), room().top());
        assert_eq!(top.picture.top(), room().top());
    }

    #[test]
    fn frame_is_never_too_small_to_hold() {
        let near = Cut::whole().zoomed(5., [0.; 2], shapes(3.));
        let near = Stage::new(room(), LEAST, &near, shapes(3.));
        assert!(near.frame.size.width >= px(49.9));
    }

    #[test]
    fn corner_is_held_from_a_little_way_off() {
        let whole = stage(&Cut::whole(), 1.6);
        let near = |x: f32, y: f32| whole.corner(point(px(x), px(y)), px(20.));
        assert_eq!(near(170., 60.), Some([-1., -1.]));
        assert_eq!(near(430., 300.), Some([1., 1.]));
        assert_eq!(near(425., 100.), None);
        assert_eq!(near(300., 190.), None);
    }

    #[test]
    fn corner_that_is_pulled_out_makes_the_frame_larger() {
        let whole = stage(&Cut::whole(), 1.6);
        let times = |corner, x: f32, y: f32| whole.stretched(corner, point(px(x), px(y)));
        assert_eq!(times([1., 1.], 125., 125.), 1.5);
        assert_eq!(times([-1., 1.], 125., -125.), 0.5);
        assert_eq!(times([-1., 1.], 125., 125.), 1.);
        assert!(times([1., 1.], -900., -900.) > 0.);
    }

    proptest! {
        #[test]
        fn frame_is_always_seen(
            picture in 0.02f32..50., frame in prop::sample::select(vec![1., 200. / 142.]),
            zoom in 1f32..5., x in -1f32..1., y in -1f32..1.,
        ) {
            let shapes = Shapes { picture, frame };
            let cut = Cut::whole().zoomed(zoom, [0.; 2], shapes).moved([x, y], shapes);
            let stage = Stage::new(room(), LEAST, &cut, shapes);
            for (whole, part) in [(room(), stage.frame), (stage.picture, stage.frame)] {
                prop_assert!(part.left() >= whole.left() - px(0.2), "{stage:?}");
                prop_assert!(part.top() >= whole.top() - px(0.2), "{stage:?}");
                prop_assert!(part.right() <= whole.right() + px(0.2), "{stage:?}");
                prop_assert!(part.bottom() <= whole.bottom() + px(0.2), "{stage:?}");
            }
        }
    }
}
