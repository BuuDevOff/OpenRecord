//! Real-time audio effects (ADR-0071).
//!
//! Every effect implements [`Effect`]: it is prepared off the real-time
//! thread for a sample rate and a channel count ([`ProcessSpec`]), then
//! processes planar blocks in place ([`AudioBlockMut`]), the layout of
//! the graph arena (ADR-0021).
//!
//! # Real-time rules
//!
//! [`Effect::prepare`] may allocate: it runs on the control thread.
//! [`Effect::process`], [`Effect::reset`], [`Effect::latency`] and every
//! parameter setter run on the mixer thread under the rules of ADR-0019:
//! no allocation or deallocation, no lock, no logging, no I/O, no system
//! call. The `effects_no_alloc` integration test checks this with a
//! counting allocator.
//!
//! # Parameters
//!
//! Setters take effect without clicks: continuous parameters move to
//! their new value over [`SMOOTHING_SECONDS`] ([`smooth::Smoothed`]);
//! an EQ band whose filter type changes fades out, switches and fades
//! back in. Out-of-range values are clamped and non-finite ones replaced
//! by defaults, so a setter never fails and never panics.
//!
//! # Denormals
//!
//! `openrecord-audio` forbids `unsafe`, so the flush-to-zero and
//! denormals-are-zero modes of the CPU are out of reach. Every recursive
//! state (filter memories, envelopes, gain smoothers) is flushed to zero
//! in software once it falls below [`DENORMAL_FLOOR`], far above the
//! subnormal range of `f32` and `f64`.
//!
//! # Effects
//!
//! - [`eq::ParametricEq`]: RBJ biquads (low and high pass, low and high
//!   shelf, peaking);
//! - [`compressor::Compressor`]: peak or RMS detector, threshold, ratio,
//!   soft knee, attack, release, makeup gain;
//! - [`limiter::Limiter`]: lookahead limiter whose sample peaks never
//!   exceed the ceiling each frame entered with;
//! - [`gate::Gate`]: noise gate and downward expander with threshold,
//!   range, attack, hold and release;
//! - [`delay::Delay`]: feedback delay with a time in milliseconds;
//! - [`reverb::Reverb`]: Freeverb-style reverb with room size, damping
//!   and mix;
//! - [`denoise::Denoise`]: spectral noise suppression over a tracked
//!   noise floor;
//! - [`plugin::PluginInsert`]: an effect made by a plugin, in another
//!   process.
//!
//! [`chain::EffectChain`] runs effects in order with a bypass and a
//! wet/dry mix per slot, and reports the latency of the whole chain; the
//! engine runs one on the pre-fader signal of any node of the routing
//! graph ([`AudioEngine::set_effect_chain`](crate::AudioEngine::set_effect_chain)).

// Signal values move between `f32` samples and `f64` internal state, and
// sample counts between `usize` and `f64`: the casts are intended.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

pub mod biquad;
pub mod chain;
pub mod compressor;
pub mod delay;
pub mod denoise;
pub mod document;
pub mod eq;
pub mod fft;
pub mod gate;
pub mod limiter;
pub mod plugin;
pub mod reverb;
pub mod smooth;

/// Time over which a continuous parameter reaches a new value.
pub const SMOOTHING_SECONDS: f64 = 0.02;

/// Magnitude below which recursive state is flushed to zero.
pub const DENORMAL_FLOOR: f64 = 1e-30;

/// Level, in dBFS, reported for silence.
pub const SILENCE_DB: f64 = -200.0;

/// What an effect is prepared for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcessSpec {
    /// Sample rate in Hz.
    pub sample_rate: u32,
    /// Channels of the blocks [`Effect::process`] will receive.
    pub channels: usize,
    /// Most frames per block [`Effect::process`] will receive.
    pub max_frames: usize,
}

impl ProcessSpec {
    /// The engine's internal format: 48 kHz, stereo, 480-frame blocks.
    #[must_use]
    pub fn engine() -> Self {
        Self {
            sample_rate: crate::config::SAMPLE_RATE,
            channels: crate::config::MIX_CHANNELS,
            max_frames: crate::config::BLOCK_FRAMES,
        }
    }
}

/// A planar block processed in place: `channels` runs of `frames`
/// samples, one after the other.
#[derive(Debug)]
pub struct AudioBlockMut<'a> {
    data: &'a mut [f32],
    channels: usize,
    frames: usize,
}

impl<'a> AudioBlockMut<'a> {
    /// Wrap `data` as `channels` planar channels. `None` when `channels`
    /// is 0 or does not divide the length.
    #[must_use]
    pub fn new(data: &'a mut [f32], channels: usize) -> Option<Self> {
        if channels == 0 || !data.len().is_multiple_of(channels) {
            return None;
        }
        let frames = data.len() / channels;
        Some(Self {
            data,
            channels,
            frames,
        })
    }

    /// Number of channels.
    #[must_use]
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Frames per channel.
    #[must_use]
    pub fn frames(&self) -> usize {
        self.frames
    }

