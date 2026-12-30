//! Which part of a picture is inside the frame.

use std::ops::RangeInclusive;

/// How many times nearer than the farthest a picture may come.
pub const ZOOMS: RangeInclusive<f32> = 1.0..=5.0;

/// It knows nothing of pixels, so a better copy of the same picture can take the
/// place of the first one.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cut {
    /// Of the frame, in parts of the picture.
    middle: [f32; 2],
    zoom: f32,
}

/// The picture and the frame: how many times wider than high each is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shapes {
    pub picture: f32,
    pub frame: f32,
}

impl Cut {
    /// As much as there can be.
    pub fn whole() -> Cut {
        Cut {
            middle: [0.5; 2],
            zoom: *ZOOMS.start(),
        }
    }

    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// The frame on the picture, in parts of that: the left top corner and the
    /// size.
    pub fn frame(&self, shapes: Shapes) -> ([f32; 2], [f32; 2]) {
        let inside = self.inside(shapes);
        ([0, 1].map(|k| self.middle[k] - inside[k] / 2.), inside)
    }

    /// How wide and how high the inside of the frame is, in parts of the
    /// picture.
    fn inside(&self, shapes: Shapes) -> [f32; 2] {
        let Shapes { picture, frame } = shapes;
        [(frame / picture).min(1.), (picture / frame).min(1.)].map(|side| side / self.zoom)
    }

    /// There is no place in the frame without the picture.
    fn kept_inside(self, shapes: Shapes) -> Cut {
        let inside = self.inside(shapes);
        let middle = [0, 1].map(|k| {
            let least = inside[k] / 2.;
            self.middle[k].clamp(least, (1. - least).max(least))
        });
        Cut { middle, ..self }
    }

    /// The frame goes so far to the right and down, in parts of the picture.
    pub fn moved(self, by: [f32; 2], shapes: Shapes) -> Cut {
        self.aimed([0, 1].map(|k| self.middle[k] + by[k]), shapes)
    }

    /// The same in frames.
    pub fn stepped(self, by: [f32; 2], shapes: Shapes) -> Cut {
        let inside = self.inside(shapes);
        self.moved([0, 1].map(|k| by[k] * inside[k]), shapes)
    }

    /// This place of the picture is in the middle, if it can be there.
    pub fn aimed(self, middle: [f32; 2], shapes: Shapes) -> Cut {
        Cut { middle, ..self }.kept_inside(shapes)
    }

    /// What is at `there` stays there. That is counted in frames from the middle
    /// of the frame.
    pub fn zoomed(self, zoom: f32, there: [f32; 2], shapes: Shapes) -> Cut {
        let zoom = zoom.clamp(*ZOOMS.start(), *ZOOMS.end());
        let before = self.inside(shapes);
        let after = Cut { zoom, ..self }.inside(shapes);
        let middle = [0, 1].map(|k| self.middle[k] + there[k] * (before[k] - after[k]));
        Cut { middle, zoom }.kept_inside(shapes)
    }

    /// The picture was turned to the right, and the same is in the middle.
    /// `shapes` are those after that.
    pub fn turned(self, shapes: Shapes) -> Cut {
        let [x, y] = self.middle;
        let middle = [1. - y, x];
        Cut { middle, ..self }.kept_inside(shapes)
    }

    /// Where the whole picture lies if the frame is one wide and one high and
    /// stands at zero: the left top corner and the size.
    pub fn picture(&self, shapes: Shapes) -> ([f32; 2], [f32; 2]) {
        let inside = self.inside(shapes);
        let corner = [0, 1].map(|k| 0.5 - self.middle[k] / inside[k]);
        (corner, inside.map(|side| 1. / side))
    }

