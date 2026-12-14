//! Algorithmic reverb in the structure of Freeverb (ADR-0071).
//!
//! Freeverb (Jezar at Dreampoint, 2000, public domain) is written out
//! here, not taken from a crate. Every output channel has eight
//! low-pass-feedback comb filters in parallel followed by four
//! Schroeder all-pass filters in series; they all read the same mono
//! sum of the input. The delay lengths are Freeverb's tunings at
//! 44.1 kHz, scaled to the sample rate, and the odd channels add
//! [`STEREO_SPREAD`] samples so left and right decorrelate.
//!
//! - **Room size** sets the comb feedback `0.7 + 0.28·room`, at most
//!   0.98 < 1: each comb loop has a gain below 1, so the tail decays.
//! - **Damping** sets the one-pole low pass inside each comb loop
//!   (`0.4·damping`): high frequencies die first.
//! - **Mix** is the wet share of the output; the wet signal keeps
//!   Freeverb's input gain (0.015) and wet scale (3).
//!
//! The three are smoothed. Comb and all-pass memories are flushed below
//! [`DENORMAL_FLOOR`](super::DENORMAL_FLOOR), so the tail of an impulse
//! ends in exact zeros. Latency 0.

use super::smooth::Smoothed;
use super::{flush, sanitize, AudioBlockMut, Effect, ProcessSpec, SMOOTHING_SECONDS};

/// Comb lengths at 44.1 kHz (Freeverb).
pub const COMB_TUNINGS: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];

/// All-pass lengths at 44.1 kHz (Freeverb).
pub const ALLPASS_TUNINGS: [usize; 4] = [556, 441, 341, 225];

/// Samples added to every line of an odd channel, at 44.1 kHz.
pub const STEREO_SPREAD: usize = 23;

/// Sample rate of the tunings.
const TUNING_RATE: f64 = 44_100.0;

/// Gain of the mono sum entering the combs.
const INPUT_GAIN: f64 = 0.015;

/// Scale of the wet signal.
const WET_SCALE: f64 = 3.0;

/// Comb feedback at room size 0.
const ROOM_OFFSET: f64 = 0.7;

/// Comb feedback added at room size 1.
const ROOM_SCALE: f64 = 0.28;

/// Damping coefficient at damping 1.
const DAMP_SCALE: f64 = 0.4;

/// All-pass feedback.
const ALLPASS_FEEDBACK: f64 = 0.5;

/// Parameters of a [`Reverb`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReverbParams {
    /// Room size (`0..=1`): comb feedback from 0.7 to 0.98.
    pub room_size: f32,
    /// High-frequency damping (`0..=1`).
    pub damping: f32,
    /// Wet share of the output (`0..=1`).
    pub mix: f32,
}

impl Default for ReverbParams {
    fn default() -> Self {
        Self {
            room_size: 0.5,
            damping: 0.5,
            mix: 0.25,
        }
    }
}

impl ReverbParams {
    /// The same parameters with every value in range.
    #[must_use]
    pub fn sanitized(self) -> Self {
        let d = Self::default();
        Self {
            room_size: sanitize(self.room_size, 0.0, 1.0, d.room_size),
            damping: sanitize(self.damping, 0.0, 1.0, d.damping),
            mix: sanitize(self.mix, 0.0, 1.0, d.mix),
        }
    }

    /// The comb feedback of this room size.
    #[must_use]
    pub fn feedback(self) -> f64 {
        ROOM_OFFSET + ROOM_SCALE * f64::from(self.sanitized().room_size)
    }
}

/// One delay line of a comb or all-pass filter: a window of `len`
/// samples in the shared buffer.
#[derive(Debug, Clone, Copy, Default)]
struct Line {
    start: usize,
    len: usize,
    pos: usize,
}

/// A Freeverb-style reverb.
#[derive(Debug, Clone)]
pub struct Reverb {
    params: ReverbParams,
    feedback: Smoothed,
    damping: Smoothed,
    mix: Smoothed,
    sample_rate: f64,
    channels: usize,
    /// Every comb and all-pass line of every channel.
    buffer: Vec<f32>,
    /// `channels × 8` comb lines.
    combs: Vec<Line>,
    /// Low-pass memory of each comb.
    comb_store: Vec<f64>,
    /// `channels × 4` all-pass lines.
    allpasses: Vec<Line>,
}

impl Reverb {
    /// A reverb with `params`.
    #[must_use]
    pub fn new(params: ReverbParams) -> Self {
        let params = params.sanitized();
        Self {
            params,
            feedback: Smoothed::new(params.feedback()),
            damping: Smoothed::new(DAMP_SCALE * f64::from(params.damping)),
            mix: Smoothed::new(f64::from(params.mix)),
            sample_rate: 0.0,
            channels: 0,
            buffer: Vec::new(),
            combs: Vec::new(),
            comb_store: Vec::new(),
            allpasses: Vec::new(),
        }
    }

    /// The parameters.
    #[must_use]
    pub fn params(&self) -> ReverbParams {
        self.params
    }

