//! Disk space guard (ADR-0063, `TASK.md` 8.4 and 8.5).
//!
//! One guard watches one output folder. The caller asks it before outputs
//! start there, then about every 2 seconds while something is written
//! there, on a background thread, never the mux thread. The guard has no
//! timer and no thread of its own: each call is one read of free space and
//! one decision.
//!
//! - Before a start: [`StartDecision::Refuse`] below the critical level,
//!   [`StartDecision::StartAndWarn`] below the low level.
//! - While writing: [`SpaceAction::Warn`] once when space falls below the
//!   low level, again only after it rose above it;
//!   [`SpaceAction::StopWithReserve`] once when it falls below the critical
//!   level. After a stop, reads only follow the level until the next
//!   [`DiskSpaceGuard::before_start`]: space freed by the released reserve
//!   and lost again does not ask for a second stop.
//! - A failed read is returned as the error and changes nothing: before a
//!   start the outputs do not start, while writing they go on and the next
//!   read decides.

use std::fmt;
use std::path::Path;
use std::sync::Arc;

use openrecord_domain::DomainError;

use crate::errors::ApplicationError;
use crate::ports::volume_space::{
    SpaceLevel, SpaceThresholds, VolumeSpace, VolumeSpaceError, VolumeSpaceProbe,
};

/// Whether outputs may start on a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StartDecision {
    /// Enough space.
    Start,
    /// Start, and tell the user that space is low.
    StartAndWarn,
    /// Do not start: space is below the critical level.
    Refuse,
}

/// What to do after a read while outputs write to the folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpaceAction {
    /// Nothing new.
    Continue,
    /// Space just fell below the low level: tell the user.
    Warn,
    /// Space just fell below the critical level: delete the emergency
    /// reserve first, if one is held, so that the muxer and the journal can
    /// finish the last fragment, then stop the outputs on this folder
    /// safely.
    StopWithReserve,
}

/// Turns free space on one folder into start decisions and actions.
pub struct DiskSpaceGuard {
    probe: Arc<dyn VolumeSpaceProbe>,
    thresholds: SpaceThresholds,
    level: SpaceLevel,
    /// What the last successful read found.
    space: Option<VolumeSpace>,
    /// A stop was asked for since the last start.
    stopping: bool,
}

impl fmt::Debug for DiskSpaceGuard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DiskSpaceGuard")
            .field("thresholds", &self.thresholds)
            .field("level", &self.level)
            .field("space", &self.space)
            .field("stopping", &self.stopping)
            .finish_non_exhaustive()
    }
}

impl DiskSpaceGuard {
    /// A guard reading through `probe`. Fails if `thresholds` is not
    /// valid: critical must be below low in both terms.
    pub fn new(
        probe: Arc<dyn VolumeSpaceProbe>,
        thresholds: SpaceThresholds,
    ) -> Result<Self, ApplicationError> {
        if !thresholds.is_valid() {
            return Err(DomainError::InvariantViolated(
                "the critical space thresholds must be below the low ones".into(),
            )
            .into());
        }
        Ok(Self {
            probe,
            thresholds,
            level: SpaceLevel::Ample,
            space: None,
            stopping: false,
        })
    }

    /// The thresholds in use.
    #[must_use]
    pub fn thresholds(&self) -> SpaceThresholds {
        self.thresholds
    }

    /// Use `thresholds` from the next start on.
    ///
    /// # Errors
    ///
    /// Thresholds whose critical level is not below the low one; the
    /// current ones are kept.
    pub fn set_thresholds(&mut self, thresholds: SpaceThresholds) -> Result<(), ApplicationError> {
        if !thresholds.is_valid() {
            return Err(DomainError::InvariantViolated(
                "the critical space thresholds must be below the low ones".into(),
            )
            .into());
        }
        self.thresholds = thresholds;
        Ok(())
    }

    /// The level of the last successful read; ample before the first.
    #[must_use]
    pub fn level(&self) -> SpaceLevel {
        self.level
    }

    /// What the last successful read found; `None` before the first.
    #[must_use]
    pub fn space(&self) -> Option<VolumeSpace> {
        self.space
    }

    /// Whether a stop was asked for since the last start.
    #[must_use]
    pub fn is_stopping(&self) -> bool {
        self.stopping
    }

    /// Read free space on `folder` before outputs writing
    /// `bytes_per_second` in total start there. A successful read starts a
    /// new session: a stop asked for earlier no longer counts.
    pub fn before_start(
        &mut self,
        folder: &Path,
        bytes_per_second: u64,
    ) -> Result<StartDecision, VolumeSpaceError> {
        let level = self.read(folder, bytes_per_second)?;
        self.level = level;
        self.stopping = false;
        Ok(match level {
            SpaceLevel::Ample => StartDecision::Start,
            SpaceLevel::Low => StartDecision::StartAndWarn,
            SpaceLevel::Critical => StartDecision::Refuse,
        })
    }

