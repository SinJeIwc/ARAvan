//! How several pictures share one frame.

use gpui_kit::{Bounds, point, size};

/// Between two pictures, in points.
pub const GAP: f32 = 4.;

/// Width in heights. Whatever is longer or wider is cut.
const SHAPES: [f32; 2] = [0.6, 2.4];
/// The best height of a row, in widths of the frame, and no row should be much
/// lower than that many points.
const ROW: (f32, f32) = (0.36, 110.);

/// Where each of the pictures goes, in points from the corner, and how high all
/// of them are together. The sender names the sizes, and they may be anything.
pub fn mosaic(shapes: &[Option<(u32, u32)>], width: f32, tallest: f32) -> (Vec<Bounds<f32>>, f32) {
    let [tall, wide] = SHAPES;
    let shapes = shapes.iter().map(|sides| match sides {
        Some((width, height)) if *width > 0 && *height > 0 => {
            (*width as f32 / *height as f32).clamp(tall, wide)
        }
        _ => 1.,
    });
    let shapes: Vec<f32> = shapes.collect();
    let rows = rows(&shapes, width);
    let gaps = GAP * rows.len().saturating_sub(1) as f32;
    let heights: f32 = rows.iter().map(|row| height(row, width)).sum();
    let lower = ((tallest - gaps) / heights).clamp(0., 1.);
    let (mut places, mut top) = (vec![], 0.);
    for row in rows {
        let whole = height(row, width);
        let mut left = 0.;
        for shape in row {
            let size = size(whole * shape, whole * lower);
            places.push(Bounds::new(point(left, top), size));
            left += size.width + GAP;
        }
        top += whole * lower + GAP;
    }
    (places, (top - GAP).max(0.))
}

/// Of a row that takes the whole width.
fn height(shapes: &[f32], width: f32) -> f32 {
    let gaps = GAP * (shapes.len() - 1) as f32;
    (width - gaps).max(0.) / shapes.iter().sum::<f32>()
}

/// The order stays, and the rows are as close to the best height as they can.
fn rows(shapes: &[f32], width: f32) -> Vec<&[f32]> {
    let good = (ROW.0 * width).max(ROW.1);
    // For the first so many pictures: how bad it is, and where the last row
    // begins.
    let mut best = vec![(0., 0)];
    for end in 1..=shapes.len() {
        let ways = (0..end).map(|start| {
            let off = (height(&shapes[start..end], width) / good).ln();
            (best[start].0 + off * off, start)
        });
        let way = ways.min_by(|a, b| a.0.total_cmp(&b.0));
        best.push(way.unwrap_or_default());
    }
    let (mut rows, mut end) = (vec![], shapes.len());
    while end > 0 {
        let start = best[end].1;
        rows.push(&shapes[start..end]);
        end = start;
    }
    rows.reverse();
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: f32 = 460.;
    const TALLEST: f32 = 560.;

    /// Every point belongs to one picture or lies in a gap.
    fn check(shapes: &[Option<(u32, u32)>], width: f32) -> (Vec<Bounds<f32>>, f32) {
        let (places, height) = mosaic(shapes, width, TALLEST);
        assert_eq!(places.len(), shapes.len());
        assert!(
            height > 0. && height <= TALLEST + 0.1,
            "{shapes:?}: {height}"
        );
        for place in &places {
            let (from, size) = (place.origin, place.size);
            assert!(from.x >= 0. && from.y >= 0., "{shapes:?}: {place:?}");
            assert!(from.x + size.width <= width + 0.1, "{shapes:?}: {place:?}");
            assert!(
                from.y + size.height <= height + 0.1,
                "{shapes:?}: {place:?}"
            );
            let least = size.width.min(size.height);
            assert!(least >= 40., "nothing to press, {shapes:?}: {place:?}");
        }
        let holds = |place: &Bounds<f32>, x: f32, y: f32, more: f32| {
            (place.origin.x - more..place.origin.x + place.size.width + more).contains(&x)
                && (place.origin.y - more..place.origin.y + place.size.height + more).contains(&y)
        };
        for (column, row) in (0..60).flat_map(|column| (0..60).map(move |row| (column, row))) {
            let at = |n, whole| (n as f32 + 0.5) * whole / 60.;
            let at = point(at(column, width), at(row, height));
            let over = |more| {
                places
                    .iter()
                    .filter(|it| holds(it, at.x, at.y, more))
                    .count()
            };
            assert!(over(0.) <= 1, "{shapes:?}: two pictures at {at:?}");
            assert!(over(GAP) >= 1, "{shapes:?}: a hole at {at:?}");
        }
        (places, height)
    }

    #[test]
    fn pictures_take_the_whole_width() {
        let sides = [(3000, 2000), (2000, 3000), (1000, 1000), (4000, 1800)];
        for count in 1..=10 {
            for turn in 0..sides.len() {
                let shapes = (0..count).map(|n| Some(sides[(n * (turn + 1) + turn) % 4]));
                for width in [WIDTH, 240.] {
                    check(&shapes.clone().collect::<Vec<_>>(), width);
                }
            }
        }
    }

    #[test]
    fn strange_shapes_fit_into_the_mosaic() {
        let strange = [
            None,
            Some((0, 0)),
            Some((100_000, 1)),
            Some((1, 100_000)),
            Some((u32::MAX, u32::MAX)),
            Some((0, u32::MAX)),
        ];
        for one in strange {
            for count in 1..=10 {
                check(&vec![one; count], WIDTH);
            }
        }
        check(&strange, WIDTH);
        check(&strange, 240.);
        assert_eq!(mosaic(&[], WIDTH, TALLEST).1, 0.);
        // A message cannot have so many, but nobody promises it here.
        let (places, height) = mosaic(&[None; 200], WIDTH, TALLEST);
        assert!(places.len() == 200 && height <= TALLEST + 0.1);
    }

    #[test]
    fn five_photos_lie_in_two_rows() {
        let (places, height) = check(&[Some((3000, 2000)); 5], WIDTH);
        let mut rows: Vec<f32> = places.iter().map(|place| place.origin.y).collect();
        rows.dedup();
        assert_eq!(rows.len(), 2, "{places:?}");
        assert!((200. ..320.).contains(&height), "{height}");
        // None is much smaller than another.
        let widths = places.iter().map(|place| place.size.width);
        assert!(widths.clone().fold(0., f32::max) < 2. * widths.fold(WIDTH, f32::min));
    }
}
