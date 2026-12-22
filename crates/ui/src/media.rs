//! The outputs saved beside a recording (`TASK.md` 8.7): the replay save,
//! the screenshot, the recordings library with its remux and its stem
//! export (ADR-0204), and the file actions the library offers (ADR-0121,
//! ADR-0122).
//!
//! The views reach them through `UiServices::media`. Each one is
//! optional: without it the Production tab keeps its control disabled and
//! says why. The composition root hands over the
//! application services ([`ScreenshotService`],
//! [`RecordingLibraryService`], [`RemuxService`], [`StemExportService`]),
//! which implement the
//! traits here, or adapters of its own. Every call but the folder opener's
//! blocks on the disk, so the views make them on the background executor.
//! Paths reach the screen, never the logs.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::App;
use openrecord_application::cancellation::CancellationToken;
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::remux::stems::{StemProgress, StemsExported};
use openrecord_application::ports::remux::Remuxed;
use openrecord_application::ports::startup_recovery::ActiveOutputs;
use openrecord_application::services::recording_library::{
    Library, LibraryError, RecordingLibraryService,
};
use openrecord_application::services::remux::stems::{StemExportService, StemFailure};
use openrecord_application::services::remux::{RemuxFailure, RemuxService};
use openrecord_application::services::screenshot::{
    Screenshot, ScreenshotError, ScreenshotService,
};

/// Saves what the replay buffer holds (ADR-0121) as a file in the
/// recordings folder.
pub trait ReplaySaver: Send + Sync {
    /// Write the replay and return the file, once it is complete on disk.
    /// Blocks until then: call it from a background executor.
    ///
    /// # Errors
    ///
    /// Why nothing was saved, as one sentence for the user's screen
    /// without a path (the buffer holds nothing yet, the folder refused,
    /// the disk is full…).
    fn save(&self) -> Result<PathBuf, String>;
}

/// Saves the program's latest frame as an image (ADR-0122).
pub trait ScreenshotTaker: Send + Sync {
    /// Save the picture; blocks on the disk.
    ///
    /// # Errors
    ///
    /// Why nothing was saved.
    fn take(&self) -> Result<Screenshot, ScreenshotError>;
}

impl ScreenshotTaker for ScreenshotService {
    fn take(&self) -> Result<Screenshot, ScreenshotError> {
        ScreenshotService::take(self)
    }
}

/// Lists the recordings of a folder (ADR-0122).
pub trait RecordingLister: Send + Sync {
    /// The recordings of `folder`; the files of `in_progress` are being
    /// written and are listed without being read. Reads the disk.
    ///
    /// # Errors
    ///
    /// When the folder cannot be read.
    fn list(&self, folder: &Path, in_progress: &[PathBuf]) -> Result<Library, LibraryError>;
}

impl RecordingLister for RecordingLibraryService {
    fn list(&self, folder: &Path, in_progress: &[PathBuf]) -> Result<Library, LibraryError> {
        RecordingLibraryService::list(self, folder, in_progress)
    }
}

/// Copies a finished recording into another container (ADR-0122).
pub trait RecordingRemuxer: Send + Sync {
    /// The containers recordings can be copied to.
    fn targets(&self) -> Vec<Container>;

    /// Copy `source` into a new file of `target` next to it, after a free
    /// space check; the recording is only read. Blocks until written or
    /// cancelled.
    ///
    /// # Errors
    ///
    /// Why nothing was written.
    fn remux(
        &self,
        source: &Path,
        target: Container,
        cancel: &CancellationToken,
    ) -> Result<Remuxed, RemuxFailure>;
}

impl RecordingRemuxer for RemuxService {
    fn targets(&self) -> Vec<Container> {
        RemuxService::targets(self)
    }

    fn remux(
        &self,
        source: &Path,
        target: Container,
        cancel: &CancellationToken,
    ) -> Result<Remuxed, RemuxFailure> {
        RemuxService::remux(self, source, target, cancel)
    }
}

