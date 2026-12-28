//! The modified discrete cosine transform of ISO/IEC 14496-3, 4.6.11,
//! through a complex fast Fourier transform a quarter as long as the window.

use std::f64::consts::PI;

/// A complex number.
type Complex = (f64, f64);

fn times(a: Complex, b: Complex) -> Complex {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

/// A transform of windows of twice `size` samples into `size` lines.
#[derive(Debug)]
pub struct Mdct {
    size: usize,
    /// Rotation before and after the Fourier transform.
    twist: Vec<Complex>,
    /// Roots of unity of the Fourier transform.
    roots: Vec<Complex>,
    folded: Vec<f64>,
    work: Vec<Complex>,
}

#[allow(clippy::cast_precision_loss)] // At most 2048.
fn angle(count: usize, turn: usize) -> Complex {
    let angle = -PI * count as f64 / turn as f64;
    (angle.cos(), angle.sin())
}

impl Mdct {
    /// A transform into `size` lines, a power of two.
    pub fn new(size: usize) -> Self {
        debug_assert!(size.is_power_of_two() && size >= 4);
        let half = size / 2;
        Self {
            size,
            twist: (0..half).map(|n| angle(8 * n + 1, 8 * size)).collect(),
            roots: (0..half / 2).map(|n| angle(2 * n, half)).collect(),
            folded: vec![0.0; size],
            work: vec![(0.0, 0.0); half],
        }
    }

    /// The lines of `window`, already multiplied by its window function.
    pub fn forward(&mut self, window: &[f64], lines: &mut [f32]) {
        let (size, half) = (self.size, self.size / 2);
        // The quarters (a, b, c, d) fold into (-c reversed - d, a - b
        // reversed), whose cosine transform of type IV is the result.
        for n in 0..half {
            self.folded[n] = -window[3 * half - 1 - n] - window[3 * half + n];
            self.folded[half + n] = window[n] - window[size - 1 - n];
        }
        let shift = usize::BITS - half.trailing_zeros();
        for n in 0..half {
            let pair = (self.folded[2 * n], self.folded[size - 1 - 2 * n]);
            self.work[n.reverse_bits() >> shift] = times(pair, self.twist[n]);
        }
        self.transform();
        for n in 0..half {
            let (re, im) = times(self.work[n], self.twist[n]);
            // Twice, as the standard scales the transform.
            #[allow(clippy::cast_possible_truncation)]
            {
                lines[2 * n] = (2.0 * re) as f32;
                lines[size - 1 - 2 * n] = (-2.0 * im) as f32;
            }
        }
    }

    /// The Fourier transform of [`Self::work`], in bit-reversed order.
    fn transform(&mut self) {
        let count = self.work.len();
        let mut span = 1;
        while span < count {
            let step = count / (2 * span);
            for block in self.work.chunks_exact_mut(2 * span) {
                let (low, high) = block.split_at_mut(span);
                for (n, (a, b)) in low.iter_mut().zip(high).enumerate() {
                    let turned = times(*b, self.roots[n * step]);
                    *b = (a.0 - turned.0, a.1 - turned.1);
                    *a = (a.0 + turned.0, a.1 + turned.1);
                }
            }
            span *= 2;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    fn it_is_the_sum_the_standard_writes() {
        for (size, step) in [(4, 1), (128, 1), (1024, 37)] {
            let window: Vec<f64> = (0..2 * size)
                .map(|n| ((n * n * 7 + n * 13) % 101) as f64 - 50.0)
                .collect();
            let mut lines = vec![0.0; size];
            Mdct::new(size).forward(&window, &mut lines);
            let first = f64::midpoint(size as f64, 1.0);
            for k in (0..size).step_by(step) {
                let sum: f64 = window
                    .iter()
                    .enumerate()
                    .map(|(n, x)| {
                        x * (PI / size as f64 * (n as f64 + first) * (k as f64 + 0.5)).cos()
                    })
                    .sum();
                let error = (f64::from(lines[k]) - 2.0 * sum).abs();
                assert!(error < 0.05, "{size} {k}: {error}");
            }
        }
    }
}
