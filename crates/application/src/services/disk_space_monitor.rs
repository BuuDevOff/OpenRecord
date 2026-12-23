//! Disk space monitor (ADR-0063, `TASK.md` 8.4 and 8.5).
//!
//! One monitor watches the output folder of one recording session. It
//! puts [`DiskSpaceGuard`]'s decisions together with the
//! [`EmergencyReserve`]:
//!
//! - [`DiskSpaceMonitor::start`] removes the reserves a stopped or crashed
//!   process left in the folder, asks the guard whether outputs may start,
//!   and then takes the reserve, unless holding it would itself put space
//!   below the critical level.
//! - [`DiskSpaceMonitor::poll`], called about every 2 seconds on a
//!   background thread while something is written, releases the reserve
//!   before it returns [`SpaceAction::StopWithReserve`], so the room is
//!   there when the outputs finish their last fragment.
//! - [`DiskSpaceMonitor::stop`] releases the reserve and ends the session.
//!
//! The monitor never touches a recording: it decides, and the caller stops
//! the outputs, which finalize their files through their own muxers.
//! [`DiskSpaceMonitor::status`] is the state to show. The monitor has no
//! thread and no timer, and logs the kind of a failure only, never the
//! folder.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tracing::warn;

use crate::errors::ApplicationError;
use crate::ports::emergency_reserve::{
    EmergencyReserve, ReserveError, SpaceReserve, DEFAULT_RESERVE_BYTES,
};
use crate::ports::volume_space::{
    SpaceLevel, SpaceThresholds, VolumeSpace, VolumeSpaceError, VolumeSpaceProbe,
};
use crate::services::disk_space_guard::{DiskSpaceGuard, SpaceAction, StartDecision};

/// What the user may change: the thresholds and the size of the reserve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DiskSpaceSettings {
    /// Low and critical levels.
    pub thresholds: SpaceThresholds,
    /// Bytes held in reserve while recording; 0 holds none.
    pub reserve_bytes: u64,
}

impl DiskSpaceSettings {
    /// The default thresholds and a reserve of 256 MiB (ADR-0063).
    pub const DEFAULT: Self = Self {
        thresholds: SpaceThresholds::DEFAULT,
        reserve_bytes: DEFAULT_RESERVE_BYTES,
    };
}

impl Default for DiskSpaceSettings {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Where the emergency reserve stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReserveState {
    /// None held: no session, or a size of 0.
    NotHeld,
    /// Held on the volume of the output folder.
    Held {
        /// Its size.
        bytes: u64,
    },
    /// Not taken: holding it would have put space below the critical
    /// level.
    NoRoom,
    /// Not taken, or not given back, because the folder or the volume
    /// refused.
    Failed(ReserveError),
    /// Given back when space fell below the critical level, so the
    /// outputs can finish.
    Released,
}

/// The state to show for the output folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DiskSpaceStatus {
    /// Whether a session is running.
    pub active: bool,
    /// The level of the last successful read; ample before the first.
    pub level: SpaceLevel,
    /// What the last successful read found.
    pub space: Option<VolumeSpace>,
    /// The emergency reserve.
    pub reserve: ReserveState,
    /// A stop was asked for since the start.
    pub stopping: bool,
}

/// Watches free space on one output folder and holds its reserve.
pub struct DiskSpaceMonitor {
    guard: DiskSpaceGuard,
    reserves: Arc<dyn EmergencyReserve>,
    reserve_bytes: u64,
    /// The folder of the running session.
    folder: Option<PathBuf>,
    held: Option<Box<dyn SpaceReserve>>,
    reserve: ReserveState,
}

impl fmt::Debug for DiskSpaceMonitor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The folder holds the account name: never printed.
        f.debug_struct("DiskSpaceMonitor")
            .field("guard", &self.guard)
            .field("reserve_bytes", &self.reserve_bytes)
            .field("active", &self.folder.is_some())
            .field("reserve", &self.reserve)
            .finish_non_exhaustive()
    }
}

impl DiskSpaceMonitor {
    /// A monitor reading through `probe` and reserving through
    /// `reserves`. Fails if the thresholds are not valid.
    pub fn new(
        probe: Arc<dyn VolumeSpaceProbe>,
        reserves: Arc<dyn EmergencyReserve>,
        settings: DiskSpaceSettings,
    ) -> Result<Self, ApplicationError> {
        Ok(Self {
            guard: DiskSpaceGuard::new(probe, settings.thresholds)?,
            reserves,
            reserve_bytes: settings.reserve_bytes,
            folder: None,
            held: None,
            reserve: ReserveState::NotHeld,
        })
    }