    /// Channel `c`.
    #[must_use]
    pub fn channel(&self, c: usize) -> &[f32] {
        &self.data[c * self.frames..(c + 1) * self.frames]
    }

    /// Channel `c`, mutable.
    pub fn channel_mut(&mut self, c: usize) -> &mut [f32] {
        &mut self.data[c * self.frames..(c + 1) * self.frames]
    }

    /// All samples, channel after channel.
    pub fn samples_mut(&mut self) -> &mut [f32] {
        self.data
    }

    /// Sample `n` of channel `c`.
    #[inline]
    #[must_use]
    pub fn get(&self, c: usize, n: usize) -> f32 {
        self.data[c * self.frames + n]
    }

    /// Set sample `n` of channel `c`.
    #[inline]
    pub fn set(&mut self, c: usize, n: usize, value: f32) {
        self.data[c * self.frames + n] = value;
    }

    /// Largest magnitude of frame `n` over the first `channels` channels.
    #[inline]
    #[must_use]
    pub fn frame_peak(&self, n: usize, channels: usize) -> f64 {
        let mut peak = 0.0_f64;
        for c in 0..channels.min(self.channels) {
            peak = peak.max(f64::from(self.data[c * self.frames + n].abs()));
        }
        peak
    }
}

/// An audio effect.
///
/// The lifecycle is: [`prepare`](Effect::prepare) on the control thread,
/// then any number of [`process`](Effect::process) and
/// [`reset`](Effect::reset) calls on the mixer thread. An effect that was
/// never prepared passes its input through.
pub trait Effect: Send + std::fmt::Debug {
    /// Size the effect for `spec`: compute sample-rate dependent
    /// coefficients, allocate delay lines, clear the state and move every
    /// parameter to its target at once. Not real time: may allocate.
    fn prepare(&mut self, spec: ProcessSpec);

    /// Clear the signal state (filter memories, envelopes, delay lines)
    /// as if the effect had heard silence forever; parameters land on
    /// their targets. Real time.
    fn reset(&mut self);

    /// Delay, in samples, between a sample entering and leaving the
    /// effect.
    fn latency(&self) -> usize;

    /// Process `block` in place. Channels beyond the prepared count pass
    /// through. Real time: no allocation, lock or system call.
    fn process(&mut self, block: &mut AudioBlockMut<'_>);
}

/// Decibels to a linear gain.
#[inline]
#[must_use]
pub fn db_to_gain(db: f64) -> f64 {
    10.0_f64.powf(db / 20.0)
}

/// A linear magnitude to decibels; [`SILENCE_DB`] at and below
/// `1e-10`.
#[inline]
#[must_use]
pub fn gain_to_db(gain: f64) -> f64 {
    if gain <= 1e-10 {
        SILENCE_DB
    } else {
        20.0 * gain.log10()
    }
}

/// `x`, or zero when its magnitude is below [`DENORMAL_FLOOR`].
#[inline]
#[must_use]
pub fn flush(x: f64) -> f64 {
    if x.abs() < DENORMAL_FLOOR {
        0.0
    } else {
        x
    }
}

/// The coefficient of a one-pole smoother with time constant `seconds`
/// at `sample_rate`: 0 (instant) for a time of zero.
#[inline]
#[must_use]
pub fn one_pole(seconds: f64, sample_rate: f64) -> f64 {
    if seconds <= 0.0 || sample_rate <= 0.0 {
        0.0
    } else {
        (-1.0 / (seconds * sample_rate)).exp()
    }
}

/// `value` clamped to `min..=max`, or `fallback` when it is not finite.
#[inline]
#[must_use]
pub(crate) fn sanitize(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_split_planar_channels() {
        let mut data = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let mut block = AudioBlockMut::new(&mut data, 2).unwrap();
        assert_eq!(block.frames(), 3);
        assert_eq!(block.channel(1), &[4.0, 5.0, 6.0]);
        block.set(0, 2, -9.0);
        assert!((block.frame_peak(2, 2) - 9.0).abs() < f64::EPSILON);
        block.channel_mut(1)[0] = 0.5;
        assert!((block.get(1, 0) - 0.5).abs() < f32::EPSILON);
        assert!(AudioBlockMut::new(&mut data, 4).is_none());
        assert!(AudioBlockMut::new(&mut data, 0).is_none());
    }

    #[test]
    fn conversions_and_flush() {
        assert!((db_to_gain(-6.020_6) - 0.5).abs() < 1e-4);
        assert!((gain_to_db(0.5) + 6.020_6).abs() < 1e-3);
        assert!((gain_to_db(0.0) - SILENCE_DB).abs() < f64::EPSILON);
        assert!(flush(1e-31).abs() < f64::EPSILON);
        assert!((flush(1e-3) - 1e-3).abs() < f64::EPSILON);
        assert!(one_pole(0.0, 48_000.0).abs() < f64::EPSILON);
        assert!((sanitize(f32::NAN, 0.0, 1.0, 0.5) - 0.5).abs() < f32::EPSILON);
        assert!((sanitize(3.0, 0.0, 1.0, 0.5) - 1.0).abs() < f32::EPSILON);
    }
}