    /// Read free space on `folder` while outputs write `bytes_per_second`
    /// there in total. An action is returned once per crossing, never on
    /// every read at the same level, and nothing after a stop.
    pub fn poll(
        &mut self,
        folder: &Path,
        bytes_per_second: u64,
    ) -> Result<SpaceAction, VolumeSpaceError> {
        let level = self.read(folder, bytes_per_second)?;
        let action = if self.stopping {
            SpaceAction::Continue
        } else {
            match (self.level, level) {
                (SpaceLevel::Ample | SpaceLevel::Low, SpaceLevel::Critical) => {
                    SpaceAction::StopWithReserve
                }
                (SpaceLevel::Ample, SpaceLevel::Low) => SpaceAction::Warn,
                _ => SpaceAction::Continue,
            }
        };
        self.stopping |= action == SpaceAction::StopWithReserve;
        self.level = level;
        Ok(action)
    }

    fn read(
        &mut self,
        folder: &Path,
        bytes_per_second: u64,
    ) -> Result<SpaceLevel, VolumeSpaceError> {
        let space = self.probe.space(folder)?;
        self.space = Some(space);
        Ok(self.thresholds.level(space.available, bytes_per_second))
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::ports::volume_space::VolumeSpace;
    use crate::stand_ins::InMemoryVolumeSpace;

    const GIB: u64 = 1024 * 1024 * 1024;
    const MIB: u64 = 1024 * 1024;

    fn free(available: u64) -> VolumeSpace {
        VolumeSpace {
            available,
            total: 1024 * GIB,
        }
    }

    fn rig(available: u64) -> (Arc<InMemoryVolumeSpace>, DiskSpaceGuard) {
        let probe = Arc::new(InMemoryVolumeSpace::new(Ok(free(available))));
        let guard = DiskSpaceGuard::new(probe.clone(), SpaceThresholds::DEFAULT).unwrap();
        (probe, guard)
    }

    fn folder() -> PathBuf {
        PathBuf::from("recordings")
    }

    #[test]
    fn invalid_thresholds_are_refused() {
        let probe = Arc::new(InMemoryVolumeSpace::new(Ok(free(0))));
        let inverted = SpaceThresholds {
            critical_floor: 8 * GIB,
            ..SpaceThresholds::DEFAULT
        };
        assert!(matches!(
            DiskSpaceGuard::new(probe, inverted),
            Err(ApplicationError::Domain(DomainError::InvariantViolated(_)))
        ));
    }

    #[test]
    fn nothing_starts_below_the_critical_level() {
        let (probe, mut guard) = rig(10 * GIB);
        assert_eq!(guard.before_start(&folder(), 0), Ok(StartDecision::Start));
        probe.set(Ok(free(4 * GIB - 1)));
        assert_eq!(
            guard.before_start(&folder(), 0),
            Ok(StartDecision::StartAndWarn)
        );
        probe.set(Ok(free(GIB - 1)));
        assert_eq!(guard.before_start(&folder(), 0), Ok(StartDecision::Refuse));
        // The write rate raises the critical level: 60 s at 50 MiB/s.
        probe.set(Ok(free(2 * GIB)));
        assert_eq!(
            guard.before_start(&folder(), 50 * MIB),
            Ok(StartDecision::Refuse)
        );
        assert_eq!(probe.asked(), vec![folder(); 4]);
    }

    #[test]
    fn a_threshold_is_crossed_strictly_below_it() {
        let (probe, mut guard) = rig(4 * GIB);
        assert_eq!(guard.poll(&folder(), 0), Ok(SpaceAction::Continue));
        assert_eq!(guard.level(), SpaceLevel::Ample);
        probe.set(Ok(free(4 * GIB - 1)));
        assert_eq!(guard.poll(&folder(), 0), Ok(SpaceAction::Warn));
        probe.set(Ok(free(GIB)));
        assert_eq!(guard.poll(&folder(), 0), Ok(SpaceAction::Continue));
        assert_eq!(guard.level(), SpaceLevel::Low);
        probe.set(Ok(free(GIB - 1)));
        assert_eq!(guard.poll(&folder(), 0), Ok(SpaceAction::StopWithReserve));
        assert_eq!(guard.level(), SpaceLevel::Critical);
    }

    #[test]
    fn ample_to_low_warns_once() {
        let (probe, mut guard) = rig(10 * GIB);
        assert_eq!(guard.before_start(&folder(), 0), Ok(StartDecision::Start));
        probe.set(Ok(free(3 * GIB)));
        assert_eq!(guard.poll(&folder(), 0), Ok(SpaceAction::Warn));
        for available in [3 * GIB, 2 * GIB, 3 * GIB + 1] {
            probe.set(Ok(free(available)));
            assert_eq!(guard.poll(&folder(), 0), Ok(SpaceAction::Continue));
        }
        // Back above low re-arms the warning.
        probe.set(Ok(free(5 * GIB)));
        assert_eq!(guard.poll(&folder(), 0), Ok(SpaceAction::Continue));
        probe.set(Ok(free(3 * GIB)));
        assert_eq!(guard.poll(&folder(), 0), Ok(SpaceAction::Warn));
    }

    #[test]
    fn low_to_critical_stops_once() {
        let (probe, mut guard) = rig(3 * GIB);
        // Starting low already warned: the first read does not warn again.
        assert_eq!(
            guard.before_start(&folder(), 0),
            Ok(StartDecision::StartAndWarn)
        );
        assert_eq!(guard.poll(&folder(), 0), Ok(SpaceAction::Continue));
        probe.set(Ok(free(GIB / 2)));
        assert_eq!(guard.poll(&folder(), 0), Ok(SpaceAction::StopWithReserve));
        assert_eq!(guard.poll(&folder(), 0), Ok(SpaceAction::Continue));
        // Releasing the reserve brings space back to low: no warning, the
        // outputs are already stopping.
        probe.set(Ok(free(2 * GIB)));
        assert_eq!(guard.poll(&folder(), 0), Ok(SpaceAction::Continue));
        // Lost again while the outputs finish: no second stop, and none
        // after space comes back and goes again.
        for available in [GIB / 2, 10 * GIB, 3 * GIB, GIB / 4] {
            probe.set(Ok(free(available)));
            assert_eq!(guard.poll(&folder(), 0), Ok(SpaceAction::Continue));
        }
        assert_eq!(guard.level(), SpaceLevel::Critical);
        // A new start re-arms the guard.
        probe.set(Ok(free(10 * GIB)));
        assert_eq!(guard.before_start(&folder(), 0), Ok(StartDecision::Start));
        probe.set(Ok(free(GIB / 2)));
        assert_eq!(guard.poll(&folder(), 0), Ok(SpaceAction::StopWithReserve));
    }

    #[test]
    fn ample_to_critical_stops_without_warning_first() {
        let (probe, mut guard) = rig(100 * GIB);
        assert_eq!(guard.poll(&folder(), 0), Ok(SpaceAction::Continue));
        probe.set(Ok(free(10 * MIB)));
        assert_eq!(guard.poll(&folder(), 0), Ok(SpaceAction::StopWithReserve));
    }

    #[test]
    fn the_write_rate_moves_the_levels() {
        // 20 GiB free: ample when idle, low at 50 MiB/s (600 s is about
        // 29.3 GiB), critical at 400 MiB/s (60 s is 23.4 GiB).
        let (_probe, mut guard) = rig(20 * GIB);
        assert_eq!(guard.poll(&folder(), 0), Ok(SpaceAction::Continue));
        assert_eq!(guard.poll(&folder(), 50 * MIB), Ok(SpaceAction::Warn));
        assert_eq!(
            guard.poll(&folder(), 400 * MIB),
            Ok(SpaceAction::StopWithReserve)
        );
        // A rate too large to multiply saturates: critical, not a wrap to
        // a small threshold.
        let (_probe, mut guard) = rig(20 * GIB);
        assert_eq!(
            guard.poll(&folder(), u64::MAX),
            Ok(SpaceAction::StopWithReserve)
        );
    }

    #[test]
    fn a_failed_read_is_returned_and_changes_nothing() {
        let (probe, mut guard) = rig(3 * GIB);
        assert_eq!(guard.space(), None);
        assert_eq!(guard.poll(&folder(), 0), Ok(SpaceAction::Warn));
        for error in [VolumeSpaceError::Unavailable, VolumeSpaceError::Unreadable] {
            probe.set(Err(error));
            assert_eq!(guard.poll(&folder(), 0), Err(error));
            assert_eq!(guard.before_start(&folder(), 0), Err(error));
            assert_eq!(guard.level(), SpaceLevel::Low);
            assert_eq!(guard.space(), Some(free(3 * GIB)));
        }
        // The next good read decides from the last known level.
        probe.set(Ok(free(3 * GIB)));
        assert_eq!(guard.poll(&folder(), 0), Ok(SpaceAction::Continue));
        probe.set(Ok(free(GIB - 1)));
        assert_eq!(guard.poll(&folder(), 0), Ok(SpaceAction::StopWithReserve));
    }
}