    /// Use `thresholds` from the next [`start`](Self::start) on.
    ///
    /// # Errors
    ///
    /// Thresholds whose critical level is not below the low one; the
    /// current ones are kept.
    pub fn set_thresholds(&mut self, thresholds: SpaceThresholds) -> Result<(), ApplicationError> {
        self.guard.set_thresholds(thresholds)
    }

    /// Hold `bytes` in reserve from the next [`start`](Self::start) on; 0
    /// holds none. A reserve already held keeps its size.
    pub fn set_reserve_bytes(&mut self, bytes: u64) {
        self.reserve_bytes = bytes;
    }

    /// The state to show.
    #[must_use]
    pub fn status(&self) -> DiskSpaceStatus {
        DiskSpaceStatus {
            active: self.folder.is_some(),
            level: self.guard.level(),
            space: self.guard.space(),
            reserve: self.reserve,
            stopping: self.guard.is_stopping(),
        }
    }

    /// Start a session on `folder` for outputs writing `bytes_per_second`
    /// in total. A session still running is stopped first. On
    /// [`StartDecision::Refuse`] or an error no session runs and no
    /// reserve is held.
    pub fn start(
        &mut self,
        folder: &Path,
        bytes_per_second: u64,
    ) -> Result<StartDecision, VolumeSpaceError> {
        self.end();
        // Reserves left by a crash hold space the decision below must see.
        if let Err(error) = self.reserves.clear_stale(folder) {
            warn!(?error, "stale emergency reserves could not be removed");
        }
        let decision = self.guard.before_start(folder, bytes_per_second)?;
        if decision == StartDecision::Refuse {
            return Ok(decision);
        }
        self.folder = Some(folder.to_path_buf());
        self.take_reserve(folder, bytes_per_second);
        Ok(decision)
    }

    /// Read free space on the session's folder while outputs write
    /// `bytes_per_second` there in total. Before
    /// [`SpaceAction::StopWithReserve`] is returned the reserve is
    /// released. Without a session nothing is read.
    pub fn poll(&mut self, bytes_per_second: u64) -> Result<SpaceAction, VolumeSpaceError> {
        let Some(folder) = self.folder.as_deref() else {
            return Ok(SpaceAction::Continue);
        };
        let action = self.guard.poll(folder, bytes_per_second)?;
        if action == SpaceAction::StopWithReserve {
            self.release(ReserveState::Released);
        }
        Ok(action)
    }

    /// End the session: the reserve is released. The outputs should be
    /// finished first, so that the reserve's room was there while they
    /// wrote their last fragment.
    pub fn stop(&mut self) {
        self.end();
    }

    /// Give the reserve back now, outside a poll: a write found the
    /// volume full before a read saw it fall (ADR-0084). The session
    /// keeps running, so the outputs can finish in the room it held;
    /// the caller stops them. Returns whether a reserve was held and is
    /// now given back, so that a write retried after it may succeed.
    pub fn give_back(&mut self) -> bool {
        if self.held.is_none() {
            return false;
        }
        self.release(ReserveState::Released);
        self.reserve == ReserveState::Released
    }

    fn take_reserve(&mut self, folder: &Path, bytes_per_second: u64) {
        if self.reserve_bytes == 0 {
            return;
        }
        let room = self.guard.space().map_or(0, |space| space.available);
        let left = room.saturating_sub(self.reserve_bytes);
        if self.guard.thresholds().level(left, bytes_per_second) == SpaceLevel::Critical {
            self.reserve = ReserveState::NoRoom;
            return;
        }
        match self.reserves.reserve(folder, self.reserve_bytes) {
            Ok(held) => {
                self.reserve = ReserveState::Held {
                    bytes: held.bytes(),
                };
                self.held = Some(held);
            }
            Err(error) => {
                warn!(?error, "the emergency reserve could not be taken");
                self.reserve = ReserveState::Failed(error);
            }
        }
    }

    /// Give the reserve back, if one is held, and say `then` happened.
    fn release(&mut self, then: ReserveState) {
        let Some(held) = self.held.take() else {
            return;
        };
        self.reserve = match held.release() {
            Ok(()) => then,
            Err(error) => {
                warn!(?error, "the emergency reserve could not be removed");
                ReserveState::Failed(error)
            }
        };
    }

