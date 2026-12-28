//! The outputs saved beside a recording (`TASK.md` 8.7): the replay save,
//! the screenshot, the recordings library with its remux and its stem
//! export (ADR-0204), and the file actions the library offers (ADR-0121,
//! ADR-0122).
//!
//! The views reach them through `UiServices::media`. Each one is
//! optional: without it the Production tab keeps its control disabled and
//! says why. The library lists through the application's
//! [`RecordingLibrary`] port (ADR-0228); its tab plays videos with a
//! [`ClipPlayer`] and shows still pictures with a [`PictureReader`]
//! (ADR-0354). For the rest the composition root
//! hands over the application services ([`ScreenshotService`],
//! [`RemuxService`], [`StemExportService`], [`RecordingTrash`]), which
//! implement the traits here, or adapters of its own. Every call but the folder opener's
//! blocks on the disk, so the views make them on the background executor.
//! Paths reach the screen, never the logs.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::App;
use openrecord_application::cancellation::CancellationToken;
use openrecord_application::ports::clip_book::ClipBook;
use openrecord_application::ports::clip_notice::ClipFeedback;
use openrecord_application::ports::clip_player::ClipPlayer;
use openrecord_application::ports::clips::ClipStatus;
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::preferences::ClipLength;
use openrecord_application::ports::recording_library::RecordingLibrary;
use openrecord_application::ports::remux::edit::TallFrame;
use openrecord_application::ports::remux::stems::{StemProgress, StemsExported};
use openrecord_application::ports::remux::Remuxed;
use openrecord_application::ports::startup_recovery::ActiveOutputs;
use openrecord_application::services::library_pictures::LibraryPictures;
use openrecord_application::services::picture_fit::Fitted;
use openrecord_application::services::recording_library::RecordingTrash;
use openrecord_application::services::remux::stems::{StemExportService, StemFailure};
use openrecord_application::services::remux::{RemuxFailure, RemuxService};
use openrecord_application::services::screenshot::{
    Screenshot, ScreenshotError, ScreenshotService,
};

/// Saves what the replay buffer holds (ADR-0121) as a file in the
/// recordings folder.
pub trait ReplaySaver: Send + Sync {
    /// Write the replay, or the last seconds `length` asks for, and return
    /// the file, once it is complete on disk.
    /// Blocks until then: call it from a background executor.
    ///
    /// # Errors
    ///
    /// Why nothing was saved, as one sentence for the user's screen
    /// without a path (the buffer holds nothing yet, the folder refused,
    /// the disk is full…).
    fn save(&self, length: ClipLength) -> Result<PathBuf, String>;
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

    /// Keep only the part of `source` between the two times, in a new file
    /// next to it, without encoding it again (ADR-0390). Blocks as
    /// [`Self::remux`] does.
    ///
    /// # Errors
    ///
    /// Why nothing was written.
    fn cut(
        &self,
        source: &Path,
        part: (Duration, Duration),
        cancel: &CancellationToken,
    ) -> Result<Remuxed, RemuxFailure>;

    /// Whether pictures can be encoded again here, for
    /// [`Self::cut_exact`] and [`Self::tall`].
    fn edits(&self) -> bool;

    /// As [`Self::cut`], from the exact picture of the first time to the
    /// exact one of the second: only the pictures that needs are encoded
    /// (ADR-0405).
    ///
    /// # Errors
    ///
    /// Why nothing was written; [`RemuxFailure::leaves_keyframes`] says
    /// whether [`Self::cut`] is still possible.
    fn cut_exact(
        &self,
        source: &Path,
        part: (Duration, Duration),
        cancel: &CancellationToken,
    ) -> Result<Remuxed, RemuxFailure>;

