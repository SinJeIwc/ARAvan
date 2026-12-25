//! Makes a picture smaller. The library can do this too, but it needs longer
//! than a sixtieth of a second for a large one.

/// One plane into another, no larger one. A sample has `N` bytes. Every new
/// one is the average of what was in its place.
pub fn shrink<const N: usize>(
    from: &[u8],
    (width, height): (usize, usize),
    to: &mut [u8],
    (new_width, new_height): (usize, usize),
) {
    let (rows, columns) = (
        Shares::new(height, new_height),
        Shares::new(width, new_width),
    );
    let stride = width * N;
    let mut sums = vec![0u16; stride];
    let mut row = vec![0u8; stride];
    let across = match columns.count {
        1 => across::<N, 1>,
        2 => across::<N, 2>,
        3 => across::<N, 3>,
        4 => across::<N, 4>,
        5 => across::<N, 5>,
        _ => across_many::<N>,
    };
    for (y, to) in to.chunks_exact_mut(new_width * N).enumerate() {
        sums.fill(0);
        let old = from[rows.first[y] * stride..].chunks_exact(stride);
        for (old, weight) in old.zip(rows.weights(y)) {
            for (sum, byte) in sums.iter_mut().zip(old) {
                *sum += u16::from(*byte) * weight;
            }
        }
        for (byte, sum) in row.iter_mut().zip(&sums) {
            *byte = ((sum + HALF) >> 8) as u8;
        }
        across(&row, &columns, to);
    }
}

const HALF: u16 = 128;

/// Which old samples are in the place of each new one, and how much of it
/// they take.
struct Shares {
    first: Vec<usize>,
    /// So many for each.
    count: usize,
    /// Those of one new sample make 256.
    weights: Vec<u16>,
}

impl Shares {
    fn new(old: usize, new: usize) -> Shares {
        let count = (old.div_ceil(new) + 1).min(old);
        let (mut firsts, mut weights) = (vec![], vec![]);
        for n in 0..new {
            let (start, end) = (n * old, (n + 1) * old);
            let first = (start / new).min(old - count);
            // How much of the place is taken up to the end of an old sample.
            let taken = |sample: usize| {
                let taken = (sample * new).clamp(start, end) - start;
                (taken * 256 + old / 2) / old
            };
            firsts.push(first);
            let samples = first..first + count;
            weights.extend(samples.map(|sample| (taken(sample + 1) - taken(sample)) as u16));
        }
        Shares {
            first: firsts,
            count,
            weights,
        }
    }

    fn weights(&self, n: usize) -> &[u16] {
        &self.weights[n * self.count..][..self.count]
    }
}

/// The number of shares is known to the compiler, which makes it fast.
fn across<const N: usize, const SHARES: usize>(row: &[u8], shares: &Shares, to: &mut [u8]) {
    let weights = shares.weights.as_chunks::<SHARES>().0;
    let to = to.as_chunks_mut::<N>().0.iter_mut();
    for ((to, first), weights) in to.zip(&shares.first).zip(weights) {
        let old = &row[first * N..][..SHARES * N];
        for (byte, to) in to.iter_mut().enumerate() {
            let mut sum = u32::from(HALF);
            for (n, weight) in weights.iter().enumerate() {
                sum += u32::from(old[n * N + byte]) * u32::from(*weight);
            }
            *to = (sum >> 8) as u8;
        }
    }
}

fn across_many<const N: usize>(row: &[u8], shares: &Shares, to: &mut [u8]) {
    for (n, to) in to.as_chunks_mut::<N>().0.iter_mut().enumerate() {
        let old = row[shares.first[n] * N..].as_chunks::<N>().0;
        for (byte, to) in to.iter_mut().enumerate() {
            let sum = old.iter().zip(shares.weights(n));
            let sum = sum.map(|(old, weight)| u32::from(old[byte]) * u32::from(*weight));
            *to = ((sum.sum::<u32>() + u32::from(HALF)) >> 8) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same, slowly and without rounding on the way.
    fn average<const N: usize>(
        from: &[u8],
        (w, h): (usize, usize),
        (nw, nh): (usize, usize),
    ) -> Vec<f64> {
        let part = |old: usize, new: usize, old_all: usize, new_all: usize| {
            let start = (old * new_all).max(new * old_all);
            let end = ((old + 1) * new_all).min((new + 1) * old_all);
            end.saturating_sub(start) as f64 / old_all as f64
        };
        let mut all = vec![];
        for y in 0..nh {
            for x in 0..nw {
                for byte in 0..N {
                    let mut sum = 0.0;
                    for old_y in 0..h {
                        for old_x in 0..w {
                            let share = part(old_y, y, h, nh) * part(old_x, x, w, nw);
                            sum += share * f64::from(from[(old_y * w + old_x) * N + byte]);
                        }
                    }
                    all.push(sum);
                }
            }
        }
        all
    }

    fn noise(len: usize) -> Vec<u8> {
        let mut dice = 7u32;
        let mut roll = || {
            dice = dice.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (dice >> 16) as u8
        };
        (0..len).map(|_| roll()).collect()
    }

    fn check<const N: usize>(size: (usize, usize), new: (usize, usize)) {
        let from = noise(size.0 * size.1 * N);
        let mut to = vec![0; new.0 * new.1 * N];
        shrink::<N>(&from, size, &mut to, new);
        let right = average::<N>(&from, size, new);
        for (n, (to, right)) in to.iter().zip(right).enumerate() {
            let error = (f64::from(*to) - right).abs();
            assert!(error < 2.5, "{size:?} to {new:?}, {n}: {to}, not {right}");
        }
    }

    #[test]
    fn every_sample_is_the_average_of_its_place() {
        for (size, new) in [
            ((64, 36), (64, 36)),
            ((64, 36), (48, 27)),
            ((64, 36), (32, 18)),
            ((64, 36), (24, 13)),
            ((64, 36), (16, 9)),
            ((61, 35), (60, 34)),
            ((100, 40), (33, 40)),
            ((40, 100), (40, 7)),
            ((16, 16), (1, 1)),
        ] {
            check::<1>(size, new);
            check::<2>(size, new);
        }
    }

    #[test]
    fn flat_colour_stays_as_it_is() {
        for light in [0, 1, 16, 127, 235, 255] {
            let mut to = vec![7; 47 * 31];
            shrink::<1>(&vec![light; 101 * 53], (101, 53), &mut to, (47, 31));
            assert!(to.iter().all(|byte| *byte == light));
        }
    }
}
