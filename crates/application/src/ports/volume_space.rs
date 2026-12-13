//! Free space on the volume that holds a folder (ADR-0063, `TASK.md` 8.4
//! and 8.5).
//!
//! The probe reads the bytes this user may still write on the volume that
//! holds an output folder; [`SpaceThresholds`] turns them into a
//! [`SpaceLevel`] for the write rate of the outputs on that folder. What
//! to do at each level is
//! [`DiskSpaceGuard`](crate::services::disk_space_guard::DiskSpaceGuard)'s.

use std::path::Path;

use thiserror::Error;

const GIB: u64 = 1024 * 1024 * 1024;

/// Space on the volume that holds a folder, as this user may use it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VolumeSpace {
    /// Bytes this user can still write.
    pub available: u64,
    /// Size of the volume as this user sees it.
    pub total: u64,
}

/// Why free space could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum VolumeSpaceError {
    /// The folder or its drive is gone.
    #[error("The folder or its drive is not available.")]
    Unavailable,
    /// The system did not answer.
    #[error("Free space could not be read.")]
    Unreadable,
}

/// Reads free space.
pub trait VolumeSpaceProbe: Send + Sync {
    /// Space on the volume that holds `folder`. Reads the disk: call it
    /// from a background thread.
    fn space(&self, folder: &Path) -> Result<VolumeSpace, VolumeSpaceError>;
}

/// Low and critical levels, each the larger of a floor and a duration
/// of writing at the current rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SpaceThresholds {
    /// Space is low below this many bytes, whatever the rate.
    pub low_floor: u64,
    /// Space is low below this many seconds of writing.
    pub low_seconds: u32,
    /// Space is critical below this many bytes, whatever the rate.
    pub critical_floor: u64,
    /// Space is critical below this many seconds of writing.
    pub critical_seconds: u32,
}

impl SpaceThresholds {
    /// 4 GiB or 600 s; 1 GiB or 60 s. Proposed defaults until the fault
    /// injection of `TASK.md` 8.8 measures them.
    pub const DEFAULT: Self = Self {
        low_floor: 4 * GIB,
        low_seconds: 600,
        critical_floor: GIB,
        critical_seconds: 60,
    };

    /// Critical below low, in both terms.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.critical_floor < self.low_floor && self.critical_seconds < self.low_seconds
    }

    /// The level of `available` bytes for outputs writing
    /// `bytes_per_second` in total; saturating arithmetic. A level is
    /// reached strictly below its threshold.
    #[must_use]
    pub fn level(&self, available: u64, bytes_per_second: u64) -> SpaceLevel {
        let threshold = |floor: u64, seconds: u32| {
            floor.max(bytes_per_second.saturating_mul(u64::from(seconds)))
        };
        if available < threshold(self.critical_floor, self.critical_seconds) {
            SpaceLevel::Critical
        } else if available < threshold(self.low_floor, self.low_seconds) {
            SpaceLevel::Low
        } else {
            SpaceLevel::Ample
        }
    }
}

impl Default for SpaceThresholds {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// How much room is left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpaceLevel {
    /// Above the low threshold.
    Ample,
    /// Below the low threshold: warn the user.
    Low,
    /// Below the critical threshold: stop the outputs safely.
    Critical,
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1024 * 1024;

    #[test]
    fn the_defaults_are_valid_and_match_adr_0063() {
        let defaults = SpaceThresholds::default();
        assert_eq!(defaults, SpaceThresholds::DEFAULT);
        assert!(defaults.is_valid());
        assert_eq!(defaults.low_floor, 4 * GIB);
        assert_eq!(defaults.low_seconds, 600);
        assert_eq!(defaults.critical_floor, GIB);
        assert_eq!(defaults.critical_seconds, 60);
    }

    #[test]
    fn critical_must_be_below_low_in_both_terms() {
        let defaults = SpaceThresholds::DEFAULT;
        for invalid in [
            SpaceThresholds {
                critical_floor: defaults.low_floor,
                ..defaults
            },
            SpaceThresholds {
                critical_seconds: defaults.low_seconds,
                ..defaults
            },
            SpaceThresholds {
                critical_floor: 8 * GIB,
                ..defaults
            },
        ] {
            assert!(!invalid.is_valid(), "{invalid:?}");
        }
    }

    #[test]
    fn the_floor_applies_when_nothing_is_written() {
        let thresholds = SpaceThresholds::DEFAULT;
        assert_eq!(thresholds.level(4 * GIB, 0), SpaceLevel::Ample);
        assert_eq!(thresholds.level(4 * GIB - 1, 0), SpaceLevel::Low);
        assert_eq!(thresholds.level(GIB, 0), SpaceLevel::Low);
        assert_eq!(thresholds.level(GIB - 1, 0), SpaceLevel::Critical);
        assert_eq!(thresholds.level(0, 0), SpaceLevel::Critical);
    }

    #[test]
    fn a_fast_writer_raises_the_thresholds() {
        let thresholds = SpaceThresholds::DEFAULT;
        // 50 MiB/s: 600 s is 30,000 MiB, 60 s is 3,000 MiB.
        let rate = 50 * MIB;
        assert_eq!(thresholds.level(30_000 * MIB, rate), SpaceLevel::Ample);
        assert_eq!(thresholds.level(30_000 * MIB - 1, rate), SpaceLevel::Low);
        assert_eq!(thresholds.level(3_000 * MIB, rate), SpaceLevel::Low);
        assert_eq!(
            thresholds.level(3_000 * MIB - 1, rate),
            SpaceLevel::Critical
        );
    }

    #[test]
    fn a_huge_rate_saturates_instead_of_wrapping() {
        let thresholds = SpaceThresholds::DEFAULT;
        assert_eq!(
            thresholds.level(u64::MAX - 1, u64::MAX),
            SpaceLevel::Critical
        );
        assert_eq!(thresholds.level(u64::MAX, u64::MAX), SpaceLevel::Ample);
    }
}
