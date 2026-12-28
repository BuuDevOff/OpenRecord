//! Free space under the outputs written beside a recording (ADR-0261,
//! `TASK.md` 8.4b and section 8): the replay save, the remux of a
//! recording into another container and the stem export.
//!
//! Each of them checks before it writes that its file and the stop level
//! fit (the headroom of ADR-0084). Another program can still fill the
//! disk while it writes, so each one is also watched: an
//! [`OutputSpaceWatch`] gives every output a [`DiskSpaceMonitor`] of its
//! own, on the output's folder, read every 2 seconds on a thread of its
//! own, never on the thread that writes. What a read under the stop
//! level does depends on the output ([`OnLowSpace`]):
//!
//! - [`OnLowSpace::Finish`], the replay save: its clip is in memory and
//!   its size is known, so the 256 MiB emergency reserve is held while
//!   it is written (when the output and the reserve fit above the stop
//!   level) and given back so the file finishes. A write that finds the
//!   volume full gets the reserve back through the output's own
//!   [`SpaceValve`] and is written again once.
//! - [`OnLowSpace::Abandon`], a remux or a stem export: the output is a
//!   copy of a recording that stays as it is and can be made again, so
//!   no reserve is taken for it; the watch cancels it and the writer
//!   removes what it began (the `Remuxer` and `StemExporter` contracts).
//!   Room left on the disk goes to the recording being written.
//!
//! An output never shares the Record control's monitor or valve: a full
//! write in a copy must not give back the recording's reserve or stop
//! the recording. A folder whose space cannot be read is written without
//! the watch, as before. Logs never carry the folder.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{bounded, never, select, Receiver, Sender};
use tracing::{error, info, warn};

use super::{lock, ReserveSource, SpaceValve, ThresholdSource, POLL_INTERVAL};
use crate::cancellation::{cancellation_pair, CancellationToken, Canceller};
use crate::ports::emergency_reserve::{EmergencyReserve, DEFAULT_RESERVE_BYTES};
use crate::ports::volume_space::{SpaceThresholds, VolumeSpaceProbe};
use crate::services::disk_space_guard::{SpaceAction, StartDecision};
use crate::services::disk_space_monitor::{DiskSpaceMonitor, DiskSpaceSettings, ReserveState};

/// What a read under the stop level does to an output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OnLowSpace {
    /// Give the reserve back so the output finishes: an output of known
    /// size that cannot be made again, the replay save.
    Finish,
    /// Cancel the output, whose writer removes what it began: a copy of
    /// a recording, the remux and the stem export.
    Abandon,
}

/// How a watched output ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct OutputEnd {
    /// Free space fell under the stop level while the output was
    /// written, or a write found the volume full and got the reserve
    /// back. An abandoned output was cancelled then.
    pub ran_out: bool,
    /// The reserve held for the output was given back before it ended.
    pub reserve_given_back: bool,
}

/// Gives each output written beside a recording a free-space watch of
/// its own. Building it reads nothing; each [`OutputSpaceWatch::finish`]
/// or [`OutputSpaceWatch::abandon`] reads the folder and starts a thread.
pub struct OutputSpaceWatch {
    probe: Arc<dyn VolumeSpaceProbe>,
    reserves: Arc<dyn EmergencyReserve>,
    /// The levels of each output; the defaults when `None`.
    thresholds: Option<ThresholdSource>,
    interval: Duration,
    reserve_bytes: u64,
    /// The size of each output's reserve; `reserve_bytes` when `None`.
    reserve: Option<ReserveSource>,
}

impl std::fmt::Debug for OutputSpaceWatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OutputSpaceWatch")
            .field("interval", &self.interval)
            .field("reserve_bytes", &self.reserve_bytes)
            .finish_non_exhaustive()
    }
}

impl OutputSpaceWatch {
    /// Watch outputs through `probe`, holding reserves through
    /// `reserves`, with the default levels, a read every
    /// [`POLL_INTERVAL`] and a reserve of [`DEFAULT_RESERVE_BYTES`].
    #[must_use]
    pub fn new(probe: Arc<dyn VolumeSpaceProbe>, reserves: Arc<dyn EmergencyReserve>) -> Self {
        Self {
            probe,
            reserves,
            thresholds: None,
            interval: POLL_INTERVAL,
            reserve_bytes: DEFAULT_RESERVE_BYTES,
            reserve: None,
        }
    }

    /// Read the levels from `source` before each output, so a change in
    /// the settings applies to the next one.
    #[must_use]
    pub fn with_thresholds(mut self, source: ThresholdSource) -> Self {
        self.thresholds = Some(source);
        self
    }

    /// Read free space every `interval` rather than every
    /// [`POLL_INTERVAL`], for tests.
    #[must_use]
    pub fn with_interval(mut self, interval: Duration) -> Self {
        self.interval = interval;
        self
    }