    /// What is in the frame, in pixels of a picture of this size: the left top
    /// corner and the size.
    pub fn pixels(&self, picture: [u32; 2], frame: f32) -> ([u32; 2], [u32; 2]) {
        let shapes = Shapes {
            picture: picture[0] as f32 / picture[1] as f32,
            frame,
        };
        let inside = self.kept_inside(shapes).inside(shapes);
        let side = [0, 1].map(|k| {
            let side = (inside[k] * picture[k] as f32).round() as u32;
            side.clamp(1, picture[k])
        });
        let corner = [0, 1].map(|k| {
            let corner = (self.middle[k] * picture[k] as f32 - side[k] as f32 / 2.).round();
            (corner.max(0.) as u32).min(picture[k] - side[k])
        });
        (corner, side)
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const SIZE: [u32; 2] = [1600, 900];
    const SQUARE: Shapes = shapes(1.);

    const fn shapes(frame: f32) -> Shapes {
        Shapes {
            picture: 1600. / 900.,
            frame,
        }
    }

    #[test]
    fn at_first_it_is_the_middle_of_the_picture() {
        let whole = Cut::whole();
        assert_eq!(whole.pixels(SIZE, 1.), ([350, 0], [900, 900]));
        assert_eq!(whole.pixels(SIZE, 2.), ([0, 50], [1600, 800]));
    }

    #[test]
    fn frame_goes_up_to_the_edge_of_the_picture() {
        let cut = Cut::whole().moved([-0.1, 0.5], SQUARE);
        assert_eq!(cut.pixels(SIZE, 1.), ([190, 0], [900, 900]));
        let cut = cut.moved([9., 0.], SQUARE);
        assert_eq!(cut.pixels(SIZE, 1.), ([700, 0], [900, 900]));
        let cut = cut.stepped([-0.1, 0.], SQUARE);
        assert_eq!(cut.pixels(SIZE, 1.), ([610, 0], [900, 900]));
        let ([left, top], _) = cut.frame(SQUARE);
        assert!((left * 1600. - 610.).abs() < 0.01 && top.abs() < 1e-4);
    }

    #[test]
    fn frame_comes_to_the_place_it_was_shown() {
        let near = Cut::whole().zoomed(3., [0.; 2], SQUARE);
        let there = near.aimed([0.5, 0.25], SQUARE);
        assert_eq!(there.pixels(SIZE, 1.), ([650, 75], [300, 300]));
        let corner = near.aimed([1., 1.], SQUARE);
        assert_eq!(corner.pixels(SIZE, 1.), ([1300, 600], [300, 300]));
    }

    #[test]
    fn picture_comes_nearer_where_the_mouse_is() {
        // At the left top corner of the frame.
        let near = Cut::whole().zoomed(2., [-0.5, -0.5], SQUARE);
        assert_eq!(near.pixels(SIZE, 1.), ([350, 0], [450, 450]));
        let back = near.zoomed(1., [-0.5, -0.5], SQUARE);
        assert_eq!(back.pixels(SIZE, 1.), ([350, 0], [900, 900]));
        assert_eq!(near.zoomed(99., [0.; 2], SQUARE).zoom(), 5.);
        assert_eq!(near.zoomed(0., [0.; 2], SQUARE).zoom(), 1.);
    }

    #[test]
    fn turned_picture_shows_the_same() {
        let shapes = |picture| Shapes { picture, frame: 1. };
        let (lying, standing) = (shapes(16. / 9.), shapes(9. / 16.));
        let cut = Cut::whole().zoomed(3., [0.; 2], lying);
        let cut = cut.stepped([-1., -0.5], lying);
        let ([left, top], side) = cut.pixels(SIZE, 1.);
        let turned = cut.turned(standing);
        let high = SIZE[1];
        let corner = [high - top - side[1], left];
        assert_eq!(turned.pixels([high, SIZE[0]], 1.), (corner, side));
        let mut round = cut;
        for shapes in [standing, lying, standing, lying] {
            round = round.turned(shapes);
        }
        assert_eq!(round.pixels(SIZE, 1.), cut.pixels(SIZE, 1.));
    }

    proptest! {
        /// Whatever the person does, the frame is full.
        #[test]
        fn frame_never_leaves_the_picture(
            width in 1u32..3000, height in 1u32..3000, frame in prop::sample::select(vec![1., 200. / 142.]),
            steps in proptest::collection::vec((0u8..4, -3f32..3., -3f32..3., 0f32..6.), 0..12),
        ) {
            let mut size = [width, height];
            let mut cut = Cut::whole();
            let of = |size: [u32; 2]| Shapes { picture: size[0] as f32 / size[1] as f32, frame };
            for (what, x, y, zoom) in steps {
                cut = match what {
                    0 => cut.stepped([x, y], of(size)),
                    1 => cut.zoomed(zoom, [x / 6., y / 6.], of(size)),
                    2 => cut.aimed([x, y], of(size)),
                    _ => {
                        size.reverse();
                        cut.turned(of(size))
                    }
                };
                let ([left, top], [wide, high]) = cut.pixels(size, frame);
                prop_assert!(wide > 0 && high > 0);
                prop_assert!(left + wide <= size[0] && top + high <= size[1]);
                let (corner, side) = cut.picture(of(size));
                for k in [0, 1] {
                    prop_assert!(corner[k] < 1e-3 && corner[k] + side[k] > 1. - 1e-3);
                }
            }
        }
    }
}
