//! What is measured of a sound (ADR-0459): levels, bands and wave.
//!
//! The last [`WINDOW`] samples of each side are kept. Both sides go through
//! one complex transform, the left as its real part and the right as its
//! imaginary part, which their symmetry takes apart again.

#![allow(
    clippy::cast_precision_loss,
    reason = "counts of samples, far below 2^52"
)]

use std::f64::consts::PI;

use crate::config::BLOCK_FRAMES;
use crate::dsp::channel_map::ChannelMap;
use crate::effects::fft::Fft;

/// The samples a spectrum is made of: 85 ms, bins of 11.7 Hz.
pub const WINDOW: usize = 4_096;

/// The samples the wave shows: 43 ms.
pub const WAVE_SAMPLES: usize = 2_048;

/// The samples a level (RMS) is made of: 50 ms.
pub const LEVEL_SAMPLES: usize = 2_400;

/// The lowest and the highest frequency of the bands, in Hz.
pub const BAND_RANGE: (f64, f64) = (20.0, 20_000.0);

/// What reads as nothing, in dBFS.
pub const FLOOR_DB: f64 = -90.0;

/// The highest sample of a silence: [`FLOOR_DB`].
const SILENCE: f32 = 3.162_277_7e-5;

const RATE: f64 = crate::config::SAMPLE_RATE as f64;

/// The last samples of one sound, in stereo.
#[derive(Debug)]
pub(super) struct Ear {
    map: ChannelMap,
    block: [Vec<f32>; 2],
    kept: [Vec<f32>; 2],
    /// Where the oldest sample kept is, which the next one replaces.
    at: usize,
    /// The samples heard since the start.
    heard: u64,
    /// The samples since the last one that was not silent.
    quiet: usize,
}

impl Ear {
    /// An ear for blocks of `channels` channels, 1 or more.
    pub(super) fn new(channels: usize) -> Self {
        let side = || vec![0.0; WINDOW];
        Self {
            map: ChannelMap::new(channels, 0, 2),
            block: [vec![0.0; BLOCK_FRAMES], vec![0.0; BLOCK_FRAMES]],
            kept: [side(), side()],
            at: 0,
            heard: 0,
            quiet: WINDOW,
        }
    }

    /// Hear `samples`, interleaved; the highest sample of each side.
    pub(super) fn hear(&mut self, samples: &[f32]) -> [f32; 2] {
        let mut peaks = [0.0_f32; 2];
        for part in samples.chunks(BLOCK_FRAMES * self.map.in_channels()) {
            let frames = part.len() / self.map.in_channels();
            self.map.apply(part, frames, &mut self.block, 0);
            for frame in 0..frames {
                let mut loud = false;
                for ((block, kept), peak) in self.block.iter().zip(&mut self.kept).zip(&mut peaks) {
                    // A broken effect may give what is not a number.
                    let sample = Some(block[frame]).filter(|s| s.is_finite());
                    let sample = sample.unwrap_or(0.0);
                    kept[self.at] = sample;
                    *peak = peak.max(sample.abs());
                    loud |= sample.abs() > SILENCE;
                }
                self.at = (self.at + 1) % WINDOW;
                self.quiet = if loud {
                    0
                } else {
                    self.quiet.saturating_add(1)
                };
            }
            self.heard += frames as u64;
        }
        peaks
    }

    /// The samples heard since the start.
    pub(super) const fn heard(&self) -> u64 {
        self.heard
    }

    /// Whether everything kept is silent.
    pub(super) const fn is_silent(&self) -> bool {
        self.quiet >= WINDOW
    }

    /// The last `count` samples of `side`, oldest first.
    fn last(&self, side: usize, count: usize) -> impl Iterator<Item = f32> + '_ {
        let (newer, older) = self.kept[side].split_at(self.at);
        let all = older.iter().chain(newer).copied();
        all.skip(WINDOW - count.min(WINDOW))
    }

    /// The level (RMS) of each side.
    pub(super) fn levels(&self) -> [u16; 2] {
        [0, 1].map(|side| {
            let squares = self.last(side, LEVEL_SAMPLES);
            let sum: f64 = squares.map(|s| f64::from(s) * f64::from(s)).sum();
            of_full_scale((sum / LEVEL_SAMPLES as f64).sqrt())
        })
    }

    /// The wave in `points` points, both sides mixed: each is the sample
    /// that goes furthest in its share of the time.
    pub(super) fn wave(&self, points: u16) -> Vec<u16> {
        let count = usize::from(points);
        let mut wave = vec![0.0_f32; count];
        if count == 0 {
            return Vec::new();
        }
        let (left, right) = (self.last(0, WAVE_SAMPLES), self.last(1, WAVE_SAMPLES));
        for (at, (left, right)) in left.zip(right).enumerate() {
            let sample = f32::midpoint(left, right);
            let point = &mut wave[at * count / WAVE_SAMPLES];
            if sample.abs() > point.abs() {
                *point = sample;
            }
        }
        wave.into_iter().map(|s| of_wave(f64::from(s))).collect()
    }
}

