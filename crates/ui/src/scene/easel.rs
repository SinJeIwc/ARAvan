//! What everything on the landscape is painted with. All measures are in
//! heights of the window, so that the picture is the same in any of them.

use std::sync::Arc;

use gpui_kit::{
    Bounds, BoxShadow, Corners, FillOptions, FillRule, Hsla, LineCap, LineJoin, PathBuilder,
    PathStyle, Pixels, Point, RenderImage, Rgba, StrokeOptions, Window, fill, linear_color_stop,
    linear_gradient, point, px, size,
};

pub(crate) struct Easel<'a> {
    window: &'a mut Window,
    bounds: Bounds<Pixels>,
    /// In pixels, all the others are in heights.
    height: f32,
    pub width: f32,
    opacity: f32,
}

/// Draws the outline of one shape or of several.
pub(crate) struct Pen {
    path: PathBuilder,
    origin: Point<Pixels>,
    height: f32,
}

impl Pen {
    fn at(&self, x: f32, y: f32) -> Point<Pixels> {
        self.origin + point(px(x * self.height), px(y * self.height))
    }

    pub fn start(&mut self, x: f32, y: f32) {
        self.path.move_to(self.at(x, y));
    }

    pub fn line(&mut self, x: f32, y: f32) {
        self.path.line_to(self.at(x, y));
    }

    /// Bends towards the first point and ends in the second one.
    pub fn curve(&mut self, by: [f32; 2], to: [f32; 2]) {
        let (by, to) = (self.at(by[0], by[1]), self.at(to[0], to[1]));
        self.path.curve_to(to, by);
    }

    pub fn cubic(&mut self, a: [f32; 2], b: [f32; 2], to: [f32; 2]) {
        let (a, b) = (self.at(a[0], a[1]), self.at(b[0], b[1]));
        self.path.cubic_bezier_to(self.at(to[0], to[1]), a, b);
    }
}

impl<'a> Easel<'a> {
    pub fn new(bounds: Bounds<Pixels>, window: &'a mut Window) -> Option<Easel<'a>> {
        let height = f32::from(bounds.size.height);
        (height >= 1.).then(|| Easel {
            window,
            bounds,
            height,
            width: f32::from(bounds.size.width) / height,
            opacity: 1.,
        })
    }

    /// Shapes, dots and bars will be seen only so much.
    pub fn faint(mut self, opacity: f32) -> Easel<'a> {
        self.opacity = opacity;
        self
    }

    /// So many pixels in heights.
    pub fn pixels(&self, pixels: f32) -> f32 {
        pixels / self.height
    }

    fn pen(&self, path: PathBuilder) -> Pen {
        Pen {
            path,
            origin: self.bounds.origin,
            height: self.height,
        }
    }

    pub fn shape(&mut self, colour: Hsla, draw: impl FnOnce(&mut Pen)) {
        // Shapes that lie over each other should not make holes.
        let style = PathStyle::Fill(FillOptions {
            fill_rule: FillRule::NonZero,
        });
        self.finish(PathBuilder::fill().with_style(style), colour, draw);
    }

    pub fn stroke(&mut self, width: f32, colour: Hsla, draw: impl FnOnce(&mut Pen)) {
        let style = PathStyle::Stroke(StrokeOptions {
            line_width: width * self.height,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        });
        self.finish(PathBuilder::fill().with_style(style), colour, draw);
    }

    fn finish(&mut self, path: PathBuilder, colour: Hsla, draw: impl FnOnce(&mut Pen)) {
        let colour = colour.opacity(self.opacity);
        if colour.a < 0.01 {
            return;
        }
        let mut pen = self.pen(path);
        draw(&mut pen);
        // An empty path cannot be built, and there is nothing to see.
        if let Ok(path) = pen.path.build() {
            self.window.paint_path(path, colour);
        }
    }

    fn at(&self, x: f32, y: f32) -> Point<Pixels> {
        self.bounds.origin + point(px(x * self.height), px(y * self.height))
    }

    fn square(&self, x: f32, y: f32, radius: f32) -> Bounds<Pixels> {
        let across = px(2. * radius * self.height);
        Bounds::centered_at(self.at(x, y), size(across, across))
    }

