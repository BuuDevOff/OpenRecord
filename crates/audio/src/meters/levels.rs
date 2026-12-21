//! Meter ballistics run on the mixer thread, and their lock-free reader
//! (TASK.md 6.1q, 6.5).
//!
//! Each channel of a [`MeterSlot`](super::MeterSlot) keeps a falling peak,
//! a peak hold and an exponential mean square, advanced once per block
//! by [`MeterBank::write`](super::MeterBank::write) in sample time, and a
//! clip latch per slot. The mixer thread is the only writer of the
//! ballistics; the only thing a reader writes is the clip latch, which it
//! clears with an atomic store. Readers see the state at the end of the
//! last block written. Nothing here allocates, locks or blocks.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;

use openrecord_application::ports::audio_engine::{MeterTarget, MAX_METER_CHANNELS};
use openrecord_application::ports::audio_meters::{
    AudioMeterLevels, MeterLevels, METER_FALL_DB_PER_SECOND, METER_HOLD_SECONDS, METER_RMS_SECONDS,
};

use super::{decode, MeterBank};
use crate::config::SAMPLE_RATE;

/// Levels under this are digital silence, so that a level falling from
/// a peak reaches negative infinity in finite time.
const FLOOR_DB: f32 = -200.0;

/// Mean squares under this (-200 dB) are silence.
const FLOOR_MEAN_SQUARE: f64 = 1e-20;

/// Frames the peak hold stays at a peak.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
const HOLD_FRAMES: u32 = (METER_HOLD_SECONDS * SAMPLE_RATE as f32) as u32;

/// The ballistics of one channel. Written by the mixer thread only.
#[derive(Debug)]
pub(super) struct Ballistics {
    /// Falling peak, dBFS as `f32` bits.
    peak: AtomicU32,
    /// Peak hold, dBFS as `f32` bits.
    hold: AtomicU32,
    /// Frames since the hold was set, saturating.
    hold_age: AtomicU32,
    /// Exponential mean square, linear, as `f64` bits.
    mean_square: AtomicU64,
}

impl Default for Ballistics {
    fn default() -> Self {
        Self {
            peak: AtomicU32::new(f32::NEG_INFINITY.to_bits()),
            hold: AtomicU32::new(f32::NEG_INFINITY.to_bits()),
            hold_age: AtomicU32::new(0),
            mean_square: AtomicU64::new(0),
        }
    }
}

/// `linear` in dBFS, negative infinity for 0.
fn amplitude_db(linear: f32) -> f32 {
    if linear > 0.0 {
        20.0 * linear.log10()
    } else {
        f32::NEG_INFINITY
    }
}

fn floored(db: f32) -> f32 {
    if db < FLOOR_DB {
        f32::NEG_INFINITY
    } else {
        db
    }
}

impl Ballistics {
    /// Back to silence (control thread, slot not written).
    pub(super) fn reset(&self) {
        self.peak
            .store(f32::NEG_INFINITY.to_bits(), Ordering::Relaxed);
        self.hold
            .store(f32::NEG_INFINITY.to_bits(), Ordering::Relaxed);
        self.hold_age.store(0, Ordering::Relaxed);
        self.mean_square.store(0, Ordering::Relaxed);
    }

