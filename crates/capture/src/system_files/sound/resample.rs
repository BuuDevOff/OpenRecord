//! From the rate of a file to the engine's: each frame of the engine is
//! taken at its own time between those of the file, through a windowed
//! sinc, so nothing is delayed and a seek lands exactly.

use std::f64::consts::PI;

use super::Stereo;

/// Zero crossings of the sinc on either side.
const CROSSINGS: usize = 24;

/// Places between two frames the kernel is kept at; those between are
/// interpolated.
const PHASES: usize = 512;

/// Shape of the Kaiser window: about 100 dB.
const BETA: f64 = 10.0;

/// How far below half the lower rate the sounds kept end.
const CUTOFF: f64 = 0.94;

/// The kernel between two rates.
pub(super) struct Kernel {
    /// Frames taken on either side.
    half: usize,
    /// `2 * half` weights for each of `PHASES + 1` places.
    weights: Vec<f32>,
}

/// The modified Bessel function of order 0.
fn bessel(x: f64) -> f64 {
    let (mut sum, mut term, mut order) = (1.0, 1.0, 1.0);
    while term > sum * 1e-12 {
        term *= (x / (2.0 * order)).powi(2);
        sum += term;
        order += 1.0;
    }
    sum
}

impl Kernel {
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )] // small counts
    pub(super) fn new(from: u32, to: u32) -> Self {
        // Going down, the kernel widens to keep out what the lower rate
        // cannot hold.
        let down = (f64::from(to) / f64::from(from.max(1))).min(1.0);
        let half = (CROSSINGS as f64 / down).ceil().min(4_096.0) as usize;
        let cut = CUTOFF * down;
        let window = bessel(BETA);
        let mut weights = Vec::with_capacity((PHASES + 1) * 2 * half);
        for phase in 0..=PHASES {
            let part = phase as f64 / PHASES as f64;
            let first = weights.len();
            for tap in 0..2 * half {
                let x = tap as f64 - (half as f64 - 1.0) - part;
                let sinc = if x.abs() < 1e-9 {
                    1.0
                } else {
                    (PI * cut * x).sin() / (PI * cut * x)
                };
                let edge = (x / half as f64).clamp(-1.0, 1.0);
                let shape = bessel(BETA * (1.0 - edge * edge).sqrt()) / window;
                weights.push((cut * sinc * shape) as f32);
            }
            // A constant stays itself at every place.
            let sum: f32 = weights[first..].iter().sum();
            weights[first..]
                .iter_mut()
                .for_each(|weight| *weight /= sum);
        }
        Self { half, weights }
    }

    /// Frames needed after the one before the place, and before it.
    pub(super) const fn reach(&self) -> usize {
        self.half
    }

    /// The sound `part` of a frame after `held[at]`. What is not in `held`
    /// is silence.
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )] // under PHASES
    pub(super) fn at(&self, held: &[Stereo], at: usize, part: f32) -> Stereo {
        let phase = part * PHASES as f32;
        let whole = (phase as usize).min(PHASES - 1);
        let between = phase - whole as f32;
        let taps = 2 * self.half;
        let low = &self.weights[whole * taps..][..taps];
        let high = &self.weights[(whole + 1) * taps..][..taps];
        // The first weight is for the frame `half - 1` before.
        let missing = (self.half - 1).saturating_sub(at);
        let first = (at + 1).saturating_sub(self.half);
        let mut sum = [0.0_f32; 2];
        let frames = held.get(first..).unwrap_or(&[]).iter();
        for ((frame, low), high) in frames.zip(&low[missing..]).zip(&high[missing..]) {
            let weight = low + (high - low) * between;
            sum[0] += frame[0] * weight;
            sum[1] += frame[1] * weight;
        }
        sum
    }
}

#[cfg(test)]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]
mod tests {
    use super::*;

    /// The largest error of a tone taken from `rate` to 48 kHz.
    fn error(rate: u32, tone: f64) -> f64 {
        let kernel = Kernel::new(rate, 48_000);
        let wave = |seconds: f64| (2.0 * PI * tone * seconds).sin();
        let held: Vec<Stereo> = (0..rate)
            .map(|frame| wave(f64::from(frame) / f64::from(rate)) as f32)
            .map(|sample| [sample, -sample])
            .collect();
        (10_000_u32..20_000)
            .map(|frame| {
                let ticks = u64::from(frame) * u64::from(rate);
                let part = (ticks % 48_000) as f32 / 48_000.0;
                let [left, right] = kernel.at(&held, (ticks / 48_000) as usize, part);
                assert!((left + right).abs() < 1e-6);
                (f64::from(left) - wave(f64::from(frame) / 48_000.0)).abs()
            })
            .fold(0.0, f64::max)
    }

    #[test]
    fn a_tone_keeps_its_shape_and_its_time() {
        for rate in [44_100, 32_000, 22_050, 96_000, 8_000, 47_999] {
            let worst = error(rate, 1_000.0);
            assert!(worst < 1e-4, "{rate} Hz: {worst}");
        }
        let high = error(44_100, 15_000.0);
        assert!(high < 1e-3, "{high}");
    }

    #[test]
    fn what_the_engine_cannot_hold_is_left_out() {
        let kernel = Kernel::new(96_000, 48_000);
        let held: Vec<Stereo> = (0..96_000)
            .map(|frame| (2.0 * PI * 30_000.0 * f64::from(frame) / 96_000.0).sin() as f32)
            .map(|sample| [sample; 2])
            .collect();
        let loudest = (5_000..6_000)
            .map(|frame| kernel.at(&held, frame * 2, 0.0)[0].abs())
            .fold(0.0, f32::max);
        assert!(loudest < 1e-4, "{loudest}");
    }
}
