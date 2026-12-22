//! Live meter levels with the engine's ballistics (TASK.md 6.1q, 6.5).
//!
//! [`AudioMeterSource`](crate::ports::audio_engine::AudioMeterSource)
//! reports what happened between two reads. [`AudioMeterLevels`] reports
//! what a meter shows *now*: the engine runs the ballistics itself, on
//! the mixer thread, in sample time, so the result does not depend on
//! how often or how late a reader looks.
//!
//! Per channel of every metered node (inputs, buses, tracks,
//! destination mixes and processors, post-fader):
//!
//! - **peak**: rises at once to the highest sample of each block and
//!   falls back at [`METER_FALL_DB_PER_SECOND`];
//! - **peak hold**: stays at the highest peak for [`METER_HOLD_SECONDS`],
//!   then falls at the same rate, never under the peak;
//! - **RMS**: the mean square over an exponential window of
//!   [`METER_RMS_SECONDS`] (a steady sine of amplitude `a` reads
//!   `a / √2` once settled);
//! - **clip**: latched when a sample reaches full scale (magnitude 1.0 or
//!   more), until [`AudioMeterLevels::clear_clip`] clears it. The engine
//!   never clips the signal itself; the latch says where an encoder
//!   would.
//!
//! # Use from the UI
//!
//! Keep one `Vec<MeterLevels>` and call [`AudioMeterLevels::levels`] on
//! each meter tick: reading never blocks the mixer, takes no lock and
//! does not allocate once the vector has grown to the number of meters.
//! Find a strip's meter by its [`MeterTarget`]. The clipping indicator of
//! a strip is [`MeterLevels::clipped`]; pressing it calls
//! [`AudioMeterLevels::clear_clip`] with the strip's target.

use std::fmt;

use crate::ports::audio_engine::{MeterTarget, MAX_METER_CHANNELS};

/// How long the peak hold stays at a peak, in seconds of audio.
pub const METER_HOLD_SECONDS: f32 = 1.5;

/// How fast the peak, and an expired peak hold, fall back.
pub const METER_FALL_DB_PER_SECOND: f32 = 24.0;

/// Time constant of the RMS window, in seconds of audio.
pub const METER_RMS_SECONDS: f32 = 0.3;

/// What one meter shows at the end of the last block the engine
/// measured. Levels are in dBFS; negative infinity is digital silence
/// (or a level more than 200 dB under full scale).
///
/// The channels of one reading are read one after the other while the
/// mixer may write the next block, so two channels may come from two
/// consecutive blocks (10 ms apart). Channels past [`Self::channels`]
/// are negative infinity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeterLevels {
    /// What is measured.
    pub target: MeterTarget,
    /// Channels in use in the arrays below, in the node's output layout
    /// (2 for stereo: left, then right).
    pub channels: u8,
    /// Falling peak level per channel.
    pub peak_dbfs: [f32; MAX_METER_CHANNELS],
    /// Peak hold per channel; never under [`Self::peak_dbfs`].
    pub hold_dbfs: [f32; MAX_METER_CHANNELS],
    /// RMS level per channel over [`METER_RMS_SECONDS`].
    pub rms_dbfs: [f32; MAX_METER_CHANNELS],
    /// One bit per channel (bit 0 for the first) that reached full scale
    /// since its clip was last cleared.
    pub clip_mask: u8,
    /// Blocks measured since the meter started on this target. A value
    /// that stops moving means the node is no longer rendered.
    pub blocks: u64,
}

impl MeterLevels {
    /// Whether any channel's clip is latched: the strip's clipping
    /// indicator.
    #[must_use]
    pub fn clipped(&self) -> bool {
        self.clip_mask != 0
    }

    /// Whether channel `channel`'s clip is latched.
    #[must_use]
    pub fn channel_clipped(&self, channel: usize) -> bool {
        channel < 8 && self.clip_mask & (1 << channel) != 0
    }
}

/// Lock-free reader of the engine's live meter levels. The engine writes
/// them on the mixer thread; reading never blocks it.
pub trait AudioMeterLevels: Send + Sync + fmt::Debug {
    /// Replace the content of `out` with the levels of every active
    /// meter. Reuse `out` between calls to avoid allocating. Reading does
    /// not change what other readers see.
    fn levels(&self, out: &mut Vec<MeterLevels>);

    /// Clear the clip latch of the meter of `target`, for every reader.
    /// Returns whether such a meter is active. A sample at full scale in
    /// a block that runs at the same time may latch it again.
    fn clear_clip(&self, target: MeterTarget) -> bool;

    /// Clear the clip latch of every meter.
    fn clear_all_clips(&self);
}

/// No meters: for a program without an audio engine, and for tests.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoMeterLevels;

impl AudioMeterLevels for NoMeterLevels {
    fn levels(&self, out: &mut Vec<MeterLevels>) {
        out.clear();
    }

    fn clear_clip(&self, _target: MeterTarget) -> bool {
        false
    }

    fn clear_all_clips(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clip_mask_names_its_channels() {
        let mut levels = MeterLevels {
            target: MeterTarget::Master,
            channels: 2,
            peak_dbfs: [f32::NEG_INFINITY; MAX_METER_CHANNELS],
            hold_dbfs: [f32::NEG_INFINITY; MAX_METER_CHANNELS],
            rms_dbfs: [f32::NEG_INFINITY; MAX_METER_CHANNELS],
            clip_mask: 0,
            blocks: 0,
        };
        assert!(!levels.clipped());
        levels.clip_mask = 0b10;
        assert!(levels.clipped());
        assert!(!levels.channel_clipped(0));
        assert!(levels.channel_clipped(1));
        assert!(!levels.channel_clipped(9));
    }

    #[test]
    fn no_meters_read_nothing() {
        let mut out = Vec::new();
        NoMeterLevels.levels(&mut out);
        assert_eq!(out.len(), 0);
        assert!(!NoMeterLevels.clear_clip(MeterTarget::Master));
    }
}
