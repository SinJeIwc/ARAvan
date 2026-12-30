//! Draws the picture with the frame over it, and what comes out of that.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{
    App, BorderStyle, Bounds, Corners, CursorStyle, HitboxBehavior, Hsla, Pixels, Window, black,
    canvas, fill, point, px, quad, size, transparent_black, white,
};

use super::stage::Stage;
use super::{Frame, Piece};
use crate::look::{darkness, dp};

/// In points: between the picture and the edge, the shortest frame, and how far
/// from a corner it can still be taken.
const ASIDE: f32 = 14.;
const LEAST: f32 = 60.;
pub const REACH: f32 = 20.;
/// The signs on the corners.
const LONG: f32 = 20.;
const THICK: f32 = 4.;

/// `held` is the way to the corner in the hand, or nothing if that holds all of
/// the frame.
pub fn stage(
    piece: Piece,
    frame: Frame,
    held: Option<Option<[f32; 2]>>,
    place: Rc<Cell<Option<Stage>>>,
) -> impl IntoElement {
    let shapes = piece.shapes(frame);
    let measure = move |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| {
        let rem = window.rem_size();
        let [aside, least, reach] = [ASIDE, LEAST, REACH].map(|side| dp(side).to_pixels(rem));
        let room = Bounds::from_corners(
            bounds.origin + point(aside, aside),
            bounds.bottom_right() - point(aside, aside),
        );
        let stage = Stage::new(room, least, &piece.cut, shapes);
        place.set(Some(stage));
        let mut spots = vec![
            (stage.picture.intersect(&bounds), CursorStyle::PointingHand),
            (stage.frame, CursorStyle::OpenHand),
        ];
        spots.extend(stage.corners().map(|(corner, way)| {
            let near = Bounds::centered_at(corner, size(reach * 2., reach * 2.));
            (near, slanting(way))
        }));
        let spots = spots.into_iter().map(|(spot, cursor)| {
            let spot = window.insert_hitbox(spot, HitboxBehavior::Normal);
            (spot, cursor)
        });
        (stage, spots.collect::<Vec<_>>(), piece)
    };
    let paint = move |bounds: Bounds<Pixels>,
                      (stage, spots, piece): (Stage, Vec<_>, Piece),
                      window: &mut Window,
                      _: &mut App| {
        match held {
            Some(corner) => {
                window.set_window_cursor_style(corner.map_or(CursorStyle::ClosedHand, slanting));
            }
            None => {
                for (spot, cursor) in &spots {
                    window.set_cursor_style(*cursor, spot);
                }
            }
        }
        haze(&piece, bounds, window);
        window.paint_quad(fill(stage.picture.intersect(&bounds), darkness()));
        let wide = f32::from(stage.picture.size.width) * window.scale_factor();
        // It only fails when the video card has no room for it.
        let image = piece.source.at(wide);
        let _ = window.paint_image(bounds, stage.picture, Corners::default(), image, 0, false);
        over(&stage, frame, held.is_some(), bounds, window);
    };
    canvas(measure, paint).size_full()
}

/// What friends will see, as large as the place for it.
pub fn sample(piece: Piece, frame: Frame) -> impl IntoElement {
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        let (corner, sides) = piece.cut.picture(piece.shapes(frame));
        let [wide, high] = [bounds.size.width, bounds.size.height];
        let whole = Bounds::new(
            bounds.origin + point(wide * corner[0], high * corner[1]),
            size(wide * sides[0], high * sides[1]),
        );
        let round = match frame {
            Frame::Round => wide / 2.,
            Frame::Print => px(0.),
        };
        window.paint_quad(fill(bounds, darkness()).corner_radii(round));
        let image = piece
            .source
            .at(f32::from(whole.size.width) * window.scale_factor());
        let _ = window.paint_image(bounds, whole, Corners::all(round), image, 0, false);
    };
    canvas(|_, _, _| (), paint).size_full()
}

fn slanting(corner: [f32; 2]) -> CursorStyle {
    match corner[0] == corner[1] {
        true => CursorStyle::ResizeUpLeftDownRight,
        false => CursorStyle::ResizeUpRightDownLeft,
    }
}

/// The place around the picture has its colours.
fn haze(piece: &Piece, bounds: Bounds<Pixels>, window: &mut Window) {
    let haze = piece.source.haze();
    let _ = window.paint_image(bounds, bounds, Corners::default(), haze, 0, false);
    window.paint_quad(fill(bounds, black().opacity(0.55)));
}

/// The frame itself. What is outside it is darker.
fn over(stage: &Stage, frame: Frame, is_held: bool, bounds: Bounds<Pixels>, window: &mut Window) {
    let there = stage.frame;
    let round = match frame {
        Frame::Round => there.size.width / 2.,
        Frame::Print => px(0.),
    };
    // One border, as wide as it takes.
    let far = bounds.size.width + bounds.size.height;
    let line = |place: Bounds<Pixels>, round: Pixels, wide: Pixels, colour: Hsla| {
        quad(
            place,
            round,
            transparent_black(),
            wide,
            colour,
            BorderStyle::Solid,
        )
    };
    window.paint_quad(line(
        there.dilate(far),
        round + far,
        far,
        black().opacity(0.58),
    ));
    if is_held {
        thirds(there, frame, window);
    }
    if frame == Frame::Round {
        window.paint_quad(line(there, px(0.), px(1.), white().opacity(0.35)));
    }
    let edge = match frame {
        Frame::Round => px(2.),
        // Its corners are enough to see it.
        Frame::Print => px(1.),
    };
    window.paint_quad(line(there.dilate(edge), round + edge, edge, white()));
    let rem = window.rem_size();
    let thick = dp(THICK).to_pixels(rem);
    let long = dp(LONG).to_pixels(rem).min(there.size.height / 3.);
    for (corner, way) in stage.corners() {
        for side in [size(long, thick), size(thick, long)] {
            // They begin a little outside, so that the corner is whole.
            let start = corner + point(thick * way[0], thick * way[1]);
            let end = start - point(side.width * way[0], side.height * way[1]);
            let bar = Bounds::from_corners(start.min(&end), start.max(&end));
            window.paint_quad(fill(bar, white()).corner_radii(thick / 2.));
        }
    }
}

/// Helps to put a face where it looks best.
fn thirds(there: Bounds<Pixels>, frame: Frame, window: &mut Window) {
    let aside = match frame {
        // As long as they are inside the circle.
        Frame::Round => (1. - (1f32 - 1. / 9.).sqrt()) / 2.,
        Frame::Print => 0.,
    };
    let [wide, high] = [there.size.width, there.size.height];
    let mut line = |x: f32, y: f32, long: gpui_kit::Size<Pixels>| {
        let start = there.origin + point(wide * x, high * y);
        window.paint_quad(fill(Bounds::new(start, long), white().opacity(0.4)));
    };
    for part in [1. / 3., 2. / 3.] {
        line(part, aside, size(px(1.), high * (1. - aside * 2.)));
        line(aside, part, size(wide * (1. - aside * 2.), px(1.)));
    }
}
