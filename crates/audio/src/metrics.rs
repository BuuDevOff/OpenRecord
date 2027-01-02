//! Lock-free counters shared between the real-time threads and the
//! control thread.
//!
//! Every counter is an `AtomicU64` written with relaxed ordering by one
//! thread kind (device thread, mixer thread or tap pump) and read by the
//! control thread for snapshots and logs. Nothing here allocates after
//! construction.

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicU8, Ordering};

use openrecord_application::ports::audio::StreamEnd;
use openrecord_application::ports::audio_engine::{MixerMetrics, SourceSyncMetrics};

/// Add `n` to a counter.
#[inline]
pub(crate) fn bump(counter: &AtomicU64, n: u64) {
    counter.fetch_add(n, Ordering::Relaxed);
}

/// Read a counter.
#[inline]
pub(crate) fn read(counter: &AtomicU64) -> u64 {
    counter.load(Ordering::Relaxed)
}

/// Store an `f64` gauge as its bits.
#[inline]
pub(crate) fn store_f64(gauge: &AtomicU64, value: f64) {
    gauge.store(value.to_bits(), Ordering::Relaxed);
}

/// Read an `f64` gauge.
#[inline]
pub(crate) fn read_f64(gauge: &AtomicU64) -> f64 {
    f64::from_bits(gauge.load(Ordering::Relaxed))
}

/// Counters of one source, kept across reopens of its stream.
#[derive(Debug, Default)]
pub struct SourceCounters {
    /// Packets accepted by the sink (device thread).
    pub packets: AtomicU64,
    /// Frames accepted by the sink.
    pub frames: AtomicU64,
    /// Frames dropped by the sink because a ring was full.
    pub overrun_frames: AtomicU64,
    /// Packets whose channel count did not match the stream (dropped).
    pub malformed_packets: AtomicU64,
    /// Packets flagged as a discontinuity.
    pub discontinuities: AtomicU64,
    /// Packets with an invalid timestamp.
    pub timestamp_errors: AtomicU64,
    /// Packets flagged silent.
    pub silent_packets: AtomicU64,
    /// Blocks where an anchored capture source ran dry (mixer thread).
    pub underrun_blocks: AtomicU64,
    /// Silent blocks of an idle loopback source.
    pub idle_blocks: AtomicU64,
    /// Re-anchors of a loopback source after it was idle.
    pub idle_resumes: AtomicU64,
    /// Frames of silence inserted for device position jumps.
    pub gap_frames: AtomicU64,
    /// Hard re-alignments.
    pub resyncs: AtomicU64,
    /// Frames discarded while aligning to the block timeline.
    pub skipped_frames: AtomicU64,
    /// Drift correction state of the current stream (ADR-0020), written
    /// by the mixer thread.
    pub sync: SyncGauges,
}

/// Drift-correction gauges of one source (ADR-0020). `f64` values are
/// stored as their bits.
#[derive(Debug, Default)]
pub struct SyncGauges {
    /// Whether the current stream's read rate follows the media clock.
    pub corrected: AtomicBool,
    /// Whether [`Self::drift_ppm`] holds an estimate.
    pub drift_known: AtomicBool,
    /// Estimated device drift, in ppm.
    pub drift_ppm: AtomicU64,
    /// Read rate applied, relative to nominal, in ppm.
    pub correction_ppm: AtomicU64,
    /// Phase error of the last steered block, in nanoseconds.
    pub phase_error_ns: AtomicI64,
    /// Whether that block was one of the computer's own sound.
    pub desktop_steered: AtomicBool,
    /// Whether [`Self::fit_residual_ns`] holds a value.
    pub residual_known: AtomicBool,
    /// RMS distance of the averaged timestamps from the fit, in ns.
    pub fit_residual_ns: AtomicU64,
    /// Blocks whose read rate hit the clamp.
    pub clamped_blocks: AtomicU64,
    /// Timestamps left out as outliers.
    pub timing_outliers: AtomicU64,
    /// Restarts of the estimation window.
    pub estimator_restarts: AtomicU64,
}

impl SyncGauges {
    /// Snapshot for [`SourceMetrics`](openrecord_application::ports::audio_engine::SourceMetrics).
    pub fn snapshot(&self) -> SourceSyncMetrics {
        let known = |flag: &AtomicBool| flag.load(Ordering::Relaxed);
        #[allow(clippy::cast_precision_loss)]
        let phase_error_us = self.phase_error_ns.load(Ordering::Relaxed) as f64 / 1e3;
        SourceSyncMetrics {
            corrected: known(&self.corrected),
            drift_ppm: known(&self.drift_known).then(|| read_f64(&self.drift_ppm)),
            correction_ppm: read_f64(&self.correction_ppm),
            phase_error_us,
            desktop_lag_us: known(&self.desktop_steered).then_some(phase_error_us),
            fit_residual_us: known(&self.residual_known)
                .then(|| read_f64(&self.fit_residual_ns) / 1e3),
            clamped_blocks: read(&self.clamped_blocks),
            timing_outliers: read(&self.timing_outliers),
            estimator_restarts: read(&self.estimator_restarts),
        }
    }
}