    /// Hold `bytes` in reserve for an output to finish in, rather than
    /// [`DEFAULT_RESERVE_BYTES`]; 0 holds none.
    #[must_use]
    pub fn with_reserve_bytes(mut self, bytes: u64) -> Self {
        self.reserve_bytes = bytes;
        self
    }

    /// Read the size of the reserve from `source` before each output, so a
    /// change in the settings applies to the next one (ADR-0344).
    #[must_use]
    pub fn with_reserve(mut self, source: ReserveSource) -> Self {
        self.reserve = Some(source);
        self
    }

    /// Watch an output of about `bytes` about to be written into
    /// `folder` that must finish ([`OnLowSpace::Finish`]). Its writes go
    /// through [`WatchedOutput::valve`].
    #[must_use]
    pub fn finish(&self, folder: &Path, bytes: u64) -> WatchedOutput {
        self.watch(folder, bytes, OnLowSpace::Finish, None)
    }

    /// Watch an output of about `bytes` about to be written into
    /// `folder` that stops when space runs out ([`OnLowSpace::Abandon`]).
    /// The writer is given [`WatchedOutput::cancel`], cancelled by the
    /// user through `cancel` or by the watch.
    #[must_use]
    pub fn abandon(&self, folder: &Path, bytes: u64, cancel: &CancellationToken) -> WatchedOutput {
        self.watch(folder, bytes, OnLowSpace::Abandon, Some(cancel))
    }

    fn watch(
        &self,
        folder: &Path,
        bytes: u64,
        policy: OnLowSpace,
        cancel: Option<&CancellationToken>,
    ) -> WatchedOutput {
        let thresholds = self
            .thresholds
            .as_ref()
            .map_or(SpaceThresholds::DEFAULT, |source| source());
        let thresholds = if thresholds.is_valid() {
            thresholds
        } else {
            warn!("the disk space levels were not valid; the defaults are used");
            SpaceThresholds::DEFAULT
        };
        let reserve_bytes = match policy {
            OnLowSpace::Finish => self.reserve_for(folder, bytes, thresholds),
            OnLowSpace::Abandon => 0,
        };
        let settings = DiskSpaceSettings {
            thresholds,
            reserve_bytes,
        };
        let valve = SpaceValve::new();
        let monitor = match DiskSpaceMonitor::new(
            Arc::clone(&self.probe),
            Arc::clone(&self.reserves),
            settings,
        ) {
            Ok(monitor) => Arc::new(Mutex::new(monitor)),
            Err(error) => {
                warn!(%error, "the output is written without the free space watch");
                return WatchedOutput::unwatched(valve, cancel, false);
            }
        };
        // Outputs of a known size: the floors decide, not a rate.
        let decision = lock(&monitor).start(folder, 0);
        match decision {
            Ok(StartDecision::Start | StartDecision::StartAndWarn) => {}
            Ok(StartDecision::Refuse) => {
                warn!("free space is already under the stop level as the output starts");
                return WatchedOutput::refused(valve, cancel, policy);
            }
            Err(error) => {
                warn!(
                    ?error,
                    "free space could not be read; the output is written without the watch"
                );
                return WatchedOutput::unwatched(valve, cancel, false);
            }
        }
        valve.bind(Arc::clone(&monitor));
        let (canceller, token) = cancellation_pair();
        let (stop, stopped) = bounded::<()>(0);
        let thread = Watcher {
            monitor: Arc::clone(&monitor),
            policy,
            interval: self.interval,
            stopped,
            user: cancel.map(|cancel| cancel.receiver().clone()),
            full: valve.woken(),
            canceller: Some(canceller),
        }
        .spawn();
        match thread {
            Ok(thread) => WatchedOutput {
                valve,
                token,
                watch: Some((stop, thread)),
                refused: false,
                _held: None,
            },
            Err(error) => {
                warn!(%error, "the free space watch of the output could not start");
                lock(&monitor).stop();
                WatchedOutput::unwatched(valve, cancel, false)
            }
        }
    }

    /// The reserve to hold for an output of `bytes` into `folder`: none
    /// when the output and the reserve would leave less than the stop
    /// level, so the reserve never makes a running recording stop.
    fn reserve_for(&self, folder: &Path, bytes: u64, thresholds: SpaceThresholds) -> u64 {
        let reserve = self
            .reserve
            .as_ref()
            .map_or(self.reserve_bytes, |source| source());
        if reserve == 0 {
            return 0;
        }
        let Ok(space) = self.probe.space(folder) else {
            // The monitor reads again and says why.
            return 0;
        };
        let needed = bytes
            .saturating_add(reserve)
            .saturating_add(thresholds.critical_floor);
        if space.available < needed {
            info!("no room for the emergency reserve beside the output");
            return 0;
        }
        reserve
    }
}

/// The thread of one watched output.
struct Watcher {
    monitor: Arc<Mutex<DiskSpaceMonitor>>,
    policy: OnLowSpace,
    interval: Duration,
    /// Disconnected when the output is finished.
    stopped: Receiver<()>,
    /// The user's cancellation, forwarded to the output's token.
    user: Option<Receiver<()>>,
    /// Woken when a write found the volume full.
    full: Receiver<()>,
    /// Dropped to cancel the output.
    canceller: Option<Canceller>,
}

