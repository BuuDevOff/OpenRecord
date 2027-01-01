//! Counts of the data a pipeline moves, per device (ADR-0128).
//!
//! The zero-copy path (ADR-0017) promises one GPU-to-GPU copy per captured
//! frame and no CPU round trip. These counters make that promise
//! measurable: every GPU copy, every upload from CPU memory and every
//! readback to CPU memory that goes through `openrecord-gpu` is counted
//! on the device that ran it, with its bytes and, for the two CPU
//! transfers, the wall time the calling thread spent on it. The CPU
//! fallback paths that run outside a shared device (the capture's own
//! readback device) keep a [`TransferCounters`] of their own.
//!
//! Recording takes no lock: each figure is one relaxed atomic add.
//! Snapshots are therefore not atomic across fields; a reader that races
//! a recorder may see a count without its bytes for one snapshot.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// Running totals of transfers, updated by the code that moves data.
#[derive(Debug, Default)]
pub struct TransferCounters {
    gpu_copies: AtomicU64,
    gpu_copy_bytes: AtomicU64,
    uploads: AtomicU64,
    upload_bytes: AtomicU64,
    upload_nanos: AtomicU64,
    readbacks: AtomicU64,
    readback_bytes: AtomicU64,
    readback_nanos: AtomicU64,
    shown_readbacks: AtomicU64,
    shown_readback_bytes: AtomicU64,
    shown_readback_nanos: AtomicU64,
}

impl TransferCounters {
    /// Empty counters.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// One copy between two textures of the GPU, of `bytes` bytes.
    pub fn record_gpu_copy(&self, bytes: u64) {
        add(&self.gpu_copies, 1);
        add(&self.gpu_copy_bytes, bytes);
    }

    /// One upload of `bytes` bytes from CPU memory into a texture, which
    /// took the calling thread `elapsed`.
    pub fn record_upload(&self, bytes: u64, elapsed: Duration) {
        add(&self.uploads, 1);
        add(&self.upload_bytes, bytes);
        add(&self.upload_nanos, nanos(elapsed));
    }

    /// One readback of `bytes` bytes from a texture into CPU memory, which
    /// took the calling thread `elapsed`, waiting for the GPU included.
    pub fn record_readback(&self, bytes: u64, elapsed: Duration) {
        add(&self.readbacks, 1);
        add(&self.readback_bytes, bytes);
        add(&self.readback_nanos, nanos(elapsed));
    }

    /// One readback of the `bytes` bytes of a picture a preview shows,
    /// which took the calling thread `elapsed`. A preview reads its own
    /// small picture back by design (ADR-0030, ADR-0355); it is counted
    /// apart, so a pipeline that shares the previews' device (ADR-0475)
    /// still answers for its own transfers only.
    pub fn record_shown_readback(&self, bytes: u64, elapsed: Duration) {
        add(&self.shown_readbacks, 1);
        add(&self.shown_readback_bytes, bytes);
        add(&self.shown_readback_nanos, nanos(elapsed));
    }

    /// The totals so far.
    #[must_use]
    pub fn snapshot(&self) -> TransferStats {
        let load = |counter: &AtomicU64| counter.load(Ordering::Relaxed);
        TransferStats {
            gpu_copies: load(&self.gpu_copies),
            gpu_copy_bytes: load(&self.gpu_copy_bytes),
            uploads: load(&self.uploads),
            upload_bytes: load(&self.upload_bytes),
            upload_time: Duration::from_nanos(load(&self.upload_nanos)),
            readbacks: load(&self.readbacks),
            readback_bytes: load(&self.readback_bytes),
            readback_time: Duration::from_nanos(load(&self.readback_nanos)),
            shown_readbacks: load(&self.shown_readbacks),
            shown_readback_bytes: load(&self.shown_readback_bytes),
            shown_readback_time: Duration::from_nanos(load(&self.shown_readback_nanos)),
        }
    }
}

/// Saturating add: a counter that reaches `u64::MAX` stays there.
fn add(counter: &AtomicU64, value: u64) {
    // A failed update only means the counter is already saturated.
    let _ = counter.try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
        Some(current.saturating_add(value))
    });
}

fn nanos(elapsed: Duration) -> u64 {
    u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX)
}