    /// Write a vertical version, 9:16, of the part of `source` between the
    /// two times: what `frame` shows of each picture, encoded again
    /// (ADR-0406).
    ///
    /// # Errors
    ///
    /// Why nothing was written.
    fn tall(
        &self,
        source: &Path,
        part: (Duration, Duration),
        frame: TallFrame,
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

    fn cut(
        &self,
        source: &Path,
        part: (Duration, Duration),
        cancel: &CancellationToken,
    ) -> Result<Remuxed, RemuxFailure> {
        RemuxService::cut(self, source, part, cancel)
    }

    fn edits(&self) -> bool {
        RemuxService::edits(self)
    }

    fn cut_exact(
        &self,
        source: &Path,
        part: (Duration, Duration),
        cancel: &CancellationToken,
    ) -> Result<Remuxed, RemuxFailure> {
        RemuxService::cut_exact(self, source, part, cancel)
    }

    fn tall(
        &self,
        source: &Path,
        part: (Duration, Duration),
        frame: TallFrame,
        cancel: &CancellationToken,
    ) -> Result<Remuxed, RemuxFailure> {
        RemuxService::tall(self, source, part, frame, cancel)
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

/// Moves a recording the user chose to delete to the system's recycle
/// bin, after the library asked (ADR-0228).
pub trait RecordingFiles: Send + Sync {
    /// Whether this system has no recycle bin Open Record reaches: the
    /// library then keeps Delete disabled and says why.
    fn trash_unsupported(&self) -> bool;

    /// Move the recording at `path` and what only it uses (its recovery
    /// journal, its dismissal marker) to the recycle bin. Never called for
    /// a file being recorded. Blocks on the disk.
    ///
    /// # Errors
    ///
    /// Why the file is still there, or that the system removed it for good
    /// instead of recycling it, as one sentence for the user's screen
    /// without a path.
    fn delete(&self, path: &Path) -> Result<(), String>;
}

impl RecordingFiles for RecordingTrash {
    fn trash_unsupported(&self) -> bool {
        self.unsupported_on().is_some()
    }

    fn delete(&self, path: &Path) -> Result<(), String> {
        self.recycle(path).map_err(|failure| failure.to_string())
    }
}

/// Reads the still pictures of the Library tab (ADR-0354): a screenshot,
/// and the first picture of a video. Both calls block, and have closed the
/// file when they return.
pub trait PictureReader: Send + Sync {
    /// The image at `path`, made to fit `room`, in pixels.
    ///
    /// # Errors
    ///
    /// Why it cannot be shown, in one sentence without a path.
    fn photo(&self, path: &Path, room: (u32, u32)) -> Result<Fitted, String>;

    /// The first picture of the video at `path`, made to fit `room`.
    ///
    /// # Errors
    ///
    /// Why it cannot be shown, in one sentence without a path.
    fn first_picture(&self, path: &Path, room: (u32, u32)) -> Result<Fitted, String>;
}

impl PictureReader for LibraryPictures {
    fn photo(&self, path: &Path, room: (u32, u32)) -> Result<Fitted, String> {
        LibraryPictures::photo(self, path, room)
    }

    fn first_picture(&self, path: &Path, room: (u32, u32)) -> Result<Fitted, String> {
        LibraryPictures::first_picture(self, path, room)
    }
}

/// Shows a folder or a file in the system's file manager. The two
/// openers are called on the UI thread: they hand the request to the
/// platform and return.
pub trait FolderOpener: Send + Sync {
    /// Open `folder` itself.
    fn open_folder(&self, folder: &Path, cx: &App);

    /// Open the folder of `file`, with the file selected where the system
    /// can.
    fn show_file(&self, file: &Path, cx: &App);

    /// Whether `file` is still there, so Show in folder can say when it
    /// is not. Reads the disk: call it from a background executor.
    fn is_there(&self, file: &Path) -> bool;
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

    fn is_there(&self, file: &Path) -> bool {
        file.symlink_metadata().is_ok()
    }
}

/// The outputs saved beside a recording, each `None` when this build or
/// this computer cannot make it.
#[derive(Clone)]
pub struct MediaServices {
    /// The Replay control's save.
    pub replay: Option<Arc<dyn ReplaySaver>>,
    /// Whether the last moments are kept with no recording and no stream
    /// (ADR-0364). Without it Settings does not offer to.
    pub clips: Option<Arc<dyn ClipStatus>>,
    /// What tells the player a clip was saved, over the game.
    pub feedback: Option<Arc<dyn ClipFeedback>>,
    /// The Screenshot control's save.
    pub screenshot: Option<Arc<dyn ScreenshotTaker>>,
    /// The recordings library's list.
    pub library: Option<Arc<dyn RecordingLibrary>>,
    /// The Library tab's list of screenshots.
    pub screenshots: Option<Arc<dyn RecordingLibrary>>,
    /// The Library tab's player.
    pub player: Option<Arc<dyn ClipPlayer>>,
    /// What plays a video on its card in the Library tab while the pointer
    /// rests there: a player without sound, apart from the other.
    pub glance: Option<Arc<dyn ClipPlayer>>,
    /// The Library tab's photo viewer and thumbnails.
    pub pictures: Option<Arc<dyn PictureReader>>,
    /// The files being written, which the library lists without reading.
    /// Without it the library takes the recorder's running file alone.
    pub in_progress: Option<Arc<dyn ActiveOutputs>>,
    /// The library's Convert to MP4, its parts and its vertical versions.
    pub remux: Option<Arc<dyn RecordingRemuxer>>,
    /// The library's Export stems.
    pub stems: Option<Arc<dyn RecordingStemExporter>>,
    /// The library's Delete.
    pub files: Option<Arc<dyn RecordingFiles>>,
    /// The favourites, the clips and the programs remembered (ADR-0389).
    pub book: Option<Arc<dyn ClipBook>>,
    /// Whether the Mobile canvas can be clipped beside the program's
    /// (ADR-0392).
    pub clips_mobile: bool,
    /// Whether this build tells which game is in full screen.
    pub knows_games: bool,
    /// The library's Open folder and Show in folder.
    pub opener: Arc<dyn FolderOpener>,
}

impl MediaServices {
    /// None of the outputs; folders open through the system.
    #[must_use]
    pub fn none() -> Self {
        Self {
            replay: None,
            clips: None,
            feedback: None,
            screenshot: None,
            library: None,
            screenshots: None,
            player: None,
            glance: None,
            pictures: None,
            in_progress: None,
            remux: None,
            stems: None,
            files: None,
            book: None,
            clips_mobile: false,
            knows_games: false,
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
            .field("clips", &self.clips.is_some())
            .field("screenshot", &self.screenshot.is_some())
            .field("library", &self.library.is_some())
            .field("screenshots", &self.screenshots.is_some())
            .field("player", &self.player.is_some())
            .field("glance", &self.glance.is_some())
            .field("pictures", &self.pictures.is_some())
            .field("in_progress", &self.in_progress.is_some())
            .field("remux", &self.remux.is_some())
            .field("stems", &self.stems.is_some())
            .field("files", &self.files.is_some())
            .field("book", &self.book.is_some())
            .field("clips_mobile", &self.clips_mobile)
            .field("knows_games", &self.knows_games)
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
        assert!(media.screenshots.is_none());
        assert!(media.player.is_none());
        assert!(media.pictures.is_none());
        assert!(media.remux.is_none());
        assert!(media.stems.is_none());
        assert!(media.files.is_none());
        let debug = format!("{media:?}");
        assert!(debug.contains("replay: false"), "{debug}");
    }
}
