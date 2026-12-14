//! A radix-2 complex FFT for the spectral effects (ADR-0071).
//!
//! Iterative Cooley-Tukey, decimation in time, in place on separate real
//! and imaginary arrays. [`Fft::new`] builds the twiddle factors and the
//! bit-reversal table (it allocates; control thread); [`Fft::forward`]
//! and [`Fft::inverse`] allocate nothing.

use std::f64::consts::PI;

/// A complex FFT of one power-of-two size.
#[derive(Debug, Clone)]
pub struct Fft {
    size: usize,
    /// `cos(2πk/size)` for `k < size/2`.
    cos: Vec<f64>,
    /// `sin(2πk/size)` for `k < size/2`.
    sin: Vec<f64>,
    /// Bit-reversed index of every index.
    reversed: Vec<usize>,
}

impl Fft {
    /// An FFT of `size` points: the next power of two at or above
    /// `size`, at least 2.
    #[must_use]
    pub fn new(size: usize) -> Self {
        let size = size.max(2).next_power_of_two();
        let bits = size.trailing_zeros();
        let half = size / 2;
        let (sin, cos): (Vec<f64>, Vec<f64>) = (0..half)
            .map(|k| (2.0 * PI * k as f64 / size as f64).sin_cos())
            .unzip();
        let reversed = (0..size)
            .map(|i| i.reverse_bits() >> (usize::BITS - bits))
            .collect();
        Self {
            size,
            cos,
            sin,
            reversed,
        }
    }

    /// Number of points.
    #[must_use]
    pub fn size(&self) -> usize {
        self.size
    }

    /// `X[k] = Σ x[n]·e^(−2πikn/N)`, in place. Both slices must hold
    /// [`size`](Self::size) values; nothing happens otherwise.
    pub fn forward(&self, re: &mut [f64], im: &mut [f64]) {
        self.transform(re, im, -1.0);
    }

    /// `x[n] = (1/N)·Σ X[k]·e^(2πikn/N)`, in place: the inverse of
    /// [`forward`](Self::forward), scaled.
    pub fn inverse(&self, re: &mut [f64], im: &mut [f64]) {
        if re.len() != self.size || im.len() != self.size {
            return;
        }
        self.transform(re, im, 1.0);
        let scale = 1.0 / self.size as f64;
        for (r, i) in re.iter_mut().zip(im.iter_mut()) {
            *r *= scale;
            *i *= scale;
        }
    }

    fn transform(&self, re: &mut [f64], im: &mut [f64], sign: f64) {
        let n = self.size;
        if re.len() != n || im.len() != n {
            return;
        }
        for (i, &j) in self.reversed.iter().enumerate() {
            if j > i {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= n {
            let half = len / 2;
            let stride = n / len;
            for start in (0..n).step_by(len) {
                for k in 0..half {
                    let wr = self.cos[k * stride];
                    let wi = sign * self.sin[k * stride];
                    let a = start + k;
                    let b = a + half;
                    let tr = re[b] * wr - im[b] * wi;
                    let ti = re[b] * wi + im[b] * wr;
                    re[b] = re[a] - tr;
                    im[b] = im[a] - ti;
                    re[a] += tr;
                    im[a] += ti;
                }
            }
            len *= 2;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_a_direct_dft_and_inverts() {
        let fft = Fft::new(16);
        let x: Vec<f64> = (0..16)
            .map(|n: i32| (f64::from(n) * 0.7).sin() + 0.25 * f64::from(n).cos())
            .collect();
        let mut re = x.clone();
        let mut im = vec![0.0; 16];
        fft.forward(&mut re, &mut im);
        for k in 0..16 {
            let (mut sr, mut si) = (0.0, 0.0);
            for (n, &v) in x.iter().enumerate() {
                let phase = -2.0 * PI * (k * n) as f64 / 16.0;
                sr += v * phase.cos();
                si += v * phase.sin();
            }
            assert!((re[k] - sr).abs() < 1e-12, "re {k}");
            assert!((im[k] - si).abs() < 1e-12, "im {k}");
        }
        fft.inverse(&mut re, &mut im);
        for n in 0..16 {
            assert!((re[n] - x[n]).abs() < 1e-12);
            assert!(im[n].abs() < 1e-12);
        }
    }

    #[test]
    fn sizes_round_up_to_a_power_of_two() {
        assert_eq!(Fft::new(500).size(), 512);
        assert_eq!(Fft::new(0).size(), 2);
    }
}
