//! The remux use case (`TASK.md` 8.7): a finished recording copied into
//! another container, by hand or automatically after each recording.
//!
//! [`RemuxService::remux`], in order:
//!
//! 1. asks the remuxer for a plan, which reads the recording and gives
//!    the exact length of the new file;
//! 2. reads the free space of the recording's folder and refuses when
//!    the new file would leave less than the headroom (by default the
//!    critical level of ADR-0063, so a remux never brings a running
//!    recording to its low-space stop);
//! 3. has the remuxer write the new file next to the recording. The
//!    recording itself is never changed or removed. With a space watch
//!    ([`RemuxService::with_space_watch`], ADR-0261) free space is read
//!    every 2 seconds on a thread of its own while the copy is written:
//!    under the stop level the copy is cancelled, the remuxer removes
//!    what it began, and the failure says why
//!    ([`RemuxFailure::SpaceRanOut`]).
//!
//! [`AutoRemux`] is the optional automatic remux: off by default, or one
//! container every finished recording is copied to.
//!
//! [`edit`] cuts to the exact frame and makes tall versions, which encode
//! some pictures again (ADR-0405, ADR-0406).
//!
//! [`stems`] is the stem export use case, which checks free space the
//! same way.
//!
//! Blocking: call it from a background thread. Logs never carry a path.

pub mod edit;
pub mod stems;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use thiserror::Error;
use tracing::{info, warn};

use crate::cancellation::CancellationToken;
use crate::ports::muxing::Container;
use crate::ports::remux::{RemuxError, Remuxed, Remuxer};
use crate::ports::volume_space::{SpaceThresholds, VolumeSpaceError, VolumeSpaceProbe};
use crate::services::recorder_space::{OutputSpaceWatch, WatchedOutput};

/// Whether finished recordings are remuxed on their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AutoRemux {
    /// Recordings stay as they were written.
    #[default]
    Off,
    /// Each finished recording is also copied to this container.
    To(Container),
}

/// Why a remux did not happen.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RemuxFailure {
    /// The remuxer refused or failed.
    #[error("{0}")]
    Remux(#[from] RemuxError),
    /// The recording has no folder to write next to.
    #[error("The recording's folder is not known.")]
    NoFolder,
    /// Free space could not be read.
    #[error("{0}")]
    Space(VolumeSpaceError),
    /// The new file and the headroom do not fit.
    #[error("There is not enough free disk space to convert the recording.")]
    NotEnoughSpace {
        /// Bytes free on the volume.
        available: u64,
        /// Bytes the new file and the headroom need together.
        needed: u64,
    },
    /// Free space fell under the stop level while the copy was written:
    /// the space watch stopped it and the remuxer removed what it began.
    #[error(
        "Free space fell under the stop level, so the conversion stopped and its unfinished copy was removed; the recording is unchanged."
    )]
    SpaceRanOut,
    /// Nothing decodes and encodes pictures here.
    #[error("Pictures cannot be encoded again on this system yet.")]
    NoEdits,
    /// The pictures to encode could not be read, for this reason: one
    /// sentence for the user.
    #[error("{0}")]
    Pictures(String),
    /// No encoder took them.
    #[error("The encoder could not encode the pictures again.")]
    NoEncoder,
    /// The pictures read of an HDR video are not HDR.
    #[error("An HDR video can only be cut at a keyframe.")]
    HighDynamicRange,
    /// The video is not wider than a tall version of it.
    #[error("This video is already vertical.")]
    AlreadyTall,
}

impl RemuxFailure {
    /// Whether a cut that failed this way to be exact can still be made at a
    /// keyframe, which encodes nothing (ADR-0390).
    #[must_use]
    pub const fn leaves_keyframes(&self) -> bool {
        matches!(
            self,
            Self::Remux(RemuxError::Differs)
                | Self::NoEdits
                | Self::Pictures(_)
                | Self::NoEncoder
                | Self::HighDynamicRange
        )
    }
}

/// Remuxes recordings after a free-space check.
pub struct RemuxService {
    remuxer: Arc<dyn Remuxer>,
    space: Arc<dyn VolumeSpaceProbe>,
    headroom: u64,
    /// Watches free space while a copy is written.
    watch: Option<Arc<OutputSpaceWatch>>,
    /// What encodes pictures again.
    edits: Option<edit::EditPorts>,
}