    /// Advance by one block of `frames` frames whose highest magnitude is
    /// `peak` (linear, finite or not) and whose mean square is
    /// `mean_square` (`None` when it was not finite). Mixer thread.
    pub(super) fn update(&self, peak: f32, mean_square: Option<f64>, frames: usize) {
        let frames = u32::try_from(frames).unwrap_or(u32::MAX);
        #[allow(clippy::cast_precision_loss)]
        let seconds = frames as f32 / SAMPLE_RATE as f32;
        let fall = METER_FALL_DB_PER_SECOND * seconds;
        // A non-finite block (infinite samples) leaves the levels where
        // they are; its clip is latched by the caller.
        let block_db = if peak.is_finite() {
            amplitude_db(peak)
        } else {
            f32::NEG_INFINITY
        };

        let previous = f32::from_bits(self.peak.load(Ordering::Relaxed));
        let level = floored((previous - fall).max(block_db));
        self.peak.store(level.to_bits(), Ordering::Relaxed);

        let mut hold = f32::from_bits(self.hold.load(Ordering::Relaxed));
        let mut age = self.hold_age.load(Ordering::Relaxed);
        if level >= hold {
            hold = level;
            age = 0;
        } else {
            let before = age.max(HOLD_FRAMES);
            age = age.saturating_add(frames);
            if age > HOLD_FRAMES {
                // Only the part of the block past the hold time falls.
                #[allow(clippy::cast_precision_loss)]
                let falling = (age - before) as f32 / SAMPLE_RATE as f32;
                hold -= METER_FALL_DB_PER_SECOND * falling;
            }
            hold = floored(hold.max(level));
        }
        self.hold.store(hold.to_bits(), Ordering::Relaxed);
        self.hold_age.store(age, Ordering::Relaxed);

        if let Some(block) = mean_square {
            let mut current = f64::from_bits(self.mean_square.load(Ordering::Relaxed));
            let tau = f64::from(METER_RMS_SECONDS) * f64::from(SAMPLE_RATE);
            let alpha = 1.0 - (-f64::from(frames) / tau).exp();
            current += (block - current) * alpha;
            if current < FLOOR_MEAN_SQUARE {
                current = 0.0;
            }
            self.mean_square.store(current.to_bits(), Ordering::Relaxed);
        }
    }

    fn peak_db(&self) -> f32 {
        f32::from_bits(self.peak.load(Ordering::Relaxed))
    }

    fn hold_db(&self) -> f32 {
        f32::from_bits(self.hold.load(Ordering::Relaxed))
    }

    fn rms_db(&self) -> f32 {
        let mean_square = f64::from_bits(self.mean_square.load(Ordering::Relaxed));
        if mean_square > 0.0 {
            #[allow(clippy::cast_possible_truncation)]
            let db = (10.0 * mean_square.log10()) as f32;
            db
        } else {
            f32::NEG_INFINITY
        }
    }
}

/// Reads the live levels of a [`MeterBank`]: the engine's
/// [`AudioMeterLevels`]. Holds no state of its own, so every reader sees
/// the same levels and any number of them may read at once.
#[derive(Debug, Clone)]
pub struct MeterLevelsReader {
    bank: Arc<MeterBank>,
}

impl MeterLevelsReader {
    /// A reader of `bank`.
    #[must_use]
    pub fn new(bank: Arc<MeterBank>) -> Self {
        Self { bank }
    }
}

impl AudioMeterLevels for MeterLevelsReader {
    fn levels(&self, out: &mut Vec<MeterLevels>) {
        out.clear();
        for meter in &self.bank.slots {
            if !meter.active.load(Ordering::Acquire) {
                continue;
            }
            let blocks = meter.blocks.load(Ordering::Acquire);
            let channels =
                (meter.channels.load(Ordering::Relaxed) as usize).min(MAX_METER_CHANNELS);
            let mut levels = MeterLevels {
                target: decode(
                    meter.kind.load(Ordering::Relaxed),
                    meter.id.load(Ordering::Relaxed),
                ),
                channels: u8::try_from(channels).unwrap_or(0),
                peak_dbfs: [f32::NEG_INFINITY; MAX_METER_CHANNELS],
                hold_dbfs: [f32::NEG_INFINITY; MAX_METER_CHANNELS],
                rms_dbfs: [f32::NEG_INFINITY; MAX_METER_CHANNELS],
                clip_mask: meter.clip_latch.load(Ordering::Relaxed),
                blocks,
            };
            for (channel, ballistics) in meter.ballistics.iter().enumerate().take(channels) {
                levels.peak_dbfs[channel] = ballistics.peak_db();
                levels.hold_dbfs[channel] = ballistics.hold_db().max(levels.peak_dbfs[channel]);
                levels.rms_dbfs[channel] = ballistics.rms_db();
            }
            out.push(levels);
        }
    }

