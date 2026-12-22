//! The stem export use case (`TASK.md` section 6, "multitrack export";
//! ADR-0204, proposed): each audio track of a finished recording written
//! to a WAV file of its own, named after the track's label.
//!
//! [`StemExportService::export`], in order:
//!
//! 1. asks the exporter for a plan, which reads the recording and gives
//!    the exact length of every WAV file, and which tracks cannot be
//!    decoded here and why;
//! 2. reads the free space of the recording's folder and refuses when
//!    the files would leave less than the headroom (by default the
//!    critical level of ADR-0063, so an export never brings a running
//!    recording to its low-space stop);
//! 3. has the exporter write the files into a new folder next to the
//!    recording, reporting its progress. The recording itself is never
//!    changed or removed.
//!
//! Blocking: call it from a background thread. Logs never carry a path
//! or a track label.

use std::path::Path;
use std::sync::Arc;

use thiserror::Error;
use tracing::{info, warn};

use crate::cancellation::CancellationToken;
use crate::ports::remux::stems::{StemError, StemExporter, StemProgress, StemsExported};
use crate::ports::volume_space::{SpaceThresholds, VolumeSpaceError, VolumeSpaceProbe};

/// Why an export did not happen.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum StemFailure {
    /// The exporter refused or failed.
    #[error("{0}")]
    Stems(StemError),
    /// The recording has no folder to write next to.
    #[error("The recording's folder is not known.")]
    NoFolder,
    /// Free space could not be read.
    #[error("{0}")]
    Space(VolumeSpaceError),
    /// The files and the headroom do not fit.
    #[error("There is not enough free disk space to export the stems.")]
    NotEnoughSpace {
        /// Bytes free on the volume.
        available: u64,
        /// Bytes the files and the headroom need together.
        needed: u64,
    },
}

/// Exports the audio tracks of recordings after a free-space check.
pub struct StemExportService {
    exporter: Arc<dyn StemExporter>,
    space: Arc<dyn VolumeSpaceProbe>,
    headroom: u64,
}

impl std::fmt::Debug for StemExportService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StemExportService")
            .field("headroom", &self.headroom)
            .finish_non_exhaustive()
    }
}

impl StemExportService {
    /// Exports with `exporter` once `space` says the files fit with the
    /// default headroom ([`SpaceThresholds::DEFAULT`]'s critical floor).
    #[must_use]
    pub fn new(exporter: Arc<dyn StemExporter>, space: Arc<dyn VolumeSpaceProbe>) -> Self {
        Self {
            exporter,
            space,
            headroom: SpaceThresholds::DEFAULT.critical_floor,
        }
    }

    /// Keep at least `bytes` free after an export, rather than the
    /// default.
    #[must_use]
    pub fn with_headroom(mut self, bytes: u64) -> Self {
        self.headroom = bytes;
        self
    }