impl std::fmt::Debug for RemuxService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemuxService")
            .field("headroom", &self.headroom)
            .finish_non_exhaustive()
    }
}

impl RemuxService {
    /// Remuxes with `remuxer` once `space` says the new file fits with
    /// the default headroom ([`SpaceThresholds::DEFAULT`]'s critical
    /// floor).
    #[must_use]
    pub fn new(remuxer: Arc<dyn Remuxer>, space: Arc<dyn VolumeSpaceProbe>) -> Self {
        Self {
            remuxer,
            space,
            headroom: SpaceThresholds::DEFAULT.critical_floor,
            watch: None,
            edits: None,
        }
    }

    /// Keep at least `bytes` free after a remux, rather than the default.
    #[must_use]
    pub fn with_headroom(mut self, bytes: u64) -> Self {
        self.headroom = bytes;
        self
    }

    /// Watch free space with `watch` while each copy is written, and
    /// stop the copy when it falls under the stop level (ADR-0261).
    #[must_use]
    pub fn with_space_watch(mut self, watch: Arc<OutputSpaceWatch>) -> Self {
        self.watch = Some(watch);
        self
    }

    /// The containers recordings can be remuxed to.
    #[must_use]
    pub fn targets(&self) -> Vec<Container> {
        self.remuxer.targets()
    }

    /// Copy `source` into a new file of `target` next to it. See the
    /// module documentation for the order of the checks.
    ///
    /// # Errors
    ///
    /// Why nothing was written.
    pub fn remux(
        &self,
        source: &Path,
        target: Container,
        cancel: &CancellationToken,
    ) -> Result<Remuxed, RemuxFailure> {
        if !self.remuxer.targets().contains(&target) {
            return Err(RemuxFailure::Remux(RemuxError::TargetUnsupported));
        }
        let plan = self.remuxer.plan(source, target).map_err(|error| {
            warn!(%error, "remux refused");
            RemuxFailure::Remux(error)
        })?;
        let remuxed = self.write(source, plan.output_len, cancel, |token| {
            Ok(self.remuxer.remux(&plan, token)?)
        })?;
        info!(
            bytes = remuxed.bytes,
            tracks = plan.tracks,
            samples = plan.samples,
            "recording remuxed"
        );
        Ok(remuxed)
    }

    /// Keep only the part of `source` from `start` to `end`, in a new file
    /// next to it, after the same checks as [`Self::remux`]. Nothing is
    /// encoded again: the part starts at the keyframe before `start`
    /// (ADR-0390).
    ///
    /// # Errors
    ///
    /// Why nothing was written.
    pub fn cut(
        &self,
        source: &Path,
        (start, end): (Duration, Duration),
        cancel: &CancellationToken,
    ) -> Result<Remuxed, RemuxFailure> {
        let plan = self.remuxer.plan_cut(source, start, end).map_err(|error| {
            warn!(%error, "cut refused");
            RemuxFailure::Remux(error)
        })?;
        let cut = self.write(source, plan.output_len, cancel, |token| {
            Ok(self.remuxer.cut(&plan, token)?)
        })?;
        info!(bytes = cut.bytes, "part of a file kept");
        Ok(cut)
    }

    /// Have `write` make a file of `output_len` bytes next to `source`, once
    /// it fits with the headroom, watched while it is written.
    fn write(
        &self,
        source: &Path,
        output_len: u64,
        cancel: &CancellationToken,
        write: impl FnOnce(&CancellationToken) -> Result<Remuxed, RemuxFailure>,
    ) -> Result<Remuxed, RemuxFailure> {
        let folder = source
            .parent()
            .filter(|folder| !folder.as_os_str().is_empty())
            .ok_or(RemuxFailure::NoFolder)?;
        let available = self
            .space
            .space(folder)
            .map_err(RemuxFailure::Space)?
            .available;
        let needed = output_len.saturating_add(self.headroom);
        if available < needed {
            warn!(available, needed, "remux refused: not enough free space");
            return Err(RemuxFailure::NotEnoughSpace { available, needed });
        }
        let watched = self
            .watch
            .as_ref()
            .map(|watch| watch.abandon(folder, output_len, cancel));
        let token = watched.as_ref().map_or(cancel, WatchedOutput::cancel);
        let remuxed = write(token);
        let ran_out = watched
            .map(WatchedOutput::finish)
            .is_some_and(|end| end.ran_out);
        remuxed.map_err(|error| {
            let stopped = matches!(
                error,
                RemuxFailure::Remux(RemuxError::Cancelled | RemuxError::Full)
            );
            if ran_out && stopped && !cancel.is_cancelled() {
                warn!("remux stopped: free space fell under the stop level");
                return RemuxFailure::SpaceRanOut;
            }
            warn!(%error, "remux failed");
            error
        })
    }