    /// Change the parameters. Real time; the change is smoothed.
    pub fn set_params(&mut self, params: ReverbParams) {
        self.params = params.sanitized();
        self.feedback.set_target(self.params.feedback());
        self.damping
            .set_target(DAMP_SCALE * f64::from(self.params.damping));
        self.mix.set_target(f64::from(self.params.mix));
    }

    /// Whether every line and memory holds exact zeros.
    #[must_use]
    pub fn is_silent(&self) -> bool {
        self.buffer.iter().all(|&x| x == 0.0) && self.comb_store.iter().all(|&x| x == 0.0)
    }

    /// Whether no line or memory holds a subnormal value.
    #[must_use]
    pub fn state_is_normal(&self) -> bool {
        !(self.buffer.iter().any(|x| x.is_subnormal())
            || self.comb_store.iter().any(|x| x.is_subnormal()))
    }

    fn clear(&mut self) {
        self.buffer.fill(0.0);
        self.comb_store.fill(0.0);
        for line in self.combs.iter_mut().chain(self.allpasses.iter_mut()) {
            line.pos = 0;
        }
        self.feedback.snap();
        self.damping.snap();
        self.mix.snap();
    }
}

fn scaled(tuning: usize, channel: usize, sample_rate: f64) -> usize {
    let spread = if channel % 2 == 1 { STEREO_SPREAD } else { 0 };
    (((tuning + spread) as f64) * sample_rate / TUNING_RATE)
        .round()
        .max(1.0) as usize
}

impl Effect for Reverb {
    fn prepare(&mut self, spec: ProcessSpec) {
        self.sample_rate = f64::from(spec.sample_rate);
        self.channels = spec.channels;
        self.combs.clear();
        self.allpasses.clear();
        let mut total = 0;
        for c in 0..self.channels {
            for tuning in COMB_TUNINGS {
                let len = scaled(tuning, c, self.sample_rate);
                self.combs.push(Line {
                    start: total,
                    len,
                    pos: 0,
                });
                total += len;
            }
            for tuning in ALLPASS_TUNINGS {
                let len = scaled(tuning, c, self.sample_rate);
                self.allpasses.push(Line {
                    start: total,
                    len,
                    pos: 0,
                });
                total += len;
            }
        }
        self.buffer = vec![0.0; total];
        self.comb_store = vec![0.0; self.combs.len()];
        for value in [&mut self.feedback, &mut self.damping, &mut self.mix] {
            value.prepare(self.sample_rate, SMOOTHING_SECONDS);
        }
        self.clear();
    }

    fn reset(&mut self) {
        self.clear();
    }

    fn latency(&self) -> usize {
        0
    }

    fn process(&mut self, block: &mut AudioBlockMut<'_>) {
        if self.sample_rate <= 0.0 || self.channels == 0 {
            return;
        }
        let channels = self.channels.min(block.channels());
        let combs_per = COMB_TUNINGS.len();
        let allpasses_per = ALLPASS_TUNINGS.len();
        let inv = 1.0 / channels as f64;
        for n in 0..block.frames() {
            let feedback = self.feedback.next_value();
            let damp = self.damping.next_value();
            let mix = self.mix.next_value();
            let mut sum = 0.0;
            for c in 0..channels {
                sum += f64::from(block.get(c, n));
            }
            let input = sum * inv * INPUT_GAIN;
            for c in 0..channels {
                let mut wet = 0.0;
                for k in c * combs_per..(c + 1) * combs_per {
                    let line = &mut self.combs[k];
                    let slot = line.start + line.pos;
                    let out = f64::from(self.buffer[slot]);
                    let store = flush(out * (1.0 - damp) + self.comb_store[k] * damp);
                    self.comb_store[k] = store;
                    self.buffer[slot] = flush(input + store * feedback) as f32;
                    line.pos = if line.pos + 1 == line.len {
                        0
                    } else {
                        line.pos + 1
                    };
                    wet += out;
                }
                for k in c * allpasses_per..(c + 1) * allpasses_per {
                    let line = &mut self.allpasses[k];
                    let slot = line.start + line.pos;
                    let stored = f64::from(self.buffer[slot]);
                    self.buffer[slot] = flush(wet + stored * ALLPASS_FEEDBACK) as f32;
                    wet = stored - wet;
                    line.pos = if line.pos + 1 == line.len {
                        0
                    } else {
                        line.pos + 1
                    };
                }
                let x = f64::from(block.get(c, n));
                block.set(c, n, (x * (1.0 - mix) + wet * WET_SCALE * mix) as f32);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_scale_with_the_sample_rate_and_spread_odd_channels() {
        assert_eq!(scaled(1116, 0, 44_100.0), 1116);
        assert_eq!(scaled(1116, 1, 44_100.0), 1139);
        assert_eq!(scaled(1116, 0, 48_000.0), 1215);
        assert_eq!(scaled(225, 2, 96_000.0), 490);
    }

    #[test]
    fn feedback_stays_below_one() {
        let largest = ReverbParams {
            room_size: 7.0,
            ..ReverbParams::default()
        }
        .feedback();
        assert!((largest - 0.98).abs() < 1e-12);
        let smallest = ReverbParams {
            room_size: -1.0,
            ..ReverbParams::default()
        }
        .feedback();
        assert!((smallest - 0.7).abs() < 1e-12);
    }
}