    /// Export the audio tracks of `source` into a new folder next to it,
    /// calling `progress` as the files are written. See the module
    /// documentation for the order of the checks.
    ///
    /// # Errors
    ///
    /// Why nothing was written.
    pub fn export(
        &self,
        source: &Path,
        progress: &mut dyn FnMut(StemProgress),
        cancel: &CancellationToken,
    ) -> Result<StemsExported, StemFailure> {
        let plan = self.exporter.plan(source).map_err(|error| {
            warn!(%error, "stem export refused");
            StemFailure::Stems(error)
        })?;
        let folder = source
            .parent()
            .filter(|folder| !folder.as_os_str().is_empty())
            .ok_or(StemFailure::NoFolder)?;
        let available = self
            .space
            .space(folder)
            .map_err(StemFailure::Space)?
            .available;
        let needed = plan.output_len().saturating_add(self.headroom);
        if available < needed {
            warn!(
                available,
                needed, "stem export refused: not enough free space"
            );
            return Err(StemFailure::NotEnoughSpace { available, needed });
        }
        let exported = self
            .exporter
            .export(&plan, progress, cancel)
            .map_err(|error| {
                warn!(%error, "stem export failed");
                StemFailure::Stems(error)
            })?;
        info!(
            files = exported.files.len(),
            skipped = exported.skipped.len(),
            bytes = exported.bytes,
            "stems exported"
        );
        Ok(exported)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Mutex;

    use super::*;
    use crate::cancellation::cancellation_pair;
    use crate::ports::remux::stems::{StemPlan, StemRefusal, StemSample, StemTrack};
    use crate::ports::volume_space::VolumeSpace;
    use crate::stand_ins::InMemoryVolumeSpace;

    /// Plans two tracks of `len` bytes each and a refused third, and
    /// records what it was asked.
    struct Fake {
        len: u64,
        plan_error: Option<StemError>,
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

    fn track(number: usize, len: u64, refused: Option<StemRefusal>) -> StemTrack {
        StemTrack {
            number,
            label: format!("Track {number}"),
            file_name: format!("Track {number}.wav"),
            codec: "PCM".into(),
            channels: 2,
            sample_rate: 48_000,
            sample: refused.is_none().then_some(StemSample::I16),
            frames: len / 4,
            output_len: if refused.is_none() { len } else { 0 },
            refused,
        }
    }

    impl StemExporter for Fake {
        fn plan(&self, source: &Path) -> Result<StemPlan, StemError> {
            self.calls.lock().unwrap().push("plan");
            if let Some(error) = self.plan_error.clone() {
                return Err(error);
            }
            Ok(StemPlan {
                source: source.to_path_buf(),
                source_len: 1,
                tracks: vec![
                    track(1, self.len, None),
                    track(2, self.len, None),
                    track(
                        3,
                        self.len,
                        Some(StemRefusal::NoDecoder {
                            codec: "FLAC".into(),
                        }),
                    ),
                ],
            })
        }

        fn export(
            &self,
            plan: &StemPlan,
            progress: &mut dyn FnMut(StemProgress),
            cancel: &CancellationToken,
        ) -> Result<StemsExported, StemError> {
            self.calls.lock().unwrap().push("export");
            if cancel.is_cancelled() {
                return Err(StemError::Cancelled);
            }
            let total = plan.output_len();
            progress(StemProgress {
                file: 2,
                files: 2,
                written: total,
                total,
            });
            let folder = plan.source.with_extension("stems");
            Ok(StemsExported {
                source: plan.source.clone(),
                files: plan
                    .exported()
                    .map(|track| folder.join(&track.file_name))
                    .collect(),
                folder,
                bytes: total,
                skipped: plan
                    .tracks
                    .iter()
                    .filter_map(|track| Some((track.label.clone(), track.refused.clone()?)))
                    .collect(),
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
        PathBuf::from("rec").join("clip.mkv")
    }

    #[test]
    fn stems_are_written_when_the_decoded_tracks_fit_with_the_headroom() {
        let fake = Fake::new(250);
        let probe = space(1_500);
        let service = StemExportService::new(fake.clone(), probe.clone()).with_headroom(1_000);
        let (_keep, cancel) = cancellation_pair();
        let mut seen = Vec::new();
        let done = service
            .export(&source(), &mut |step| seen.push(step), &cancel)
            .unwrap();
        // The refused track takes no room.
        assert_eq!(done.bytes, 500);
        assert_eq!(done.files.len(), 2);
        assert_eq!(done.skipped.len(), 1);
        assert_eq!(seen.last().map(StemProgress::percent), Some(100));
        assert_eq!(fake.calls(), ["plan", "export"]);
        assert_eq!(probe.asked(), vec![PathBuf::from("rec")]);
    }

    #[test]
    fn too_little_space_stops_before_anything_is_written() {
        let fake = Fake::new(250);
        let service = StemExportService::new(fake.clone(), space(1_499)).with_headroom(1_000);
        let (_keep, cancel) = cancellation_pair();
        assert_eq!(
            service.export(&source(), &mut |_| {}, &cancel),
            Err(StemFailure::NotEnoughSpace {
                available: 1_499,
                needed: 1_500
            })
        );
        assert_eq!(fake.calls(), ["plan"]);

        let probe = space(0);
        probe.set(Err(VolumeSpaceError::Unavailable));
        let service = StemExportService::new(fake.clone(), probe);
        assert_eq!(
            service.export(&source(), &mut |_| {}, &cancel),
            Err(StemFailure::Space(VolumeSpaceError::Unavailable))
        );
        assert_eq!(fake.calls(), ["plan", "plan"]);
    }

    #[test]
    fn the_default_headroom_is_the_critical_floor() {
        let floor = SpaceThresholds::DEFAULT.critical_floor;
        let (_keep, cancel) = cancellation_pair();
        let service = StemExportService::new(Fake::new(5), space(floor + 9));
        assert!(matches!(
            service.export(&source(), &mut |_| {}, &cancel),
            Err(StemFailure::NotEnoughSpace { .. })
        ));
        let service = StemExportService::new(Fake::new(5), space(floor + 10));
        assert!(service.export(&source(), &mut |_| {}, &cancel).is_ok());
    }

    #[test]
    fn refusals_of_the_exporter_and_a_missing_folder_are_reported() {
        let (_keep, cancel) = cancellation_pair();
        let refusing = Arc::new(Fake {
            len: 10,
            plan_error: Some(StemError::NothingDecodable(StemRefusal::NeedsWindows {
                codec: "AAC".into(),
            })),
            calls: Mutex::new(Vec::new()),
        });
        let service = StemExportService::new(refusing.clone(), space(u64::MAX));
        let refused = service.export(&source(), &mut |_| {}, &cancel);
        assert_eq!(
            refused.as_ref().map_err(ToString::to_string),
            Err(
                "No audio track can be exported: AAC tracks can be exported on Windows only."
                    .to_owned()
            )
        );
        assert_eq!(refusing.calls(), ["plan"]);

        let service = StemExportService::new(Fake::new(10), space(u64::MAX));
        assert_eq!(
            service.export(Path::new("clip.mkv"), &mut |_| {}, &cancel),
            Err(StemFailure::NoFolder)
        );
    }

    #[test]
    fn a_cancelled_export_is_reported() {
        let (canceller, cancel) = cancellation_pair();
        canceller.cancel();
        let service = StemExportService::new(Fake::new(10), space(u64::MAX));
        assert_eq!(
            service.export(&source(), &mut |_| {}, &cancel),
            Err(StemFailure::Stems(StemError::Cancelled))
        );
    }
}