/// A snapshot of [`TransferCounters`], or the difference of two.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TransferStats {
    /// Copies between two textures of the GPU.
    pub gpu_copies: u64,
    /// Bytes those copies moved, as the textures' formats lay them out
    /// (0 for a format this crate does not size).
    pub gpu_copy_bytes: u64,
    /// Uploads from CPU memory into a texture.
    pub uploads: u64,
    /// Bytes uploaded.
    pub upload_bytes: u64,
    /// Wall time the uploading threads spent on them.
    pub upload_time: Duration,
    /// Readbacks from a texture into CPU memory.
    pub readbacks: u64,
    /// Bytes copied into CPU memory: a whole staging texture, row padding
    /// included.
    pub readback_bytes: u64,
    /// Wall time the reading threads spent on them, waiting for the GPU
    /// included.
    pub readback_time: Duration,
    /// Readbacks of the pictures previews show: not a pipeline's, and not
    /// among [`readbacks`](Self::readbacks).
    pub shown_readbacks: u64,
    /// Bytes of those pictures: the pixel rows, without padding.
    pub shown_readback_bytes: u64,
    /// Wall time the previews' threads spent reading them.
    pub shown_readback_time: Duration,
}

impl TransferStats {
    /// What happened between `earlier` and `self`, two snapshots of the
    /// same counters. Saturates at zero when `earlier` is the later one.
    #[must_use]
    pub fn since(&self, earlier: &Self) -> Self {
        Self {
            gpu_copies: self.gpu_copies.saturating_sub(earlier.gpu_copies),
            gpu_copy_bytes: self.gpu_copy_bytes.saturating_sub(earlier.gpu_copy_bytes),
            uploads: self.uploads.saturating_sub(earlier.uploads),
            upload_bytes: self.upload_bytes.saturating_sub(earlier.upload_bytes),
            upload_time: self.upload_time.saturating_sub(earlier.upload_time),
            readbacks: self.readbacks.saturating_sub(earlier.readbacks),
            readback_bytes: self.readback_bytes.saturating_sub(earlier.readback_bytes),
            readback_time: self.readback_time.saturating_sub(earlier.readback_time),
            shown_readbacks: self.shown_readbacks.saturating_sub(earlier.shown_readbacks),
            shown_readback_bytes: self
                .shown_readback_bytes
                .saturating_sub(earlier.shown_readback_bytes),
            shown_readback_time: self
                .shown_readback_time
                .saturating_sub(earlier.shown_readback_time),
        }
    }

    /// Transfers that crossed between CPU and GPU memory, either way.
    #[must_use]
    pub fn cpu_transfers(&self) -> u64 {
        self.uploads.saturating_add(self.readbacks)
    }

    /// Bytes that crossed between CPU and GPU memory, either way.
    #[must_use]
    pub fn cpu_bytes(&self) -> u64 {
        self.upload_bytes.saturating_add(self.readback_bytes)
    }

    /// Whether nothing crossed between CPU and GPU memory: the zero-copy
    /// promise of ADR-0017. GPU copies are allowed, and the pictures the
    /// previews read back are not the pipeline's.
    #[must_use]
    pub fn is_zero_copy(&self) -> bool {
        self.cpu_transfers() == 0
    }

    /// The same figures divided by `frames`; `None` for no frame.
    #[must_use]
    pub fn per_frame(&self, frames: u64) -> Option<FrameTransfers> {
        if frames == 0 {
            return None;
        }
        #[allow(clippy::cast_precision_loss)] // Ratios for reports.
        let ratio = |value: u64| value as f64 / frames as f64;
        let cpu_nanos = nanos(self.upload_time.saturating_add(self.readback_time));
        Some(FrameTransfers {
            gpu_copies: ratio(self.gpu_copies),
            gpu_copy_bytes: ratio(self.gpu_copy_bytes),
            cpu_transfers: ratio(self.cpu_transfers()),
            cpu_bytes: ratio(self.cpu_bytes()),
            cpu_time: Duration::from_nanos(cpu_nanos / frames),
        })
    }
}

