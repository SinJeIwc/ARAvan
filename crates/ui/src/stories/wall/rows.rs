//! Photos side by side, a row under a row. Every row takes the whole width, and
//! only the last one stays as long as it is: three photos over a large screen
//! would become stripes.

use std::ops::Range;

/// Between the photos, in points.
pub const GAP: f32 = 6.;

#[derive(Clone, PartialEq, Debug)]
pub struct Row {
    pub shots: Range<usize>,
    pub height: f32,
}

impl Row {
    fn natural(&self, shapes: &[f32]) -> f32 {
        shapes[self.shots.clone()].iter().sum()
    }

    /// Of all photos in it and what is between them.
    #[cfg(test)]
    fn width(&self, shapes: &[f32]) -> f32 {
        self.natural(shapes) * self.height + gaps(self.shots.len())
    }
}

fn gaps(shots: usize) -> f32 {
    GAP * shots.saturating_sub(1) as f32
}

/// `shapes` are widths in heights, and `height` is how high the rows would like
/// to be.
pub fn rows(shapes: &[f32], width: f32, height: f32) -> Vec<Row> {
    // How high these have to be to take the whole width.
    let filled = |shots: Range<usize>| {
        let free = width - gaps(shots.len());
        let row = Row { shots, height };
        free.max(1.) / row.natural(shapes)
    };
    let off = |high: f32| (high / height).max(height / high);
    let (mut rows, mut from) = (vec![], 0);
    while from < shapes.len() {
        let mut to = from + 1;
        while to < shapes.len() && filled(from..to) > height {
            to += 1;
        }
        let mut high = filled(from..to);
        // Without the last one it may be closer to what it wants to be.
        if to - from > 1 {
            let short = filled(from..to - 1);
            if off(short) < off(high) {
                (to, high) = (to - 1, short);
            }
        }
        if to == shapes.len() {
            high = high.min(height);
        }
        rows.push(Row {
            shots: from..to,
            height: high,
        });
        from = to;
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    const HIGH: f32 = 180.;
    /// As phones and cameras take them, and a couple of strange ones.
    const SHAPES: [f32; 9] = [1.33, 0.56, 1.5, 1.33, 0.75, 1.78, 1., 2.4, 0.56];

    fn many(count: usize) -> Vec<f32> {
        let shapes = SHAPES.iter().cycle();
        shapes.take(count).copied().collect()
    }

    #[test]
    fn rows_fill_the_width() {
        for width in [280., 700., 1100., 2400.] {
            for count in [1, 2, 7, 85] {
                let shapes = many(count);
                let rows = rows(&shapes, width, HIGH);
                let order: Vec<_> = rows.iter().flat_map(|row| row.shots.clone()).collect();
                assert_eq!(order, (0..count).collect::<Vec<_>>(), "{width}, {count}");
                for row in &rows {
                    let taken = row.width(&shapes);
                    assert!(taken < width + 0.5, "{width}, {count}: {taken}");
                }
                for row in &rows[..rows.len() - 1] {
                    let taken = row.width(&shapes);
                    assert!((taken - width).abs() < 0.5, "{width}, {count}: {taken}");
                    let grown = row.height / HIGH;
                    assert!((0.5..1.6).contains(&grown), "{width}, {count}: {grown}");
                }
            }
        }
    }

    #[test]
    fn last_row_keeps_its_size() {
        let shapes = many(3);
        let all = rows(&shapes, 2000., HIGH);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].height, HIGH);
        assert!(all[0].width(&shapes) < 1000.);
        // Unless it would not fit.
        let wide = rows(&[2.4], 300., HIGH);
        assert!((wide[0].height - 125.).abs() < 0.1);
        assert!(rows(&[], 300., HIGH).is_empty());
    }
}