/// End state of one device stream, written once by its sink on the
/// device thread.
#[derive(Debug, Default)]
pub struct StreamEndFlag {
    state: AtomicU8,
    code: AtomicU64,
}

impl StreamEndFlag {
    const RUNNING: u8 = 0;
    const STOPPED: u8 = 1;
    const LOST: u8 = 2;
    const FAILED: u8 = 3;

    /// Record how the stream ended.
    pub fn set(&self, end: StreamEnd) {
        let state = match end {
            StreamEnd::Stopped => Self::STOPPED,
            StreamEnd::DeviceLost => Self::LOST,
            StreamEnd::Failed(code) => {
                // Bit-preserving: the code is a platform HRESULT-like i32.
                self.code
                    .store(u64::from(code.cast_unsigned()), Ordering::Relaxed);
                Self::FAILED
            }
        };
        self.state.store(state, Ordering::Release);
    }

    /// How the stream ended, if it did.
    pub fn get(&self) -> Option<StreamEnd> {
        match self.state.load(Ordering::Acquire) {
            Self::RUNNING => None,
            Self::STOPPED => Some(StreamEnd::Stopped),
            Self::LOST => Some(StreamEnd::DeviceLost),
            _ => {
                let raw = u32::try_from(self.code.load(Ordering::Relaxed)).unwrap_or(0);
                Some(StreamEnd::Failed(raw.cast_signed()))
            }
        }
    }
}

/// Counters of the mixer thread.
#[derive(Debug, Default)]
pub struct MixerCounters {
    /// Blocks produced.
    pub blocks: AtomicU64,
    /// Blocks produced more than one block period after their deadline.
    pub late_blocks: AtomicU64,
    /// Worst lateness, in microseconds.
    pub max_late_us: AtomicU64,
    /// Whether the mixer thread runs with real-time priority.
    pub realtime: AtomicBool,
    /// Commands applied.
    pub commands: AtomicU64,
    /// Retired objects held back because the garbage ring was full.
    pub garbage_deferred: AtomicU64,
    /// Retired objects leaked instead of freed on the mixer thread.
    pub garbage_leaked: AtomicU64,
}

impl MixerCounters {
    /// Snapshot.
    pub fn snapshot(&self) -> MixerMetrics {
        MixerMetrics {
            blocks: read(&self.blocks),
            late_blocks: read(&self.late_blocks),
            max_late_us: read(&self.max_late_us),
            realtime: self.realtime.load(Ordering::Relaxed),
            commands: read(&self.commands),
            garbage_deferred: read(&self.garbage_deferred),
            garbage_leaked: read(&self.garbage_leaked),
        }
    }
}

/// State of the mix graph, written by the mixer at each swap.
#[derive(Debug, Default)]
pub struct GraphCounters {
    /// Generation of the graph the mixer runs.
    pub applied_generation: AtomicU64,
    /// First block pts rendered with it.
    pub applied_pts: AtomicI64,
    /// Swaps applied.
    pub swaps: AtomicU64,
    /// Nodes of the running graph.
    pub nodes: AtomicU64,
    /// Connections of the running graph, ghosts included.
    pub connections: AtomicU64,
    /// Bytes of the running graph.
    pub bytes: AtomicU64,
}

/// Counters of one tap.
#[derive(Debug, Default)]
pub struct TapCounters {
    /// Frames sent on the channel (tap pump).
    pub frames_delivered: AtomicU64,
    /// Blocks the mixer could not write (mixer thread).
    pub overflow_blocks: AtomicU64,
    /// Blocks the mixer wrote to the long ring because the reader was
    /// late (mixer thread, ADR-0484). None is lost by it.
    pub spilled_blocks: AtomicU64,
    /// Silent blocks the pump inserted to cover overflows.
    pub filled_blocks: AtomicU64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_end_flag_round_trips_every_end() {
        let flag = StreamEndFlag::default();
        assert_eq!(flag.get(), None);
        for end in [
            StreamEnd::Stopped,
            StreamEnd::DeviceLost,
            StreamEnd::Failed(-2_004_287_484),
            StreamEnd::Failed(7),
        ] {
            flag.set(end);
            assert_eq!(flag.get(), Some(end));
        }
    }
}