/// Transfers per frame over some run.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FrameTransfers {
    /// GPU-to-GPU copies per frame.
    pub gpu_copies: f64,
    /// Bytes those copies moved per frame.
    pub gpu_copy_bytes: f64,
    /// Uploads plus readbacks per frame.
    pub cpu_transfers: f64,
    /// Bytes uploaded plus read back per frame.
    pub cpu_bytes: f64,
    /// Mean wall time spent on uploads and readbacks per frame.
    pub cpu_time: Duration,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_preview_reads_back_is_counted_apart() {
        let counters = TransferCounters::new();
        let before = counters.snapshot();
        counters.record_gpu_copy(8);
        counters.record_shown_readback(288_000, Duration::from_micros(300));
        counters.record_shown_readback(288_000, Duration::from_micros(200));
        let run = counters.snapshot().since(&before);
        assert_eq!(
            (run.shown_readbacks, run.shown_readback_bytes),
            (2, 576_000)
        );
        assert_eq!(run.shown_readback_time, Duration::from_micros(500));
        assert_eq!(
            (run.readbacks, run.cpu_transfers(), run.cpu_bytes()),
            (0, 0, 0)
        );
        assert!(
            run.is_zero_copy(),
            "a preview's picture is not the pipeline's"
        );
        counters.record_readback(1, Duration::ZERO);
        assert!(!counters.snapshot().is_zero_copy());
    }

    #[test]
    fn counters_add_up_each_kind_of_transfer() {
        let counters = TransferCounters::new();
        assert_eq!(counters.snapshot(), TransferStats::default());
        assert!(counters.snapshot().is_zero_copy());

        counters.record_gpu_copy(100);
        counters.record_gpu_copy(50);
        let stats = counters.snapshot();
        assert_eq!((stats.gpu_copies, stats.gpu_copy_bytes), (2, 150));
        assert!(stats.is_zero_copy(), "GPU copies keep the path zero-copy");

        counters.record_upload(40, Duration::from_micros(3));
        counters.record_readback(64, Duration::from_micros(10));
        counters.record_readback(64, Duration::from_micros(20));
        let stats = counters.snapshot();
        assert_eq!(
            (stats.uploads, stats.upload_bytes, stats.upload_time),
            (1, 40, Duration::from_micros(3))
        );
        assert_eq!(
            (stats.readbacks, stats.readback_bytes, stats.readback_time),
            (2, 128, Duration::from_micros(30))
        );
        assert_eq!((stats.cpu_transfers(), stats.cpu_bytes()), (3, 168));
        assert!(!stats.is_zero_copy());
    }

    #[test]
    fn a_difference_keeps_only_what_happened_in_between() {
        let counters = TransferCounters::new();
        counters.record_upload(10, Duration::from_micros(1));
        let before = counters.snapshot();
        counters.record_gpu_copy(8);
        counters.record_gpu_copy(8);
        let delta = counters.snapshot().since(&before);
        assert_eq!(
            delta,
            TransferStats {
                gpu_copies: 2,
                gpu_copy_bytes: 16,
                ..TransferStats::default()
            }
        );
        // Swapped snapshots saturate instead of wrapping.
        assert_eq!(before.since(&counters.snapshot()).gpu_copies, 0);
    }

    #[test]
    fn per_frame_figures_divide_by_the_frames() {
        let stats = TransferStats {
            gpu_copies: 30,
            gpu_copy_bytes: 3_000,
            uploads: 3,
            upload_bytes: 300,
            upload_time: Duration::from_micros(30),
            readbacks: 6,
            readback_bytes: 600,
            readback_time: Duration::from_micros(60),
            ..TransferStats::default()
        };
        assert_eq!(stats.per_frame(0), None);
        let per_frame = stats.per_frame(30).unwrap();
        assert!((per_frame.gpu_copies - 1.0).abs() < f64::EPSILON);
        assert!((per_frame.gpu_copy_bytes - 100.0).abs() < f64::EPSILON);
        assert!((per_frame.cpu_transfers - 0.3).abs() < 1e-12);
        assert!((per_frame.cpu_bytes - 30.0).abs() < f64::EPSILON);
        assert_eq!(per_frame.cpu_time, Duration::from_micros(3));
    }

    #[test]
    fn saturated_counters_stay_at_the_maximum() {
        let counters = TransferCounters::new();
        counters.record_gpu_copy(u64::MAX);
        counters.record_gpu_copy(1);
        counters.record_readback(1, Duration::MAX);
        let stats = counters.snapshot();
        assert_eq!(stats.gpu_copy_bytes, u64::MAX);
        assert_eq!(stats.gpu_copies, 2);
        assert_eq!(stats.readback_time, Duration::from_nanos(u64::MAX));
    }
}
