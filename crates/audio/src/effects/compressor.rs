//! Feed-forward compressor with a soft knee (ADR-0071).
//!
//! The detector reads the loudest channel (channels are linked, so the
//! stereo image does not move). Its level, in dB, goes through the
//! static curve of [`attenuation_db`]; the attenuation is smoothed by a
//! decoupled peak detector in the log domain (release, then attack), and
//! the gain applied is the makeup gain minus that attenuation. Threshold,
//! ratio, knee and makeup are smoothed; attack and release are time
//! constants and change at once.
//!
//! A sidechain key ([`Compressor::set_key`], ADR-0200) replaces what the
//! detector reads: the peak of each frame of another signal, given for
//! the next block. The gain is still applied to the compressor's own
//! input, so a voice can duck music.

use super::smooth::Smoothed;
use super::{
    db_to_gain, flush, gain_to_db, one_pole, sanitize, AudioBlockMut, Effect, ProcessSpec,
    SMOOTHING_SECONDS,
};

/// Time constant of the RMS detector.
pub const RMS_WINDOW_SECONDS: f64 = 0.01;

/// How the detector measures the level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detector {
    /// The magnitude of each sample.
    Peak,
    /// The mean square over [`RMS_WINDOW_SECONDS`].
    Rms,
}

/// Parameters of a [`Compressor`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompressorParams {
    /// Level measurement.
    pub detector: Detector,
    /// Threshold in dBFS (`-80..=0`).
    pub threshold_db: f32,
    /// Ratio above the threshold (`1..=100`).
    pub ratio: f32,
    /// Width of the soft knee in dB (`0..=24`; 0 is a hard knee).
    pub knee_db: f32,
    /// Attack time in ms (`0..=500`).
    pub attack_ms: f32,
    /// Release time in ms (`1..=5000`).
    pub release_ms: f32,
    /// Makeup gain in dB (`-24..=36`).
    pub makeup_db: f32,
}

impl Default for CompressorParams {
    fn default() -> Self {
        Self {
            detector: Detector::Peak,
            threshold_db: -18.0,
            ratio: 4.0,
            knee_db: 6.0,
            attack_ms: 5.0,
            release_ms: 100.0,
            makeup_db: 0.0,
        }
    }
}

impl CompressorParams {
    /// The same parameters with every value in range.
    #[must_use]
    pub fn sanitized(self) -> Self {
        let d = Self::default();
        Self {
            detector: self.detector,
            threshold_db: sanitize(self.threshold_db, -80.0, 0.0, d.threshold_db),
            ratio: sanitize(self.ratio, 1.0, 100.0, d.ratio),
            knee_db: sanitize(self.knee_db, 0.0, 24.0, d.knee_db),
            attack_ms: sanitize(self.attack_ms, 0.0, 500.0, d.attack_ms),
            release_ms: sanitize(self.release_ms, 1.0, 5000.0, d.release_ms),
            makeup_db: sanitize(self.makeup_db, -24.0, 36.0, d.makeup_db),
        }
    }
}

/// The attenuation, in dB (0 or more), of the static curve at input level
/// `level_db` for a threshold, a slope `1 − 1/ratio` and a knee width.
#[inline]
#[must_use]
pub fn attenuation_db(level_db: f64, threshold_db: f64, slope: f64, knee_db: f64) -> f64 {
    let over = level_db - threshold_db;
    if 2.0 * over <= -knee_db {
        0.0
    } else if 2.0 * over < knee_db {
        let x = over + knee_db / 2.0;
        slope * x * x / (2.0 * knee_db)
    } else {
        slope * over
    }
}

/// A compressor.
#[derive(Debug, Clone)]
pub struct Compressor {
    params: CompressorParams,
    threshold: Smoothed,
    slope: Smoothed,
    knee: Smoothed,
    makeup: Smoothed,
    attack: f64,
    release: f64,
    rms: f64,
    mean_square: f64,
    /// Attenuation after the release stage of the detector.
    held: f64,
    /// Attenuation after the attack stage: what is applied.
    reduction: f64,
    sample_rate: f64,
    channels: usize,
    /// Peak of each frame of the sidechain key for the next block,
    /// sized by [`Effect::prepare`].
    key: Vec<f32>,
    /// Frames of `key` set for the next block; `None` without a key.
    keyed: Option<usize>,
}

fn slope_of(ratio: f32) -> f64 {
    1.0 - 1.0 / f64::from(ratio)
}

impl Compressor {
    /// A compressor with `params`.
    #[must_use]
    pub fn new(params: CompressorParams) -> Self {
        let params = params.sanitized();
        Self {
            params,
            threshold: Smoothed::new(f64::from(params.threshold_db)),
            slope: Smoothed::new(slope_of(params.ratio)),
            knee: Smoothed::new(f64::from(params.knee_db)),
            makeup: Smoothed::new(f64::from(params.makeup_db)),
            attack: 0.0,
            release: 0.0,
            rms: 0.0,
            mean_square: 0.0,
            held: 0.0,
            reduction: 0.0,
            sample_rate: 0.0,
            channels: 0,
            key: Vec::new(),
            keyed: None,
        }
    }