    /// What `policy` does with a recording that just finished: nothing
    /// when it is off, else [`Self::remux`].
    ///
    /// # Errors
    ///
    /// Why the automatic remux did not happen; the recording is kept as
    /// it is.
    pub fn after_recording(
        &self,
        policy: AutoRemux,
        finished: &Path,
        cancel: &CancellationToken,
    ) -> Result<Option<Remuxed>, RemuxFailure> {
        match policy {
            AutoRemux::Off => Ok(None),
            AutoRemux::To(target) => self.remux(finished, target, cancel).map(Some),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Mutex;

    use super::*;
    use crate::cancellation::cancellation_pair;
    use crate::ports::remux::{CutPlan, RemuxPlan};
    use crate::ports::volume_space::VolumeSpace;
    use crate::stand_ins::InMemoryVolumeSpace;

    /// Plans `len` bytes and records what it was asked.
    struct Fake {
        len: u64,
        plan_error: Option<RemuxError>,
        calls: Mutex<Vec<&'static str>>,
    }

    impl Fake {
        fn new(len: u64) -> Arc<Self> {
            Arc::new(Self {
                len,
                plan_error: None,
                calls: Mutex::new(Vec::new()),
            })
        }
        fn calls(&self) -> Vec<&'static str> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl Remuxer for Fake {
        fn targets(&self) -> Vec<Container> {
            vec![Container::Mp4]
        }
        fn plan(&self, source: &Path, target: Container) -> Result<RemuxPlan, RemuxError> {
            self.calls.lock().unwrap().push("plan");
            if let Some(error) = self.plan_error {
                return Err(error);
            }
            Ok(RemuxPlan {
                source: source.to_path_buf(),
                target,
                output_len: self.len,
                tracks: 2,
                samples: 90,
                duration: Duration::from_secs(3),
            })
        }
        fn remux(
            &self,
            plan: &RemuxPlan,
            cancel: &CancellationToken,
        ) -> Result<Remuxed, RemuxError> {
            self.calls.lock().unwrap().push("remux");
            if cancel.is_cancelled() {
                return Err(RemuxError::Cancelled);
            }
            Ok(Remuxed {
                source: plan.source.clone(),
                output: plan.source.with_extension("remuxed.mp4"),
                bytes: plan.output_len,
            })
        }
        fn plan_cut(
            &self,
            source: &Path,
            start: Duration,
            end: Duration,
        ) -> Result<CutPlan, RemuxError> {
            self.calls.lock().unwrap().push("plan cut");
            Ok(CutPlan {
                source: source.to_path_buf(),
                asked: (start, end),
                start,
                end,
                output_len: self.len,
            })
        }
        fn cut(&self, plan: &CutPlan, _: &CancellationToken) -> Result<Remuxed, RemuxError> {
            self.calls.lock().unwrap().push("cut");
            Ok(Remuxed {
                source: plan.source.clone(),
                output: plan.source.with_extension("cut.mp4"),
                bytes: plan.output_len,
            })
        }
    }

    fn space(available: u64) -> Arc<InMemoryVolumeSpace> {
        Arc::new(InMemoryVolumeSpace::new(Ok(VolumeSpace {
            available,
            total: u64::MAX,
        })))
    }

    fn source() -> PathBuf {
        PathBuf::from("rec").join("clip.mp4")
    }

    #[test]
    fn a_recording_is_remuxed_when_it_fits_with_the_headroom() {
        let fake = Fake::new(500);
        let probe = space(1_500);
        let service = RemuxService::new(fake.clone(), probe.clone()).with_headroom(1_000);
        let (_keep, cancel) = cancellation_pair();
        let done = service.remux(&source(), Container::Mp4, &cancel).unwrap();
        assert_eq!(done.bytes, 500);
        assert_eq!(done.source, source());
        assert_eq!(fake.calls(), ["plan", "remux"]);
        assert_eq!(probe.asked(), vec![PathBuf::from("rec")]);
    }

    #[test]
    fn too_little_space_stops_before_anything_is_written() {
        let fake = Fake::new(500);
        let service = RemuxService::new(fake.clone(), space(1_499)).with_headroom(1_000);
        let (_keep, cancel) = cancellation_pair();
        assert_eq!(
            service.remux(&source(), Container::Mp4, &cancel),
            Err(RemuxFailure::NotEnoughSpace {
                available: 1_499,
                needed: 1_500
            })
        );
        assert_eq!(fake.calls(), ["plan"]);

        let probe = space(0);
        probe.set(Err(VolumeSpaceError::Unavailable));
        let service = RemuxService::new(fake.clone(), probe);
        assert_eq!(
            service.remux(&source(), Container::Mp4, &cancel),
            Err(RemuxFailure::Space(VolumeSpaceError::Unavailable))
        );
        assert_eq!(fake.calls(), ["plan", "plan"]);
    }

    #[test]
    fn a_part_is_kept_when_it_fits_and_a_remuxer_may_not_cut() {
        let part = (Duration::from_secs(1), Duration::from_secs(2));
        let (_keep, cancel) = cancellation_pair();
        let fake = Fake::new(500);
        let service = RemuxService::new(fake.clone(), space(1_500)).with_headroom(1_000);
        let done = service.cut(&source(), part, &cancel).unwrap();
        assert_eq!(done.output, source().with_extension("cut.mp4"));
        assert_eq!(fake.calls(), ["plan cut", "cut"]);

        let service = RemuxService::new(fake.clone(), space(1_499)).with_headroom(1_000);
        assert!(matches!(
            service.cut(&source(), part, &cancel),
            Err(RemuxFailure::NotEnoughSpace { .. })
        ));
        assert_eq!(fake.calls(), ["plan cut", "cut", "plan cut"]);

        let (began, _) = crossbeam_channel::unbounded();
        let service = RemuxService::new(Arc::new(Slow { began }), space(u64::MAX));
        assert_eq!(
            service.cut(&source(), part, &cancel),
            Err(RemuxFailure::Remux(RemuxError::TargetUnsupported))
        );
    }

    #[test]
    fn the_default_headroom_is_the_critical_floor() {
        let floor = SpaceThresholds::DEFAULT.critical_floor;
        let (_keep, cancel) = cancellation_pair();
        let service = RemuxService::new(Fake::new(10), space(floor + 9));
        assert!(matches!(
            service.remux(&source(), Container::Mp4, &cancel),
            Err(RemuxFailure::NotEnoughSpace { .. })
        ));
        let service = RemuxService::new(Fake::new(10), space(floor + 10));
        assert!(service.remux(&source(), Container::Mp4, &cancel).is_ok());
    }

    #[test]
    fn refusals_of_the_remuxer_and_unknown_targets_are_reported() {
        let (_keep, cancel) = cancellation_pair();
        let fake = Fake::new(10);
        let service = RemuxService::new(fake.clone(), space(u64::MAX));
        assert_eq!(service.targets(), [Container::Mp4]);
        assert_eq!(
            service.remux(&source(), Container::Mkv, &cancel),
            Err(RemuxFailure::Remux(RemuxError::TargetUnsupported))
        );
        assert_eq!(
            fake.calls().len(),
            0,
            "nothing is read for a target it lacks"
        );

        let refusing = Arc::new(Fake {
            len: 10,
            plan_error: Some(RemuxError::NotFinished),
            calls: Mutex::new(Vec::new()),
        });
        let service = RemuxService::new(refusing.clone(), space(u64::MAX));
        assert_eq!(
            service.remux(&source(), Container::Mp4, &cancel),
            Err(RemuxFailure::Remux(RemuxError::NotFinished))
        );
        assert_eq!(refusing.calls(), ["plan"]);

        let service = RemuxService::new(Fake::new(10), space(u64::MAX));
        assert_eq!(
            service.remux(Path::new("clip.mp4"), Container::Mp4, &cancel),
            Err(RemuxFailure::NoFolder)
        );
    }

    #[test]
    fn a_cancelled_remux_is_reported() {
        let (canceller, cancel) = cancellation_pair();
        canceller.cancel();
        let service = RemuxService::new(Fake::new(10), space(u64::MAX));
        assert_eq!(
            service.remux(&source(), Container::Mp4, &cancel),
            Err(RemuxFailure::Remux(RemuxError::Cancelled))
        );
    }

    /// Copies until it is cancelled, as a long remux does, after telling
    /// the test it began.
    struct Slow {
        began: crossbeam_channel::Sender<()>,
    }

    impl Remuxer for Slow {
        fn targets(&self) -> Vec<Container> {
            vec![Container::Mp4]
        }
        fn plan(&self, source: &Path, target: Container) -> Result<RemuxPlan, RemuxError> {
            Fake::new(10).plan(source, target)
        }
        fn remux(&self, _: &RemuxPlan, cancel: &CancellationToken) -> Result<Remuxed, RemuxError> {
            let _ = self.began.send(());
            let deadline = std::time::Instant::now() + Duration::from_secs(30);
            while !cancel.is_cancelled() {
                assert!(std::time::Instant::now() < deadline, "never cancelled");
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(RemuxError::Cancelled)
        }
    }

    fn watched(
        probe: &Arc<InMemoryVolumeSpace>,
    ) -> (RemuxService, crossbeam_channel::Receiver<()>) {
        let (began, started) = crossbeam_channel::unbounded();
        let watch = OutputSpaceWatch::new(
            probe.clone(),
            Arc::new(crate::stand_ins::InMemoryEmergencyReserve::new()),
        )
        .with_interval(Duration::from_millis(5));
        let service = RemuxService::new(Arc::new(Slow { began }), probe.clone())
            .with_space_watch(Arc::new(watch));
        (service, started)
    }

    #[test]
    fn a_copy_under_the_stop_level_stops_and_says_why() {
        let probe = space(100 * SpaceThresholds::DEFAULT.critical_floor);
        let (service, begun) = watched(&probe);
        let lower = {
            let probe = probe.clone();
            std::thread::spawn(move || {
                begun.recv().unwrap();
                probe.set(Ok(VolumeSpace {
                    available: SpaceThresholds::DEFAULT.critical_floor / 2,
                    total: u64::MAX,
                }));
            })
        };
        let (_keep, cancel) = cancellation_pair();
        assert_eq!(
            service.remux(&source(), Container::Mp4, &cancel),
            Err(RemuxFailure::SpaceRanOut)
        );
        lower.join().unwrap();
        let said = RemuxFailure::SpaceRanOut.to_string();
        assert!(said.contains("stop level") && said.ends_with("unchanged."));
    }

    #[test]
    fn the_users_cancel_of_a_watched_copy_stays_a_cancel() {
        let probe = space(100 * SpaceThresholds::DEFAULT.critical_floor);
        let (service, begun) = watched(&probe);
        let (canceller, cancel) = cancellation_pair();
        let user = std::thread::spawn(move || {
            begun.recv().unwrap();
            canceller.cancel();
        });
        assert_eq!(
            service.remux(&source(), Container::Mp4, &cancel),
            Err(RemuxFailure::Remux(RemuxError::Cancelled))
        );
        user.join().unwrap();
    }

    #[test]
    fn the_automatic_remux_is_off_by_default_and_runs_when_chosen() {
        assert_eq!(AutoRemux::default(), AutoRemux::Off);
        let (_keep, cancel) = cancellation_pair();
        let fake = Fake::new(10);
        let service = RemuxService::new(fake.clone(), space(u64::MAX));
        assert_eq!(
            service.after_recording(AutoRemux::Off, &source(), &cancel),
            Ok(None)
        );
        assert_eq!(fake.calls().len(), 0);
        let done = service
            .after_recording(AutoRemux::To(Container::Mp4), &source(), &cancel)
            .unwrap()
            .unwrap();
        assert_eq!(done.bytes, 10);
        assert_eq!(fake.calls(), ["plan", "remux"]);
    }
}