impl Watcher {
    fn spawn(self) -> std::io::Result<JoinHandle<OutputEnd>> {
        std::thread::Builder::new()
            .name("openrecord-output-space".into())
            .spawn(move || self.run())
    }

    fn run(mut self) -> OutputEnd {
        let mut ran_out = false;
        loop {
            let user = self.user.clone().unwrap_or_else(never);
            let action = select! {
                recv(self.stopped) -> _ => break,
                recv(user) -> _ => {
                    // The user cancelled: so is the output.
                    self.user = None;
                    self.canceller = None;
                    continue;
                }
                recv(self.full) -> woken => {
                    if woken.is_ok() {
                        info!("a write of the output found the disk full and got the reserve back");
                        ran_out = true;
                    }
                    continue;
                }
                default(self.interval) => lock(&self.monitor).poll(0),
            };
            match action {
                Ok(SpaceAction::Continue) => {}
                Ok(SpaceAction::Warn) => info!("disk space is low while an output is written"),
                Ok(SpaceAction::StopWithReserve) => {
                    ran_out = true;
                    match self.policy {
                        OnLowSpace::Finish => warn!(
                            "free space fell under the stop level: the reserve is given back so the output finishes"
                        ),
                        OnLowSpace::Abandon => {
                            warn!("free space fell under the stop level: the output stops");
                            self.canceller = None;
                        }
                    }
                }
                Err(error) => warn!(?error, "free space could not be read"),
            }
        }
        let mut monitor = lock(&self.monitor);
        let reserve_given_back = monitor.status().reserve == ReserveState::Released;
        monitor.stop();
        OutputEnd {
            ran_out,
            reserve_given_back,
        }
    }
}

/// One output under its watch, until [`WatchedOutput::finish`] or a drop
/// ends the watch and gives back a reserve still held.
pub struct WatchedOutput {
    valve: SpaceValve,
    token: CancellationToken,
    /// Dropped to end the thread, which returns how the output ended.
    watch: Option<(Sender<()>, JoinHandle<OutputEnd>)>,
    /// Space was under the stop level as the output started.
    refused: bool,
    /// Keeps the token of an output without the user's own alive.
    _held: Option<Canceller>,
}

impl std::fmt::Debug for WatchedOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WatchedOutput")
            .field("watched", &self.watch.is_some())
            .field("refused", &self.refused)
            .finish_non_exhaustive()
    }
}

impl WatchedOutput {
    /// An output written without a watch: its token follows the user's
    /// `cancel`, or is never cancelled while it lives.
    fn unwatched(valve: SpaceValve, cancel: Option<&CancellationToken>, refused: bool) -> Self {
        let (held, token) = if let Some(cancel) = cancel {
            (None, cancel.clone())
        } else {
            let (canceller, token) = cancellation_pair();
            (Some(canceller), token)
        };
        Self {
            valve,
            token,
            watch: None,
            refused,
            _held: held,
        }
    }

    /// Space was already under the stop level as the output started: an
    /// abandoned output is cancelled before it writes.
    fn refused(valve: SpaceValve, cancel: Option<&CancellationToken>, policy: OnLowSpace) -> Self {
        match policy {
            OnLowSpace::Finish => Self::unwatched(valve, cancel, true),
            OnLowSpace::Abandon => {
                let (canceller, token) = cancellation_pair();
                canceller.cancel();
                Self {
                    valve,
                    token,
                    watch: None,
                    refused: true,
                    _held: None,
                }
            }
        }
    }

    /// Writes of the output pass through it ([`SpaceValve::back_sink`]):
    /// a write that finds the volume full gets this output's reserve
    /// back and is written again once.
    #[must_use]
    pub fn valve(&self) -> &SpaceValve {
        &self.valve
    }

    /// What the writer of the output watches for a cancellation: the
    /// user's, or the watch's when space runs out.
    #[must_use]
    pub fn cancel(&self) -> &CancellationToken {
        &self.token
    }

    /// The output is written: end the watch and give back its reserve,
    /// and say how it ended.
    #[must_use]
    pub fn finish(mut self) -> OutputEnd {
        self.end()
    }

    fn end(&mut self) -> OutputEnd {
        let watched = self.watch.take().map(|(stop, thread)| {
            drop(stop);
            thread.join().unwrap_or_else(|_| {
                error!("the free space watch of an output panicked");
                OutputEnd::default()
            })
        });
        let mut end = watched.unwrap_or_default();
        // A full write the thread had no time to hear of still counts.
        end.ran_out |= self.refused || self.valve.opened();
        end
    }
}

impl Drop for WatchedOutput {
    fn drop(&mut self) {
        let _ = self.end();
    }
}

#[cfg(test)]
mod tests;