    fn clear_clip(&self, target: MeterTarget) -> bool {
        let mut found = false;
        for meter in &self.bank.slots {
            if meter.active.load(Ordering::Acquire)
                && decode(
                    meter.kind.load(Ordering::Relaxed),
                    meter.id.load(Ordering::Relaxed),
                ) == target
            {
                meter.clip_latch.store(0, Ordering::Relaxed);
                found = true;
            }
        }
        found
    }

    fn clear_all_clips(&self) {
        for meter in &self.bank.slots {
            meter.clip_latch.store(0, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::audio_engine::{AudioMeterSource, SourceKey};
    use openrecord_domain::ids::AudioTrackId;

    use super::*;
    use crate::meters::MeterReader;
    use crate::testing::signal::sine;

    const FRAMES: usize = 480;
    /// What the peak and an expired hold fall in one block, in dB.
    const FALL_PER_BLOCK: f32 = METER_FALL_DB_PER_SECOND * 0.01;
    /// −6.0206 dBFS.
    fn half_db() -> f32 {
        20.0 * 0.5_f32.log10()
    }

    fn planar(left: &[f32], right: &[f32]) -> Vec<f32> {
        left.iter().chain(right).copied().collect()
    }

    fn bank(target: MeterTarget) -> (Arc<MeterBank>, MeterLevelsReader) {
        let bank = Arc::new(MeterBank::new(2));
        bank.activate(1, target, 2);
        let reader = MeterLevelsReader::new(Arc::clone(&bank));
        (bank, reader)
    }

    fn levels_of(reader: &MeterLevelsReader) -> MeterLevels {
        let mut out = Vec::new();
        reader.levels(&mut out);
        assert_eq!(out.len(), 1, "{out:?}");
        out[0]
    }

    fn close(actual: f32, expected: f32, tolerance: f32) -> bool {
        (actual - expected).abs() <= tolerance
    }

    #[test]
    fn a_sine_reads_its_peak_and_rms_on_each_channel() {
        let (bank, reader) = bank(MeterTarget::Master);
        // Left: −6 dBFS 1 kHz sine; right: −12 dBFS 440 Hz sine. 480
        // frames hold whole periods of 1 kHz, so each block's RMS is
        // exact; 440 Hz is not, and still settles within 0.01 dB.
        let left = sine(1000.0, 0.5, 48_000, 3 * 48_000);
        let right = sine(440.0, 0.25, 48_000, 3 * 48_000);
        for (l, r) in left
            .as_chunks::<FRAMES>()
            .0
            .iter()
            .zip(right.as_chunks::<FRAMES>().0)
        {
            bank.write(1, &planar(l, r), 2, FRAMES);
        }
        let levels = levels_of(&reader);
        assert_eq!(levels.target, MeterTarget::Master);
        assert_eq!(levels.channels, 2);
        assert_eq!(levels.blocks, 300);
        assert!(close(levels.peak_dbfs[0], half_db(), 0.01), "{levels:?}");
        assert!(close(levels.hold_dbfs[0], half_db(), 0.01), "{levels:?}");
        // RMS of a sine: amplitude / √2, −3.0103 dB under its peak.
        assert!(
            close(levels.rms_dbfs[0], half_db() - 3.0103, 0.01),
            "{levels:?}"
        );
        assert!(
            close(levels.peak_dbfs[1], 2.0 * half_db(), 0.01),
            "{levels:?}"
        );
        assert!(
            close(levels.rms_dbfs[1], 2.0 * half_db() - 3.0103, 0.01),
            "{levels:?}"
        );
        assert_eq!(levels.clip_mask, 0);
        assert_eq!(levels.peak_dbfs[2], f32::NEG_INFINITY);
    }

    #[test]
    fn a_silent_channel_stays_at_minus_infinity_next_to_a_loud_one() {
        let (bank, reader) = bank(MeterTarget::Track(AudioTrackId::from_raw(1)));
        let silence = [0.0_f32; FRAMES];
        // 3 s: ten time constants of the RMS window.
        for _ in 0..300 {
            bank.write(1, &planar(&[1.5; FRAMES], &silence), 2, FRAMES);
        }
        let levels = levels_of(&reader);
        assert!(close(levels.peak_dbfs[0], 20.0 * 1.5_f32.log10(), 1e-4));
        assert!(close(levels.rms_dbfs[0], 20.0 * 1.5_f32.log10(), 1e-3));
        assert_eq!(levels.peak_dbfs[1], f32::NEG_INFINITY);
        assert_eq!(levels.hold_dbfs[1], f32::NEG_INFINITY);
        assert_eq!(levels.rms_dbfs[1], f32::NEG_INFINITY);
        // Only the left channel clipped.
        assert_eq!(levels.clip_mask, 0b01);
    }

    #[test]
    fn the_hold_stays_for_its_time_then_falls_at_the_peak_rate() {
        let (bank, reader) = bank(MeterTarget::Master);
        let silence = [0.0_f32; 2 * FRAMES];
        bank.write(1, &[0.5; 2 * FRAMES], 2, FRAMES);
        let peak = half_db();
        let hold_blocks = 150; // 1.5 s of 10 ms blocks.
        for block in 1..=400 {
            bank.write(1, &silence, 2, FRAMES);
            let levels = levels_of(&reader);
            #[allow(clippy::cast_precision_loss)]
            let fallen = peak - FALL_PER_BLOCK * block as f32;
            let expected_peak = if fallen < FLOOR_DB {
                f32::NEG_INFINITY
            } else {
                fallen
            };
            let expected_hold = if block <= hold_blocks {
                peak
            } else {
                #[allow(clippy::cast_precision_loss)]
                let held = peak - FALL_PER_BLOCK * (block - hold_blocks) as f32;
                held
            };
            for channel in 0..2 {
                let (p, h) = (levels.peak_dbfs[channel], levels.hold_dbfs[channel]);
                assert!(
                    (p.is_infinite() && expected_peak.is_infinite())
                        || close(p, expected_peak, 1e-3),
                    "block {block}: peak {p}, expected {expected_peak}"
                );
                assert!(
                    close(h, expected_hold, 1e-3),
                    "block {block}: hold {h}, expected {expected_hold}"
                );
                assert!(h >= p);
            }
            // The RMS window: the loud block raised the mean square to
            // 0.25·(1 − e^(−480/14400)); 30 silent blocks (0.3 s, one
            // time constant) divide it by e, 4.343 dB.
            if block == 30 {
                let first = 0.25 * (1.0 - (-480.0_f64 / 14_400.0).exp());
                #[allow(clippy::cast_possible_truncation)]
                let expected = (10.0 * (first / std::f64::consts::E).log10()) as f32;
                let rms = levels.rms_dbfs[0];
                assert!(close(rms, expected, 1e-3), "rms {rms}, expected {expected}");
            }
        }
        // 250 blocks past the hold time, the hold has fallen 60 dB. A
        // new peak above it lifts it at once.
        let levels = levels_of(&reader);
        assert!(close(levels.hold_dbfs[0], peak - 60.0, 1e-3), "{levels:?}");
        bank.write(1, &[0.01; 2 * FRAMES], 2, FRAMES);
        let levels = levels_of(&reader);
        assert!(close(levels.peak_dbfs[0], -40.0, 1e-3), "{levels:?}");
        assert!(close(levels.hold_dbfs[0], -40.0, 1e-3), "{levels:?}");
    }

    #[test]
    fn the_peak_rises_at_once_and_a_higher_peak_restarts_the_hold() {
        let (bank, reader) = bank(MeterTarget::Master);
        let silence = [0.0_f32; 2 * FRAMES];
        bank.write(1, &[0.25; 2 * FRAMES], 2, FRAMES);
        for _ in 0..100 {
            bank.write(1, &silence, 2, FRAMES);
        }
        bank.write(1, &[0.5; 2 * FRAMES], 2, FRAMES);
        let levels = levels_of(&reader);
        assert!(close(levels.peak_dbfs[0], half_db(), 1e-4));
        assert!(close(levels.hold_dbfs[0], half_db(), 1e-4));
        // The new hold lasts its full time from the new peak.
        for _ in 0..150 {
            bank.write(1, &silence, 2, FRAMES);
        }
        assert!(close(levels_of(&reader).hold_dbfs[0], half_db(), 1e-4));
        bank.write(1, &silence, 2, FRAMES);
        assert!(close(
            levels_of(&reader).hold_dbfs[0],
            half_db() - FALL_PER_BLOCK,
            1e-3
        ));
    }

    #[test]
    fn a_clip_stays_latched_until_cleared_for_every_reader() {
        let (bank, reader) = bank(MeterTarget::Source(SourceKey(4)));
        let other = MeterLevelsReader::new(Arc::clone(&bank));
        let mut right = [0.1_f32; FRAMES];
        right[17] = -1.0;
        bank.write(1, &planar(&[0.1; FRAMES], &right), 2, FRAMES);
        for _ in 0..500 {
            bank.write(1, &[0.1; 2 * FRAMES], 2, FRAMES);
        }
        let levels = levels_of(&reader);
        assert!(levels.clipped());
        assert!(!levels.channel_clipped(0));
        assert!(levels.channel_clipped(1));
        // Reading clears nothing; the counting reader does not either.
        let mut readings = Vec::new();
        MeterReader::new(Arc::clone(&bank)).read(&mut readings);
        assert_eq!(levels_of(&other).clip_mask, 0b10);

        assert!(!reader.clear_clip(MeterTarget::Master));
        assert_eq!(levels_of(&other).clip_mask, 0b10);
        assert!(reader.clear_clip(MeterTarget::Source(SourceKey(4))));
        assert_eq!(levels_of(&other).clip_mask, 0);

        bank.write(1, &[1.0; 2 * FRAMES], 2, FRAMES);
        assert_eq!(levels_of(&reader).clip_mask, 0b11);
        other.clear_all_clips();
        assert_eq!(levels_of(&reader).clip_mask, 0);
    }

    #[test]
    fn a_reused_slot_starts_from_silence_and_an_inactive_one_is_not_read() {
        let (bank, reader) = bank(MeterTarget::Master);
        bank.write(1, &[2.0; 2 * FRAMES], 2, FRAMES);
        bank.deactivate(1);
        let mut out = Vec::new();
        reader.levels(&mut out);
        assert_eq!(out.len(), 0);
        assert!(!reader.clear_clip(MeterTarget::Master));
        bank.activate(1, MeterTarget::Track(AudioTrackId::from_raw(2)), 1);
        let levels = levels_of(&reader);
        assert_eq!(levels.channels, 1);
        assert_eq!(levels.blocks, 0);
        assert_eq!(levels.clip_mask, 0);
        assert_eq!(levels.peak_dbfs[0], f32::NEG_INFINITY);
        assert_eq!(levels.hold_dbfs[0], f32::NEG_INFINITY);
        assert_eq!(levels.rms_dbfs[0], f32::NEG_INFINITY);
    }

    #[test]
    fn non_finite_samples_latch_the_clip_and_leave_the_levels_finite() {
        let (bank, reader) = bank(MeterTarget::Master);
        bank.write(1, &[0.5; 2 * FRAMES], 2, FRAMES);
        let mut block = [0.5_f32; 2 * FRAMES];
        block[3] = f32::INFINITY;
        block[FRAMES + 3] = f32::NAN;
        bank.write(1, &block, 2, FRAMES);
        let levels = levels_of(&reader);
        // The infinite sample clips the left channel; NaN is skipped.
        assert_eq!(levels.clip_mask, 0b01);
        for channel in 0..2 {
            assert!(levels.peak_dbfs[channel].is_finite(), "{levels:?}");
            assert!(levels.hold_dbfs[channel].is_finite(), "{levels:?}");
            assert!(!levels.rms_dbfs[channel].is_nan(), "{levels:?}");
        }
        assert!(close(levels.peak_dbfs[1], half_db(), 1e-4));
    }
}