    pub fn dot(&mut self, x: f32, y: f32, radius: f32, colour: Hsla) {
        let colour = colour.opacity(self.opacity);
        if colour.a < 0.01 {
            return;
        }
        let place = self.square(x, y, radius);
        let radii = Corners::all(px(radius * self.height));
        self.window
            .paint_quad(fill(place, colour).corner_radii(radii));
    }

    /// Light around a round thing of that radius.
    pub fn glow(&mut self, x: f32, y: f32, radius: f32, rays: &[(f32, Hsla)]) {
        let shadows: Vec<_> = rays
            .iter()
            .map(|(far, colour)| BoxShadow {
                color: *colour,
                offset: point(px(0.), px(0.)),
                blur_radius: px(far * radius * self.height),
                spread_radius: px(0.35 * far * radius * self.height),
                inset: false,
            })
            .collect();
        let round = Corners::all(px(radius * self.height));
        let place = self.square(x, y, radius);
        self.window.paint_drop_shadows(place, round, &shadows);
    }

    pub fn bar(&mut self, x: f32, y: f32, width: f32, height: f32, colour: Hsla) {
        self.slab([x, y], [width, height], 0., colour);
    }

    /// A bar with round corners.
    pub fn slab(&mut self, [x, y]: [f32; 2], [w, h]: [f32; 2], round: f32, colour: Hsla) {
        let place = Bounds::from_corners(self.at(x, y), self.at(x + w, y + h));
        let round = Corners::all(px(round * self.height));
        let colour = colour.opacity(self.opacity);
        self.window
            .paint_quad(fill(place, colour).corner_radii(round));
    }

    /// Patches that touch do not overlap, or the seam would be seen through
    /// them.
    pub fn patch(&mut self, across: [f32; 2], down: [f32; 2], from: Hsla, to: Hsla) {
        self.sloped(180., across, down, [from, to]);
    }

    /// The same, but the colour changes from left to right.
    pub fn strip(&mut self, across: [f32; 2], down: [f32; 2], from: Hsla, to: Hsla) {
        self.sloped(90., across, down, [from, to]);
    }

    fn sloped(&mut self, angle: f32, across: [f32; 2], down: [f32; 2], [from, to]: [Hsla; 2]) {
        if from.a < 0.004 && to.a < 0.004 {
            return;
        }
        let scale = self.window.scale_factor();
        let snap = |place: Pixels| px((f32::from(place) * scale).round() / scale);
        let corner = |x, y| self.at(x, y).map(snap);
        let place = Bounds::from_corners(corner(across[0], down[0]), corner(across[1], down[1]));
        let paint = linear_gradient(
            angle,
            linear_color_stop(from, 0.),
            linear_color_stop(to, 1.),
        );
        self.window.paint_quad(fill(place, paint));
    }

    /// Fills everything and keeps its shape, so some of it may not fit.
    pub fn picture(&mut self, picture: &Arc<RenderImage>, wide: f32) {
        let height = self.bounds.size.height.max(self.bounds.size.width / wide);
        let whole = Bounds::centered_at(self.bounds.center(), size(height * wide, height));
        // It only fails when the video card has no room for it.
        let _ = self.window.paint_image(
            self.bounds,
            whole,
            Corners::default(),
            picture.clone(),
            0,
            false,
        );
    }

    /// Over the whole width of the window.
    pub fn band(&mut self, top: f32, bottom: f32, from: Hsla, to: Hsla) {
        // Without the extra pixel a line shows between two bands.
        let end = self.at(self.width, bottom) + point(px(0.), px(1.));
        let place = Bounds::from_corners(self.at(0., top), end);
        let paint = linear_gradient(180., linear_color_stop(from, 0.), linear_color_stop(to, 1.));
        self.window.paint_quad(fill(place, paint));
    }
}

/// So much of the second colour in the first one.
pub(crate) fn blend(colour: Hsla, with: impl Into<Hsla>, part: f32) -> Hsla {
    let (a, b): (Rgba, Rgba) = (colour.into(), with.into().into());
    let mix = |a: f32, b: f32| a + (b - a) * part;
    Rgba {
        r: mix(a.r, b.r),
        g: mix(a.g, b.g),
        b: mix(a.b, b.b),
        a: mix(a.a, b.a),
    }
    .into()
}