    /// Detect `peaks` (one per frame of the next block) instead of the
    /// input, or the input again with `None`. Frames past the key, or
    /// past the prepared block size, read the input. Real time: copies
    /// into the buffer [`Effect::prepare`] sized, allocates nothing.
    pub fn set_key(&mut self, peaks: Option<&[f32]>) {
        self.keyed = peaks.map(|peaks| {
            let frames = peaks.len().min(self.key.len());
            self.key[..frames].copy_from_slice(&peaks[..frames]);
            frames
        });
    }

    /// Whether a sidechain key is set.
    #[must_use]
    pub fn is_keyed(&self) -> bool {
        self.keyed.is_some()
    }

    /// The parameters.
    #[must_use]
    pub fn params(&self) -> CompressorParams {
        self.params
    }

    /// Change the parameters. Real time; the change is smoothed.
    pub fn set_params(&mut self, params: CompressorParams) {
        let params = params.sanitized();
        self.params = params;
        self.threshold.set_target(f64::from(params.threshold_db));
        self.slope.set_target(slope_of(params.ratio));
        self.knee.set_target(f64::from(params.knee_db));
        self.makeup.set_target(f64::from(params.makeup_db));
        self.update_times();
    }

    /// The attenuation applied to the last sample, in dB (0 or more).
    #[must_use]
    pub fn gain_reduction_db(&self) -> f64 {
        self.reduction
    }

    /// Whether no detector state is subnormal.
    #[must_use]
    pub fn state_is_normal(&self) -> bool {
        !(self.mean_square.is_subnormal()
            || self.held.is_subnormal()
            || self.reduction.is_subnormal())
    }

    fn update_times(&mut self) {
        self.attack = one_pole(f64::from(self.params.attack_ms) / 1000.0, self.sample_rate);
        self.release = one_pole(f64::from(self.params.release_ms) / 1000.0, self.sample_rate);
        self.rms = one_pole(RMS_WINDOW_SECONDS, self.sample_rate);
    }

    fn clear(&mut self) {
        self.mean_square = 0.0;
        self.held = 0.0;
        self.reduction = 0.0;
        self.threshold.snap();
        self.slope.snap();
        self.knee.snap();
        self.makeup.snap();
    }
}

impl Effect for Compressor {
    fn prepare(&mut self, spec: ProcessSpec) {
        self.sample_rate = f64::from(spec.sample_rate);
        self.channels = spec.channels;
        self.key = vec![0.0; spec.max_frames];
        self.keyed = None;
        for value in [
            &mut self.threshold,
            &mut self.slope,
            &mut self.knee,
            &mut self.makeup,
        ] {
            value.prepare(self.sample_rate, SMOOTHING_SECONDS);
        }
        self.update_times();
        self.clear();
    }

    fn reset(&mut self) {
        self.clear();
    }

    fn latency(&self) -> usize {
        0
    }

    fn process(&mut self, block: &mut AudioBlockMut<'_>) {
        if self.sample_rate <= 0.0 {
            return;
        }
        let channels = self.channels.min(block.channels());
        let rms = self.params.detector == Detector::Rms;
        for n in 0..block.frames() {
            let threshold = self.threshold.next_value();
            let slope = self.slope.next_value();
            let knee = self.knee.next_value();
            let makeup = self.makeup.next_value();

            let peak = match self.keyed {
                Some(frames) if n < frames => f64::from(self.key[n]),
                _ => block.frame_peak(n, channels),
            };
            let level = if rms {
                self.mean_square =
                    flush(self.rms * self.mean_square + (1.0 - self.rms) * peak * peak);
                if self.mean_square <= 1e-20 {
                    super::SILENCE_DB
                } else {
                    10.0 * self.mean_square.log10()
                }
            } else {
                gain_to_db(peak)
            };
            let target = attenuation_db(level, threshold, slope, knee);
            self.held = flush(target.max(self.release * self.held + (1.0 - self.release) * target));
            self.reduction = flush(self.attack * self.reduction + (1.0 - self.attack) * self.held);

            let gain = db_to_gain(makeup - self.reduction);
            for c in 0..channels {
                let x = f64::from(block.get(c, n));
                block.set(c, n, (x * gain) as f32);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_static_curve_is_continuous_across_the_knee() {
        let slope = slope_of(4.0);
        let below = attenuation_db(-23.0 - 1e-9, -20.0, slope, 6.0);
        let inside = attenuation_db(-23.0 + 1e-9, -20.0, slope, 6.0);
        assert!((below - inside).abs() < 1e-9);
        let top_in = attenuation_db(-17.0 - 1e-9, -20.0, slope, 6.0);
        let top_out = attenuation_db(-17.0 + 1e-9, -20.0, slope, 6.0);
        assert!((top_in - top_out).abs() < 1e-6);
        assert!((attenuation_db(-10.0, -20.0, slope, 0.0) - 7.5).abs() < 1e-12);
        assert!(attenuation_db(-30.0, -20.0, slope, 0.0).abs() < f64::EPSILON);
    }

    #[test]
    fn parameters_are_clamped() {
        let p = CompressorParams {
            ratio: 0.5,
            threshold_db: f32::INFINITY,
            ..CompressorParams::default()
        }
        .sanitized();
        assert!((p.ratio - 1.0).abs() < f32::EPSILON);
        assert!((p.threshold_db + 18.0).abs() < f32::EPSILON);
    }
}