    fn end(&mut self) {
        self.release(ReserveState::NotHeld);
        self.folder = None;
        self.reserve = ReserveState::NotHeld;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stand_ins::{InMemoryEmergencyReserve, InMemoryVolumeSpace};

    const GIB: u64 = 1024 * 1024 * 1024;
    const MIB: u64 = 1024 * 1024;

    fn free(available: u64) -> VolumeSpace {
        VolumeSpace {
            available,
            total: 1024 * GIB,
        }
    }

    struct Rig {
        probe: Arc<InMemoryVolumeSpace>,
        reserves: InMemoryEmergencyReserve,
        monitor: DiskSpaceMonitor,
    }

    fn rig(available: u64) -> Rig {
        rig_with(available, DiskSpaceSettings::DEFAULT)
    }

    fn rig_with(available: u64, settings: DiskSpaceSettings) -> Rig {
        let probe = Arc::new(InMemoryVolumeSpace::new(Ok(free(available))));
        let reserves = InMemoryEmergencyReserve::new();
        let monitor =
            DiskSpaceMonitor::new(probe.clone(), Arc::new(reserves.clone()), settings).unwrap();
        Rig {
            probe,
            reserves,
            monitor,
        }
    }

    fn folder() -> PathBuf {
        PathBuf::from("recordings")
    }

    #[test]
    fn invalid_thresholds_are_refused() {
        let probe = Arc::new(InMemoryVolumeSpace::new(Ok(free(0))));
        let settings = DiskSpaceSettings {
            thresholds: SpaceThresholds {
                critical_seconds: 600,
                ..SpaceThresholds::DEFAULT
            },
            ..DiskSpaceSettings::DEFAULT
        };
        assert!(
            DiskSpaceMonitor::new(probe, Arc::new(InMemoryEmergencyReserve::new()), settings)
                .is_err()
        );
    }

    #[test]
    fn a_start_with_room_holds_the_reserve_until_the_stop() {
        let mut rig = rig(100 * GIB);
        let before = rig.monitor.status();
        assert!(!before.active);
        assert_eq!(before.reserve, ReserveState::NotHeld);

        assert_eq!(
            rig.monitor.start(&folder(), 10 * MIB),
            Ok(StartDecision::Start)
        );
        assert_eq!(rig.reserves.held(), DEFAULT_RESERVE_BYTES);
        let status = rig.monitor.status();
        assert!(status.active);
        assert!(!status.stopping);
        assert_eq!(status.level, SpaceLevel::Ample);
        assert_eq!(status.space.map(|space| space.available), Some(100 * GIB));
        assert_eq!(
            status.reserve,
            ReserveState::Held {
                bytes: DEFAULT_RESERVE_BYTES
            }
        );
        // Stale reserves are cleared before the folder is read, then the
        // reserve is taken there.
        assert_eq!(rig.reserves.asked(), vec![folder(), folder()]);
        assert_eq!(rig.probe.asked(), vec![folder()]);

        assert_eq!(rig.monitor.poll(10 * MIB), Ok(SpaceAction::Continue));
        assert_eq!(rig.reserves.held(), DEFAULT_RESERVE_BYTES);

        rig.monitor.stop();
        assert_eq!(rig.reserves.held(), 0);
        assert_eq!(rig.reserves.counts(), (1, 1));
        let after = rig.monitor.status();
        assert!(!after.active);
        assert_eq!(after.reserve, ReserveState::NotHeld);
        // Nothing is read without a session.
        assert_eq!(rig.monitor.poll(10 * MIB), Ok(SpaceAction::Continue));
        assert_eq!(rig.probe.asked().len(), 2);
    }

    #[test]
    fn the_reserve_is_released_before_the_stop_is_asked_for() {
        let mut rig = rig(10 * GIB);
        assert_eq!(rig.monitor.start(&folder(), 0), Ok(StartDecision::Start));
        rig.probe.set(Ok(free(3 * GIB)));
        assert_eq!(rig.monitor.poll(0), Ok(SpaceAction::Warn));
        assert_eq!(rig.reserves.held(), DEFAULT_RESERVE_BYTES);
        assert_eq!(rig.monitor.status().level, SpaceLevel::Low);

        rig.probe.set(Ok(free(GIB - 1)));
        assert_eq!(rig.monitor.poll(0), Ok(SpaceAction::StopWithReserve));
        assert_eq!(rig.reserves.held(), 0);
        let status = rig.monitor.status();
        assert_eq!(status.reserve, ReserveState::Released);
        assert_eq!(status.level, SpaceLevel::Critical);
        assert!(status.stopping);
        assert!(status.active);

        // The freed room is not a reason to ask again.
        rig.probe.set(Ok(free(GIB - 1 + DEFAULT_RESERVE_BYTES)));
        assert_eq!(rig.monitor.poll(0), Ok(SpaceAction::Continue));
        rig.probe.set(Ok(free(GIB / 2)));
        assert_eq!(rig.monitor.poll(0), Ok(SpaceAction::Continue));

        rig.monitor.stop();
        assert_eq!(rig.reserves.counts(), (1, 1));
        assert_eq!(rig.monitor.status().reserve, ReserveState::NotHeld);
    }

    #[test]
    fn nothing_is_reserved_when_the_start_is_refused() {
        let mut rig = rig(GIB - 1);
        assert_eq!(rig.monitor.start(&folder(), 0), Ok(StartDecision::Refuse));
        assert_eq!(rig.reserves.counts(), (0, 0));
        let status = rig.monitor.status();
        assert!(!status.active);
        assert_eq!(status.level, SpaceLevel::Critical);
        assert_eq!(status.reserve, ReserveState::NotHeld);
    }

    #[test]
    fn the_reserve_is_not_taken_when_it_would_reach_the_critical_level() {
        // Just above critical: holding 256 MiB would put it below.
        let mut rig = rig(GIB + DEFAULT_RESERVE_BYTES - 1);
        assert_eq!(
            rig.monitor.start(&folder(), 0),
            Ok(StartDecision::StartAndWarn)
        );
        assert_eq!(rig.reserves.counts(), (0, 0));
        assert_eq!(rig.monitor.status().reserve, ReserveState::NoRoom);
        assert!(rig.monitor.status().active);

        // One byte more leaves exactly the critical floor: taken.
        let mut rig = rig_with(GIB + DEFAULT_RESERVE_BYTES, DiskSpaceSettings::DEFAULT);
        assert_eq!(
            rig.monitor.start(&folder(), 0),
            Ok(StartDecision::StartAndWarn)
        );
        assert_eq!(rig.reserves.held(), DEFAULT_RESERVE_BYTES);
    }

    #[test]
    fn a_reserve_the_volume_refuses_does_not_stop_the_start() {
        let mut rig = rig(100 * GIB);
        rig.reserves.fail_with(Some(ReserveError::Full));
        assert_eq!(rig.monitor.start(&folder(), 0), Ok(StartDecision::Start));
        let status = rig.monitor.status();
        assert!(status.active);
        assert_eq!(status.reserve, ReserveState::Failed(ReserveError::Full));
        // Critical without a reserve still asks for the stop.
        rig.probe.set(Ok(free(MIB)));
        assert_eq!(rig.monitor.poll(0), Ok(SpaceAction::StopWithReserve));
        assert_eq!(
            rig.monitor.status().reserve,
            ReserveState::Failed(ReserveError::Full)
        );
    }

    #[test]
    fn a_failed_release_is_reported() {
        let mut rig = rig(100 * GIB);
        assert_eq!(rig.monitor.start(&folder(), 0), Ok(StartDecision::Start));
        rig.reserves
            .fail_release_with(Some(ReserveError::NotWritable));
        rig.probe.set(Ok(free(MIB)));
        assert_eq!(rig.monitor.poll(0), Ok(SpaceAction::StopWithReserve));
        assert_eq!(
            rig.monitor.status().reserve,
            ReserveState::Failed(ReserveError::NotWritable)
        );
    }

    #[test]
    fn no_reserve_is_taken_with_a_size_of_zero() {
        let settings = DiskSpaceSettings {
            reserve_bytes: 0,
            ..DiskSpaceSettings::DEFAULT
        };
        let mut rig = rig_with(100 * GIB, settings);
        assert_eq!(rig.monitor.start(&folder(), 0), Ok(StartDecision::Start));
        assert_eq!(rig.reserves.counts(), (0, 0));
        assert_eq!(rig.monitor.status().reserve, ReserveState::NotHeld);
    }

    #[test]
    fn the_configured_thresholds_apply() {
        let settings = DiskSpaceSettings {
            thresholds: SpaceThresholds {
                low_floor: 20 * GIB,
                low_seconds: 1,
                critical_floor: 10 * GIB,
                critical_seconds: 0,
            },
            reserve_bytes: MIB,
        };
        // 15 GiB is ample by default, low here.
        let mut rig = rig_with(15 * GIB, settings);
        assert_eq!(
            rig.monitor.start(&folder(), 0),
            Ok(StartDecision::StartAndWarn)
        );
        assert_eq!(rig.reserves.held(), MIB);
        rig.probe.set(Ok(free(10 * GIB - 1)));
        assert_eq!(rig.monitor.poll(0), Ok(SpaceAction::StopWithReserve));
        assert_eq!(rig.reserves.held(), 0);
    }

    #[test]
    fn a_failed_read_leaves_no_session_and_no_reserve() {
        let mut rig = rig(100 * GIB);
        rig.probe.set(Err(VolumeSpaceError::Unavailable));
        assert_eq!(
            rig.monitor.start(&folder(), 0),
            Err(VolumeSpaceError::Unavailable)
        );
        assert!(!rig.monitor.status().active);
        assert_eq!(rig.reserves.counts(), (0, 0));

        // While writing, a failed read changes nothing.
        rig.probe.set(Ok(free(100 * GIB)));
        assert_eq!(rig.monitor.start(&folder(), 0), Ok(StartDecision::Start));
        rig.probe.set(Err(VolumeSpaceError::Unreadable));
        assert_eq!(rig.monitor.poll(0), Err(VolumeSpaceError::Unreadable));
        assert_eq!(rig.reserves.held(), DEFAULT_RESERVE_BYTES);
        assert!(rig.monitor.status().active);
    }

    #[test]
    fn stale_reserves_are_cleared_and_a_failure_to_clear_them_is_not_fatal() {
        let mut rig = rig(100 * GIB);
        rig.reserves.leave_stale(2);
        assert_eq!(rig.monitor.start(&folder(), 0), Ok(StartDecision::Start));
        rig.monitor.stop();

        rig.reserves.fail_with(Some(ReserveError::NotWritable));
        assert_eq!(rig.monitor.start(&folder(), 0), Ok(StartDecision::Start));
        assert_eq!(
            rig.monitor.status().reserve,
            ReserveState::Failed(ReserveError::NotWritable)
        );
    }

    #[test]
    fn a_second_start_gives_the_first_reserve_back() {
        let mut rig = rig(100 * GIB);
        assert_eq!(rig.monitor.start(&folder(), 0), Ok(StartDecision::Start));
        assert_eq!(rig.monitor.start(&folder(), 0), Ok(StartDecision::Start));
        assert_eq!(rig.reserves.counts(), (2, 1));
        assert_eq!(rig.reserves.held(), DEFAULT_RESERVE_BYTES);
        drop(rig.monitor);
        assert_eq!(rig.reserves.held(), 0);
    }

    #[test]
    fn a_full_write_gets_the_reserve_back_once_and_the_session_runs_on() {
        let mut rig = rig(100 * GIB);
        assert!(!rig.monitor.give_back(), "no session, nothing held");
        assert_eq!(rig.monitor.start(&folder(), 0), Ok(StartDecision::Start));
        assert!(rig.monitor.give_back());
        assert_eq!(rig.reserves.held(), 0);
        let status = rig.monitor.status();
        assert!(status.active, "the outputs finish in the session");
        assert_eq!(status.reserve, ReserveState::Released);
        assert!(!rig.monitor.give_back(), "given back already");
        rig.monitor.stop();
        assert_eq!(rig.reserves.counts(), (1, 1));

        // A reserve that cannot be removed gives no room back.
        assert_eq!(rig.monitor.start(&folder(), 0), Ok(StartDecision::Start));
        rig.reserves
            .fail_release_with(Some(ReserveError::NotWritable));
        assert!(!rig.monitor.give_back());
        assert_eq!(
            rig.monitor.status().reserve,
            ReserveState::Failed(ReserveError::NotWritable)
        );
    }

    #[test]
    fn debug_never_prints_the_folder() {
        let mut rig = rig(100 * GIB);
        let secret = PathBuf::from("C:/Users/someone-private/Videos");
        assert_eq!(rig.monitor.start(&secret, 0), Ok(StartDecision::Start));
        let printed = format!("{:?}", rig.monitor);
        assert!(!printed.contains("someone-private"), "{printed}");
    }
}
