//! Everything that lives by itself around faces and in names is painted by one
//! layer over the window. GPUI draws a view together with all those it lies in,
//! so a frame that is a view of its own would draw the whole talk thirty times
//! a second. The screens only leave marks here: where a face is and what is
//! around it.

use std::cell::{Cell, RefCell, RefMut};
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, ContentMask, Div, Hsla, Pixels, Point, SharedString, StyledText, TextAlign,
    TextStyle, Window, canvas, div, point, px, size, transparent_black,
};

use super::name::{self, Shades};
use super::{Arena, Frame, Guise, Plays, frames};
use crate::look::Ground;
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
    rests: Rc<[Cell<bool>; LAYERS]>,
    plays: Rc<RefCell<Plays>>,
    #[cfg(test)]
    pub(crate) painted: Rc<Cell<usize>>,
}

struct Mark {
    what: What,
    /// Nothing is painted beside it.
    seen: Bounds<Pixels>,
    opacity: f32,
}

enum What {
    Frame {
        frame: Frame,
        colours: [Hsla; 2],
        face: Bounds<Pixels>,
    },
    /// Over it the light runs.
    Name {
        name: SharedString,
        shades: Box<Shades>,
        style: TextStyle,
        place: Point<Pixels>,
        height: Pixels,
    },
}

impl Finery {
    /// This view is being drawn anew. While something lies over all of it,
    /// nothing in it lives.
    pub fn begin(&self, layer: Layer, lives: bool) {
        self.marks.borrow_mut()[layer as usize].clear();
        self.rests[layer as usize].set(!lives);
        self.plays.borrow_mut().begin(layer);
    }

    pub fn plays(&self) -> RefMut<'_, Plays> {
        self.plays.borrow_mut()
    }

    /// To be in the place where somebody may be greeted.
    pub fn arena(&self, layer: Layer, arena: Arena, round: Pixels) -> impl IntoElement + use<> {
        let finery = self.clone();
        let remember = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            if bounds.intersects(&window.content_mask().bounds) {
                finery.plays().place(layer, arena, bounds, round);
            }
        };
        canvas(|_, _, _| (), remember).absolute().inset_0()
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
        let hide = move |bounds, (), _: &mut Window, _: &mut App| {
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
        let mark = move |face: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            let reach = face.size.width * (frames::REACH - 1.) / 2.;
            let what = What::Frame {
                frame,
                colours,
                face,
            };
            let seen = face.dilate(reach).intersect(&window.content_mask().bounds);
            finery.mark(
                layer,
                Mark {
                    what,
                    seen,
                    opacity,
                },
            );
        };
        let mark = (frame != Frame::None).then(|| canvas(|_, _, _| (), mark).absolute().inset_0());
        let place = div().relative().flex_none();
        place.child(face.into_any_element()).children(mark)
    }

    /// A name in the colours of its owner.
    pub fn nick(
        &self,
        name: SharedString,
        guise: &Guise,
        (layer, on): (Layer, Ground),
        opacity: f32,
        cx: &App,
    ) -> Div {
        let shades = name::shades(guise.colours, on, cx);
        if !guise.shines(&name, cx) || self.rests[layer as usize].get() {
            return div().child(name::nick(name, &shades));
        }
        let words = StyledText::new(name);
        let (layout, finery) = (words.layout().clone(), self.clone());
        let mark = move |_, (), window: &mut Window, _: &mut App| {
            let bounds = layout.bounds();
            let what = What::Name {
                // The end of a long one may be cut off.
                name: layout.text().into(),
                shades: Box::new(shades),
                style: window.text_style(),
                place: bounds.origin,
                height: layout.line_height(),
            };
            let seen = bounds.intersect(&window.content_mask().bounds);
            finery.mark(
                layer,
                Mark {
                    what,
                    seen,
                    opacity,
                },
            );
        };
        div()
            .relative()
            // It only holds the place, or every letter would be there twice.
            .text_color(transparent_black())
            .child(words)
            .child(canvas(|_, _, _| (), mark).absolute().inset_0())
    }

    /// The layer itself. `time` is that of the landscape: when it stands, all
    /// this stands too.
    pub fn over(&self, layers: Vec<Layer>, time: f64) -> impl IntoElement + use<> {
        let finery = self.clone();
        let paint = move |_, (), window: &mut Window, cx: &mut App| {
            #[cfg(test)]
            finery.painted.set(finery.painted.get() + 1);
            let marks = finery.marks.borrow();
            for mark in layers.iter().flat_map(|layer| &marks[*layer as usize]) {
                let mask = Some(ContentMask { bounds: mark.seen });
                window.with_content_mask(mask, |window| mark.paint(time, window, cx));
            }
            finery.plays().paint(&layers, window, cx);
        };
        canvas(|_, _, _| (), paint).absolute().inset_0()
    }

    /// The frames of this view.
    #[cfg(test)]
    pub(crate) fn frames(&self, layer: Layer) -> Vec<Frame> {
        let marks = &self.marks.borrow()[layer as usize];
        let frames = marks.iter().filter_map(|mark| match &mark.what {
            What::Frame { frame, .. } => Some(*frame),
            What::Name { .. } => None,
        });
        frames.collect()
    }

    /// The names of this view over which the light runs.
    #[cfg(test)]
    pub(crate) fn names(&self, layer: Layer) -> Vec<SharedString> {
        let marks = &self.marks.borrow()[layer as usize];
        let names = marks.iter().filter_map(|mark| match &mark.what {
            What::Name { name, .. } => Some(name.clone()),
            What::Frame { .. } => None,
        });
        names.collect()
    }
}

impl Mark {
    fn paint(&self, time: f64, window: &mut Window, cx: &mut App) {
        match &self.what {
            What::Frame {
                frame,
                colours,
                face,
            } => {
                if let Some(easel) = Easel::new(*face, window) {
                    frames::paint(*frame, *colours, time, &mut easel.faint(self.opacity));
                }
            }
            What::Name {
                name,
                shades,
                style,
                place,
                height,
            } => {
                let count = name.chars().count();
                let runs = name.chars().enumerate().map(|(at, letter)| {
                    let mut run = style.to_run(letter.len_utf8());
                    run.color = name::shining(shades, at, count, time).opacity(self.opacity);
                    run
                });
                let runs: Vec<_> = runs.collect();
                let size = style.font_size.to_pixels(window.rem_size());
                let system = window.text_system().clone();
                let line = system.shape_line(name.clone(), size, &runs, None);
                // If a name cannot be drawn, the others still can.
                let _ = line.paint(*place, *height, TextAlign::Left, None, window, cx);
            }
        }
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
    use crate::guise::{Entrance, entrance};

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
            let plays = canvas(
                |_, _, _| (),
                |bounds, (), window, _| {
                    let colours = [rgb(0x6f9bff).into(), rgb(0x8fe0ff).into()];
                    for entrance in Entrance::ALL {
                        for time in [0., 0.1, 0.5, 1., 2., 5.] {
                            let place = (bounds, px(14.));
                            entrance::paint(entrance, colours, 5, time, place, window);
                        }
                    }
                },
            );
            div()
                .flex()
                .flex_wrap()
                .size_full()
                .children(faces)
                .child(over)
                .child(plays.absolute().size(px(200.)))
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