/// Writes each audio track of a finished recording to a WAV file of its
/// own (ADR-0204).
pub trait RecordingStemExporter: Send + Sync {
    /// Export the audio tracks of `source` into a new folder next to it,
    /// after a free space check, calling `progress` as the files are
    /// written; the recording is only read. Blocks until written or
    /// cancelled.
    ///
    /// # Errors
    ///
    /// Why nothing was written.
    fn export(
        &self,
        source: &Path,
        progress: &mut dyn FnMut(StemProgress),
        cancel: &CancellationToken,
    ) -> Result<StemsExported, StemFailure>;
}

impl RecordingStemExporter for StemExportService {
    fn export(
        &self,
        source: &Path,
        progress: &mut dyn FnMut(StemProgress),
        cancel: &CancellationToken,
    ) -> Result<StemsExported, StemFailure> {
        StemExportService::export(self, source, progress, cancel)
    }
}

/// Removes a recording the user chose to delete, after the library asked.
pub trait RecordingFiles: Send + Sync {
    /// Remove the recording at `path` and what only it uses (its recovery
    /// journal). Never called for a file being recorded. Blocks on the
    /// disk.
    ///
    /// # Errors
    ///
    /// Why the file is still there, as one sentence for the user's screen
    /// without a path.
    fn delete(&self, path: &Path) -> Result<(), String>;
}

/// Shows a folder or a file in the system's file manager. Called on the
/// UI thread: it hands the request to the platform and returns.
pub trait FolderOpener: Send + Sync {
    /// Open `folder` itself.
    fn open_folder(&self, folder: &Path, cx: &App);

    /// Open the folder of `file`, with the file selected where the system
    /// can.
    fn show_file(&self, file: &Path, cx: &App);
}

/// The file manager, through GPUI's platform calls.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemFolderOpener;

impl FolderOpener for SystemFolderOpener {
    fn open_folder(&self, folder: &Path, cx: &App) {
        cx.open_with_system(folder);
    }

    fn show_file(&self, file: &Path, cx: &App) {
        cx.reveal_path(file);
    }
}

/// The outputs saved beside a recording, each `None` when this build or
/// this computer cannot make it.
#[derive(Clone)]
pub struct MediaServices {
    /// The Replay control's save.
    pub replay: Option<Arc<dyn ReplaySaver>>,
    /// The Screenshot control's save.
    pub screenshot: Option<Arc<dyn ScreenshotTaker>>,
    /// The recordings library's list.
    pub library: Option<Arc<dyn RecordingLister>>,
    /// The files being written, which the library lists without reading.
    /// Without it the library takes the recorder's running file alone.
    pub in_progress: Option<Arc<dyn ActiveOutputs>>,
    /// The library's Convert to MP4.
    pub remux: Option<Arc<dyn RecordingRemuxer>>,
    /// The library's Export stems.
    pub stems: Option<Arc<dyn RecordingStemExporter>>,
    /// The library's Delete.
    pub files: Option<Arc<dyn RecordingFiles>>,
    /// The library's Open folder and Show in folder.
    pub opener: Arc<dyn FolderOpener>,
}

impl MediaServices {
    /// None of the outputs; folders open through the system.
    #[must_use]
    pub fn none() -> Self {
        Self {
            replay: None,
            screenshot: None,
            library: None,
            in_progress: None,
            remux: None,
            stems: None,
            files: None,
            opener: Arc::new(SystemFolderOpener),
        }
    }
}

impl Default for MediaServices {
    fn default() -> Self {
        Self::none()
    }
}

impl std::fmt::Debug for MediaServices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MediaServices")
            .field("replay", &self.replay.is_some())
            .field("screenshot", &self.screenshot.is_some())
            .field("library", &self.library.is_some())
            .field("in_progress", &self.in_progress.is_some())
            .field("remux", &self.remux.is_some())
            .field("stems", &self.stems.is_some())
            .field("files", &self.files.is_some())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_offered_by_default_and_the_debug_output_holds_no_path() {
        let media = MediaServices::default();
        assert!(media.replay.is_none());
        assert!(media.screenshot.is_none());
        assert!(media.library.is_none());
        assert!(media.remux.is_none());
        assert!(media.stems.is_none());
        assert!(media.files.is_none());
        let debug = format!("{media:?}");
        assert!(debug.contains("replay: false"), "{debug}");
    }
}