/// `level`, 1 for full scale, as 0 to 65535.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to what a u16 holds"
)]
pub(super) fn of_full_scale(level: f64) -> u16 {
    (level * 65_535.0).round().clamp(0.0, 65_535.0) as u16
}

/// `sample`, -1 to 1, around 32768.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to what a u16 holds"
)]
fn of_wave(sample: f64) -> u16 {
    (32_768.0 + sample * 32_767.0).round().clamp(0.0, 65_535.0) as u16
}

/// `amplitude`, 1 for full scale, in decibels from [`FLOOR_DB`] to 0, as 0
/// to 65535.
fn of_decibels(amplitude: f64) -> u16 {
    of_full_scale((20.0 * amplitude.log10() - FLOOR_DB) / -FLOOR_DB)
}

/// Makes spectra; one serves every sound.
#[derive(Debug)]
pub(super) struct Transform {
    fft: Fft,
    /// A Hann window, scaled so that a tone reads its own amplitude.
    window: Vec<f64>,
    re: Vec<f64>,
    im: Vec<f64>,
}

/// The amplitude of each bin, left then right.
#[derive(Debug, Default)]
pub(super) struct Spectrum {
    sides: [Vec<f64>; 2],
    /// [`Ear::heard`] when it was made, `None` before.
    made_at: Option<u64>,
}

impl Transform {
    pub(super) fn new() -> Self {
        // The window's sum is half its length, and a tone is split between
        // a bin and its mirror.
        let scale = 4.0 / WINDOW as f64;
        let hann = |n: usize| 0.5 - 0.5 * (2.0 * PI * n as f64 / WINDOW as f64).cos();
        Self {
            fft: Fft::new(WINDOW),
            window: (0..WINDOW).map(|n| scale * hann(n)).collect(),
            re: vec![0.0; WINDOW],
            im: vec![0.0; WINDOW],
        }
    }

    /// Make `spectrum` that of what `ear` kept, unless it is already.
    pub(super) fn run(&mut self, ear: &Ear, spectrum: &mut Spectrum) {
        if spectrum.made_at == Some(ear.heard()) {
            return;
        }
        for (side, into) in [&mut self.re, &mut self.im].into_iter().enumerate() {
            let samples = ear.last(side, WINDOW).zip(&self.window);
            for (value, (sample, window)) in into.iter_mut().zip(samples) {
                *value = f64::from(sample) * window;
            }
        }
        self.fft.forward(&mut self.re, &mut self.im);
        let (re, im) = (&self.re, &self.im);
        let [left, right] = &mut spectrum.sides;
        left.clear();
        right.clear();
        for bin in 0..=WINDOW / 2 {
            let mirror = (WINDOW - bin) % WINDOW;
            let half = |a: f64, b: f64| f64::midpoint(a, b);
            left.push(half(re[bin], re[mirror]).hypot(half(im[bin], -im[mirror])));
            right.push(half(im[bin], im[mirror]).hypot(half(re[mirror], -re[bin])));
        }
        spectrum.made_at = Some(ear.heard());
    }
}

/// The bands of one listener: [`BAND_RANGE`] in steps of the same ratio.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Bands(Vec<Band>);

/// The bins a band reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Band {
    /// The highest of these, the last included.
    Bins(usize, usize),
    /// Narrower than a bin: between this one and the next, that many
    /// thousandths of the way.
    Between(usize, u16),
}

impl Bands {
    /// `count` bands.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a bin is a small number, never below 0"
    )]
    pub(super) fn new(count: u16) -> Self {
        let edge = |at: u16| band_edge(at, count) * WINDOW as f64 / RATE;
        let bands = (0..count).map(|at| {
            let (low, high) = (edge(at), edge(at + 1));
            let (first, last) = (low.ceil(), high.ceil() - 1.0);
            if last >= first {
                return Band::Bins(first as usize, last as usize);
            }
            let middle = f64::midpoint(low, high);
            let part = (middle.fract() * 1_000.0).round();
            Band::Between(middle.floor() as usize, part as u16)
        });
        Self(bands.collect())
    }

    /// The bands of the left, then those of the right.
    pub(super) fn read(&self, spectrum: &Spectrum) -> Vec<u16> {
        let sides = spectrum.sides.iter();
        sides
            .flat_map(|bins| self.0.iter().map(|band| of_decibels(band.amplitude(bins))))
            .collect()
    }
}

impl Band {
    fn amplitude(self, bins: &[f64]) -> f64 {
        match self {
            Self::Bins(first, last) => bins[first..=last].iter().copied().fold(0.0, f64::max),
            Self::Between(bin, part) => {
                let part = f64::from(part) / 1_000.0;
                bins[bin] * (1.0 - part) + bins[bin + 1] * part
            }
        }
    }
}

/// Where band `at` of `count` starts, in Hz; where the last one ends when
/// `at` is `count`.
#[must_use]
pub fn band_edge(at: u16, count: u16) -> f64 {
    let (low, high) = BAND_RANGE;
    low * (high / low).powf(f64::from(at) / f64::from(count.max(1)))
}

#[cfg(test)]
#[path = "measure_tests.rs"]
mod tests;
