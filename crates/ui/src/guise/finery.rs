//! Everything that lives by itself around faces and in names is painted by one
//! layer over the window. GPUI draws a view together with all those it lies in,
//! so a frame that is a view of its own would draw the whole talk thirty times
//! a second. The screens only leave marks here: where a face is and what is
//! around it.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{Bounds, ContentMask, Div, Hsla, Pixels, Window, canvas, div, point, px, size};

use super::{Frame, frames};
use crate::scene::Easel;

/// A view that is drawn on its own. Its marks stay while it is not.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layer {
    Group,
    Panel,
    Room,
}

const LAYERS: usize = 3;

#[derive(Clone, Default)]
pub struct Finery {
    marks: Rc<RefCell<[Vec<Mark>; LAYERS]>>,
    #[cfg(test)]
    pub(crate) painted: Rc<std::cell::Cell<usize>>,
}

#[derive(Clone)]
struct Mark {
    frame: Frame,
    colours: [Hsla; 2],
    face: Bounds<Pixels>,
    /// Nothing is painted beside it.
    seen: Bounds<Pixels>,
    opacity: f32,
}

impl Finery {
    /// This view is being drawn anew.
    pub fn begin(&self, layer: Layer) {
        self.marks.borrow_mut()[layer as usize].clear();
    }

    fn mark(&self, layer: Layer, mark: Mark) {
        if !mark.seen.is_empty() && mark.opacity > 0. {
            self.marks.borrow_mut()[layer as usize].push(mark);
        }
    }

    /// Whatever this view has drawn before is not seen there any more.
    fn hide(&self, layer: Layer, under: Bounds<Pixels>) {
        let marks = &mut self.marks.borrow_mut()[layer as usize];
        for mark in marks.iter_mut() {
            mark.seen = beside(mark.seen, under);
        }
        marks.retain(|mark| !mark.seen.is_empty());
    }

    /// To be the first in everything that lies over faces of the same view.
    pub fn cover(&self, layer: Layer) -> impl IntoElement + use<> {
        let finery = self.clone();
        let hide = move |bounds, (), _: &mut Window, _: &mut gpui_kit::App| {
            finery.hide(layer, bounds);
        };
        canvas(|_, _, _| (), hide).absolute().inset_0()
    }

    /// Puts a frame around a face that fills its place.
    pub fn framed(
        &self,
        face: impl IntoElement,
        (frame, colours): (Frame, [Hsla; 2]),
        layer: Layer,
        opacity: f32,
    ) -> Div {
        let finery = self.clone();
        let mark = move |face: Bounds<Pixels>, (), window: &mut Window, _: &mut gpui_kit::App| {
            let reach = face.size.width * (frames::REACH - 1.) / 2.;
            let seen = face.dilate(reach).intersect(&window.content_mask().bounds);
            finery.mark(
                layer,
                Mark {
                    frame,
                    colours,
                    face,
                    seen,
                    opacity,
                },
            );
        };
        let mark = (frame != Frame::None).then(|| canvas(|_, _, _| (), mark).absolute().inset_0());
        let place = div().relative().flex_none();
        place.child(face.into_any_element()).children(mark)
    }

    /// The layer itself. `time` is that of the landscape: when it stands, all
    /// this stands too.
    pub fn over(&self, layers: Vec<Layer>, time: f64) -> impl IntoElement + use<> {
        let finery = self.clone();
        let paint = move |_, (), window: &mut Window, _: &mut gpui_kit::App| {
            #[cfg(test)]
            finery.painted.set(finery.painted.get() + 1);
            let marks = finery.marks.borrow();
            for mark in layers.iter().flat_map(|layer| &marks[*layer as usize]) {
                let mask = Some(ContentMask { bounds: mark.seen });
                window.with_content_mask(mask, |window| {
                    if let Some(easel) = Easel::new(mark.face, window) {
                        let mut easel = easel.faint(mark.opacity);
                        frames::paint(mark.frame, mark.colours, time, &mut easel);
                    }
                });
            }
        };
        canvas(|_, _, _| (), paint).absolute().inset_0()
    }

    /// The frames of this view and where they are seen.
    #[cfg(test)]
    pub(crate) fn frames(&self, layer: Layer) -> Vec<(Frame, Bounds<Pixels>)> {
        let marks = &self.marks.borrow()[layer as usize];
        marks.iter().map(|mark| (mark.frame, mark.seen)).collect()
    }
}

/// The largest part of it that is not under the other one.
fn beside(seen: Bounds<Pixels>, under: Bounds<Pixels>) -> Bounds<Pixels> {
    if !seen.intersects(&under) {
        return seen;
    }
    let (from, to) = (seen.origin, seen.bottom_right());
    let parts = [
        (from, point(under.left(), to.y)),
        (point(under.right(), from.y), to),
        (from, point(to.x, under.top())),
        (point(from.x, under.bottom()), to),
    ];
    let parts = parts.map(|(from, to)| {
        let whole = size((to.x - from.x).max(px(0.)), (to.y - from.y).max(px(0.)));
        Bounds::new(from, whole)
    });
    let area = |part: &Bounds<Pixels>| f32::from(part.size.width) * f32::from(part.size.height);
    let largest = parts.into_iter().max_by(|a, b| area(a).total_cmp(&area(b)));
    largest.expect("four of them")
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Context, Render, TestAppContext, rgb};

    use super::*;

    fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    #[test]
    fn only_what_is_not_covered_is_seen() {
        let face = bounds(10., 10., 40., 40.);
        for (under, left) in [
            (bounds(60., 0., 100., 100.), face),
            (bounds(40., 0., 100., 100.), bounds(10., 10., 30., 40.)),
            (bounds(0., 0., 30., 100.), bounds(30., 10., 20., 40.)),
            (bounds(0., 45., 100., 100.), bounds(10., 10., 40., 35.)),
            (bounds(20., 0., 10., 20.), bounds(10., 20., 40., 30.)),
        ] {
            assert_eq!(beside(face, under), left);
        }
        assert!(beside(face, bounds(0., 0., 100., 100.)).is_empty());
    }

    struct Wall {
        time: f64,
    }

    impl Render for Wall {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let finery = Finery::default();
            let ways = [
                [rgb(0xff7aa8), rgb(0x8fe0ff)],
                [rgb(0), rgb(0)],
                [rgb(0xffffff), rgb(0x808080)],
            ];
            let ways = ways.map(|way| way.map(Hsla::from)).into_iter();
            let faces = ways.flat_map(|colours| {
                let sizes = [1., 24., 40., 64., 96.];
                let faces = sizes.into_iter().flat_map(|points| {
                    let all = Frame::ALL.into_iter();
                    all.map(move |frame| (points, (frame, colours)))
                });
                faces.collect::<Vec<_>>()
            });
            let faces = faces.map(|(points, frame)| {
                let face = finery.framed(div().size_full(), frame, Layer::Group, 0.7);
                face.size(px(points))
            });
            let faces: Vec<_> = faces.collect();
            let over = finery.over(vec![Layer::Group], self.time);
            div()
                .flex()
                .flex_wrap()
                .size_full()
                .children(faces)
                .child(over)
        }
    }

    /// Nothing is painted in a test, but every shape is made.
    #[gpui_kit::test]
    fn every_frame_can_be_painted(cx: &mut TestAppContext) {
        cx.update(crate::look::init);
        for time in [0., 0.7, 1e6, 1e9] {
            cx.open_window(size(px(2000.), px(2000.)), |_, _| Wall { time });
            cx.run_until_parked();
        }
    }
}
