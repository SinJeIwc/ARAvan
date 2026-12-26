//! Shapes that are not on the easel yet.

use super::reach;
use crate::scene::easel::Pen;
use crate::scene::outline::{Spot, Step, fine, steps};

pub struct Shape {
    pub colour: u32,
    /// How wide the line is. Without it the shape is filled.
    pub line: Option<f32>,
    steps: Vec<Step>,
}

impl Shape {
    pub fn trace(&self, pen: &mut Pen, at: impl Fn(Spot) -> Spot) {
        for step in &self.steps {
            step.map(&at).draw(pen);
        }
    }

    /// Spots all along the outline.
    #[cfg(test)]
    pub fn spots(&self) -> Vec<Spot> {
        let spots = fine(self.steps.iter().copied());
        spots.map(|step| step.end()).collect()
    }
}

#[derive(Default)]
pub struct Sketch {
    pub shapes: Vec<Shape>,
}

/// Every method takes where a spot of the outline goes.
impl Sketch {
    fn add(&mut self, colour: u32, line: Option<f32>, steps: impl Iterator<Item = Step>) {
        self.shapes.push(Shape {
            colour,
            line,
            steps: steps.collect(),
        });
    }

    pub fn fill(&mut self, colour: u32, outline: &str, at: impl Fn(Spot) -> Spot) {
        self.add(colour, None, steps(outline).map(|step| step.map(&at)));
    }

    /// Only as much of it as lies on the square. What is drawn with cannot cut
    /// along a curve.
    pub fn cut(&mut self, colour: u32, outline: &str, at: impl Fn(Spot) -> Spot) {
        let inside = |spot| {
            let [x, y] = at(spot);
            let far = reach(x);
            [x.clamp(0., 512.), y.clamp(256. - far, 256. + far)]
        };
        let steps = fine(steps(outline)).map(|step| step.map(inside));
        self.add(colour, None, steps);
    }

    pub fn line(&mut self, width: f32, colour: u32, outline: &str, at: impl Fn(Spot) -> Spot) {
        self.add(
            colour,
            Some(width),
            steps(outline).map(|step| step.map(&at)),
        );
    }

    /// Both of these are as if painted with a finger on a stone.
    pub fn rough_fill(&mut self, colour: u32, outline: &str, at: impl Fn(Spot) -> Spot) {
        let steps = fine(steps(outline)).map(|step| step.map(|spot| at(shaken(spot))));
        self.add(colour, None, steps);
    }

    pub fn rough_line(
        &mut self,
        width: f32,
        colour: u32,
        outline: &str,
        at: impl Fn(Spot) -> Spot,
    ) {
        let steps = fine(steps(outline)).map(|step| step.map(|spot| at(shaken(spot))));
        self.add(colour, Some(width), steps);
    }

    pub fn oval(
        &mut self,
        colour: u32,
        [x, y]: Spot,
        [across, down]: Spot,
        at: impl Fn(Spot) -> Spot,
    ) {
        // So far the handles of a curve are from its ends for a quarter of a
        // circle.
        let (a, d) = (0.5523 * across, 0.5523 * down);
        let (left, right, top, bottom) = (x - across, x + across, y - down, y + down);
        let steps = [
            Step::Start([x, top]),
            Step::Cubic([x + a, top], [right, y - d], [right, y]),
            Step::Cubic([right, y + d], [x + a, bottom], [x, bottom]),
            Step::Cubic([x - a, bottom], [left, y + d], [left, y]),
            Step::Cubic([left, y - d], [x - a, top], [x, top]),
        ];
        self.add(colour, None, steps.into_iter().map(|step| step.map(&at)));
    }
}

fn shaken([x, y]: Spot) -> Spot {
    let wave = |a: f32, b: f32| (x * a + y * b).sin();
    [
        x + 3.4 * wave(0.031, 0.052) + 2.1 * wave(-0.083, 0.071),
        y + 3.4 * wave(0.047, -0.029) + 2.1 * wave(0.069, 0.088),
    ]
}
