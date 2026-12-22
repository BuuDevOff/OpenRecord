//! The outputs saved beside a recording (`TASK.md` 8.7), as the
//! Production tab reaches them (ADR-0121, ADR-0122).
//!
//! - [`screenshots`] saves the program preview's latest frame as PNG into
//!   the recordings folder.
//! - [`library`] lists the recordings folder through a recovery scanner of
//!   its own, which only reads.
//! - [`remux`] copies a finished recording into a classic MP4 when the
//!   user asks from the library.
//! - [`stems`] writes each audio track of a finished recording to a WAV
//!   file of its own when the user asks from the library (ADR-0204): PCM
//!   as it is, AAC through Media Foundation on Windows.
//! - [`ReplayControl`] hands the recording module's replay save to the
//!   Replay control.
//! - [`RecordingDeleter`] removes a recording the user chose to delete in
//!   the library, with its recovery journal and dismissal marker, never a
//!   file being recorded.
//!
//! Each one keeps free at least the critical level of the disk space
//! settings ([`headroom`], ADR-0084), read when it is built, so none of
//! them brings a running recording to its low-space stop. Nothing here
//! logs a path.

use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use openrecord_application::ports::preferences::{DiskSpaceLimits, PreferencesStore};
use openrecord_application::ports::program::ProgramPreview;
use openrecord_application::ports::recorder::RecordingFolder;
use openrecord_application::ports::startup_recovery::ActiveOutputs;
use openrecord_application::services::recording_library::RecordingLibraryService;
use openrecord_application::services::recordings_folder::RecordingsFolderService;
use openrecord_application::services::remux::stems::StemExportService;
use openrecord_application::services::remux::RemuxService;
use openrecord_application::services::screenshot::ScreenshotService;
use openrecord_audio_codecs::stems::StemCodecs;
use openrecord_muxing::{FileRemuxer, FileStemExporter};
use openrecord_recovery::{journal_path_for, FileRecovery};
use openrecord_storage::{FsScreenshotWriter, FsVolumeSpace};
use openrecord_ui::media::{RecordingFiles, ReplaySaver};
use openrecord_ui::{MediaServices, UiServices};
use tracing::{info, warn};

/// The extension of the marker a dismissal writes next to a recording
/// (ADR-0126): `clip.mp4.ordismissed`.
const DISMISSAL_EXTENSION: &str = "ordismissed";

/// What the user reads when the recording is being written.
pub const STILL_RECORDING: &str = "This recording is still being written.";

/// What the user reads when the recording could not be removed.
pub const NOT_DELETED: &str = "The recording could not be deleted.";

/// The outputs saved beside a recording that the Production tab offers
/// (ADR-0121, ADR-0122): the replay of `program` and screenshots of the
/// program preview of `services`, saved into `folder`, and the recordings
/// library of `folder`, which lists the files `outputs` names as being
/// written without reading them, converts a recording to classic MP4,
/// exports its audio tracks as WAV files and deletes one. Each leaves the critical level of the disk space settings
/// free. The replay buffer takes the length and cap kept in the
/// preferences now; the composition root has it follow a change
/// (`Program::follow_replay_settings`).
#[must_use]
pub fn services(
    services: &UiServices,
    folder: &Arc<RecordingsFolderService>,
    outputs: &Arc<crate::recovery::OutputsInUse>,
    program: &crate::recording::Program,
) -> MediaServices {
    let headroom = headroom(services.preferences.as_ref());
    let replay = program.replay_saver(Arc::clone(folder) as _, services.preferences.as_ref());
    MediaServices {
        replay: Some(Arc::new(ReplayControl::new(move || {
            replay
                .save()
                .map(|saved| saved.path)
                .map_err(|error| error.to_string())
        })) as _),
        screenshot: Some(screenshots(
            Arc::clone(&services.preview),
            Arc::clone(folder) as _,
            headroom,
        ) as _),
        library: Some(library() as _),
        in_progress: Some(Arc::clone(outputs) as _),
        remux: Some(remux(headroom) as _),
        stems: Some(stems(headroom) as _),
        files: Some(Arc::new(RecordingDeleter::new(Arc::clone(outputs) as _)) as _),
        ..MediaServices::none()
    }
}

/// The critical level of the disk space settings in `preferences`, the
/// defaults when none are kept or they cannot be read: what the outputs
/// of this module leave free.
#[must_use]
pub fn headroom(preferences: &dyn PreferencesStore) -> u64 {
    let limits = match preferences.disk_space_limits() {
        Ok(limits) => limits.unwrap_or_default(),
        Err(error) => {
            warn!(%error, "the disk space levels could not be read; using the defaults");
            DiskSpaceLimits::DEFAULT
        }
    };
    limits.thresholds().critical_floor
}

/// Screenshots of `preview` into `folder`, leaving `headroom` bytes free.
#[must_use]
pub fn screenshots(
    preview: Arc<dyn ProgramPreview>,
    folder: Arc<dyn RecordingFolder>,
    headroom: u64,
) -> Arc<ScreenshotService> {
    Arc::new(
        ScreenshotService::new(
            preview,
            folder,
            Arc::new(FsVolumeSpace),
            Arc::new(FsScreenshotWriter),
        )
        .with_headroom(headroom),
    )
}

/// The recordings library, read by a recovery scanner of its own.
#[must_use]
pub fn library() -> Arc<RecordingLibraryService> {
    Arc::new(RecordingLibraryService::new(Arc::new(
        FileRecovery::default(),
    )))
}

/// Remuxes the library asks for, leaving `headroom` bytes free.
#[must_use]
pub fn remux(headroom: u64) -> Arc<RemuxService> {
    Arc::new(
        RemuxService::new(Arc::new(FileRemuxer), Arc::new(FsVolumeSpace)).with_headroom(headroom),
    )
}

/// Stem exports the library asks for, decoded by the codecs of this
/// host, leaving `headroom` bytes free.
#[must_use]
pub fn stems(headroom: u64) -> Arc<StemExportService> {
    let exporter = FileStemExporter::new(Arc::new(StemCodecs::new()));
    Arc::new(
        StemExportService::new(Arc::new(exporter), Arc::new(FsVolumeSpace)).with_headroom(headroom),
    )
}

/// The Replay control's save: `save` writes the replay and returns its
/// file, or one sentence for the user.
pub struct ReplayControl<F>(F);

impl<F> ReplayControl<F>
where
    F: Fn() -> Result<PathBuf, String> + Send + Sync,
{
    /// The save `save` makes.
    #[must_use]
    pub fn new(save: F) -> Self {
        Self(save)
    }
}

impl<F> ReplaySaver for ReplayControl<F>
where
    F: Fn() -> Result<PathBuf, String> + Send + Sync,
{
    fn save(&self) -> Result<PathBuf, String> {
        (self.0)()
    }
}

/// Deletes recordings from the library: the file, then its recovery
/// journal and its dismissal marker when they are there. A file listed
/// as being written is refused.
pub struct RecordingDeleter {
    in_progress: Arc<dyn ActiveOutputs>,
}

impl std::fmt::Debug for RecordingDeleter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecordingDeleter").finish_non_exhaustive()
    }
}

impl RecordingDeleter {
    /// Deletes recordings, never one `in_progress` lists.
    #[must_use]
    pub fn new(in_progress: Arc<dyn ActiveOutputs>) -> Self {
        Self { in_progress }
    }
}

impl RecordingFiles for RecordingDeleter {
    fn delete(&self, path: &Path) -> Result<(), String> {
        if self
            .in_progress
            .in_progress()
            .files
            .iter()
            .any(|file| file == path)
        {
            warn!("a recording being written was not deleted");
            return Err(STILL_RECORDING.to_owned());
        }
        // The recording first: when it stays, so do the files that
        // describe it.
        remove_if_present(path)?;
        remove_if_present(&journal_path_for(path))?;
        remove_if_present(&marker_path(path))?;
        info!("a recording was deleted");
        Ok(())
    }
}

/// `clip.mp4.ordismissed` for `clip.mp4`.
fn marker_path(media: &Path) -> PathBuf {
    let mut name = media.file_name().map_or_else(OsString::new, OsString::from);
    name.push(".");
    name.push(DISMISSAL_EXTENSION);
    media.with_file_name(name)
}

/// Remove `path`; a file already gone is not an error.
fn remove_if_present(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => {
            warn!(kind = ?error.kind(), "a recording's file could not be deleted");
            Err(NOT_DELETED.to_owned())
        }
    }
}

#[cfg(test)]
#[path = "media_tests.rs"]
mod tests;
