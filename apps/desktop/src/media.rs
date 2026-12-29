//! The outputs saved beside a recording (`TASK.md` 8.7), as the
//! Production tab reaches them (ADR-0121, ADR-0122).
//!
//! - [`screenshots`] saves the latest picture on air the Production tab
//!   drew ([`OnAirPicture`]) as PNG into the recordings folder.
//! - [`library`] lists the recordings folder through a recovery scanner of
//!   its own, which only reads.
//! - [`remux`] copies a finished recording into a classic MP4 when the
//!   user asks from the library.
//! - [`stems`] writes each audio track of a finished recording to a WAV
//!   file of its own when the user asks from the library (ADR-0204): PCM
//!   as it is, AAC through Media Foundation on Windows.
//! - [`ReplayControl`] hands the recording module's replay save to the
//!   Replay control.
//! - [`player`] and [`pictures`] show, in the Library tab, the videos
//!   and the screenshots Open Record made (ADR-0354): the player reads a
//!   file only once the user chose it, and opens the default listening
//!   device only while it plays one with sound.
//! - [`trash`] moves a recording the user chose to delete in the library
//!   to the system's recycle bin, with its recovery journal and dismissal
//!   marker, never a file being recorded (ADR-0228).
//!
//! Each one keeps free at least the critical level of the disk space
//! settings ([`headroom`], ADR-0084), read when it is built, so none of
//! them brings a running recording to its low-space stop. While the
//! replay, a remux or a stem export writes, a free-space watch of its own
//! ([`output_space_watch`], ADR-0261) reads the folder every 2 seconds:
//! the replay holds an emergency reserve and gets it back to finish, a
//! remux or an export stops under the stop level and removes what it
//! began, and each one says why. Nothing here logs a path.
//!
//! The library's conversions and stem exports run as [`RemuxJobs`]
//! ([`LibraryJob`]): the app's exit cancels them and waits until they
//! have removed what they began.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::cancellation::CancellationToken;
use openrecord_application::ports::clip_import::{
    ClipImportError, ClipImporter, ClipsBrought, ClipsFound,
};
use openrecord_application::ports::clip_player::{ClipPlayer, ClipSounds};
use openrecord_application::ports::emergency_reserve::EmergencyReserve;
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::preferences::{ClipLength, DiskSpaceLimits, PreferencesStore};
use openrecord_application::ports::program::{PreviewFrame, PreviewStatus, ProgramPreview};
use openrecord_application::ports::recorder::RecordingFolder;
use openrecord_application::ports::recycle_bin::RecycleBin;
use openrecord_application::ports::remux::edit::TallFrame;
use openrecord_application::ports::remux::stems::{StemError, StemProgress, StemsExported};
use openrecord_application::ports::remux::{RemuxError, Remuxed};
use openrecord_application::ports::startup_recovery::ActiveOutputs;
use openrecord_application::ports::volume_space::VolumeSpaceProbe;
use openrecord_application::services::clip_import::ClipImport;
use openrecord_application::services::clip_player::ClipPlayerService;
use openrecord_application::services::library_pictures::LibraryPictures;
use openrecord_application::services::profile_import::ProfileImport;
use openrecord_application::services::program_output::ProgramOutputs;
use openrecord_application::services::recorder_space::OutputSpaceWatch;
use openrecord_application::services::recording_library::RecordingTrash;
use openrecord_application::services::recordings_folder::{MediaKind, RecordingsFolderService};
use openrecord_application::services::remux::edit::{EditEncoders, EditPorts};
use openrecord_application::services::remux::stems::{StemExportService, StemFailure};
use openrecord_application::services::remux::{RemuxFailure, RemuxService};
use openrecord_application::services::screenshot::ScreenshotService;
use openrecord_application::services::studio::StudioService;
use openrecord_audio_codecs::stems::StemCodecs;
use openrecord_capture::ImageFileLoader;
use openrecord_muxing::{FileRemuxer, FileStemExporter};
use openrecord_platform::{SystemClipSignals, SystemRecycleBin};
use openrecord_recovery::{FileRecordingLibrary, JOURNAL_EXTENSION};
use openrecord_storage::paths::data_dir;
use openrecord_storage::{
    FsEmergencyReserve, FsLibraryIndex, FsOtherProgramClips, FsScreenshotLibrary,
    FsScreenshotWriter, FsVolumeSpace, ObsStudioProfiles, LIBRARY_INDEX_FILE,
};
use openrecord_ui::media::{RecordingRemuxer, RecordingStemExporter, ReplaySaver};
use openrecord_ui::{MediaServices, OtherProgramServices, Persistence, UiServices};
use tracing::warn;

use crate::clip_feedback::ClipTold;
use crate::clip_shelf::ClipShelf;
use crate::recording::{RemuxJobs, ReplaySaveError};

/// The extension of the marker a dismissal writes next to a recording
/// (ADR-0126): `clip.mp4.ordismissed`.
const DISMISSAL_EXTENSION: &str = "ordismissed";

/// The largest picture the Library tab reads: an uncompressed screenshot
/// of an 8K canvas is about 133 MB.
const LARGEST_PICTURE: u64 = 256 * 1024 * 1024;

/// The outputs saved beside a recording that the Production tab offers
/// (ADR-0121, ADR-0122): the replay of `program` and screenshots of what
/// `services` draw of the program, saved into `folder`, and the recordings
/// library of `folder`, which lists the files `outputs` names as being
/// written without reading them, converts a recording to classic MP4,
/// exports its audio tracks as WAV files, both as `jobs` the exit cancels,
/// and moves one to the recycle bin. Each leaves the critical level of the
/// disk space settings free. The replay buffer takes the length and cap kept in the
/// preferences now; the composition root has it follow a change
/// (`Program::follow_replay_settings`). The replay's saver comes with
/// them: it also saves what the viewers of a delayed stream did not see
/// (ADR-0300), and says when only one of `canvases` runs, whose picture
/// the replay does not keep. `shelf` names a clip after its game,
/// remembers it and keeps the clips within the user's limit (ADR-0389).
#[must_use]
pub fn services(
    services: &UiServices,
    folder: &Arc<RecordingsFolderService>,
    outputs: &Arc<crate::recovery::OutputsInUse>,
    program: &crate::recording::Program,
    shelf: &ClipShelf,
    jobs: &Arc<RemuxJobs>,
    canvases: Option<&crate::recording::canvases::Canvases>,
) -> (MediaServices, Arc<crate::recording::ReplaySaver>) {
    let headroom = headroom(services.preferences.as_ref());
    let watch = output_space_watch(Arc::clone(&services.preferences));
    let saver = Arc::new(
        program
            .replay_saver(
                folder.kept_in(MediaKind::Replay),
                services.preferences.as_ref(),
            )
            .with_space_watch(Arc::clone(&watch))
            .with_outputs_in_use(Arc::clone(outputs))
            .with_clip_choices(Arc::clone(&services.preferences))
            .with_games(shelf.games())
            .with_canvases(canvases.map(crate::recording::canvases::Canvases::outputs)),
    );
    let replay = Arc::clone(&saver);
    let trash = Arc::new(trash(Arc::new(SystemRecycleBin), Arc::clone(outputs) as _));
    let kept = shelf.kept(Arc::clone(&trash), Arc::clone(&services.preferences));
    let media = MediaServices {
        replay: Some(Arc::new(ReplayControl::new(move |length| {
            let written = replay
                .save_clips(length)
                .map_err(|error| error.to_string())?;
            let mut paths = written.clips.into_iter().map(|clip| kept(clip.path));
            // The window shows one: the program's when it is there.
            let first = paths.next();
            paths.for_each(drop);
            match (first, written.missed) {
                (Some(path), None) => Ok(path),
                (_, missed) => Err(missed.unwrap_or(ReplaySaveError::Empty).to_string()),
            }
        })) as _),
        feedback: Some(Arc::new(ClipTold::new(
            SystemClipSignals::new(),
            Arc::clone(&services.preferences),
            on_air(program, canvases),
        )) as _),
        screenshot: Some(screenshots(
            Arc::new(OnAirPicture::of(services)),
            folder.kept_in(MediaKind::Screenshot),
            headroom,
        ) as _),
        library: Some(library_at_run(services.preferences_persistence, data_dir()) as _),
        screenshots: Some(Arc::new(FsScreenshotLibrary) as _),
        player: player(),
        glance: glance(),
        pictures: Some(Arc::new(pictures()) as _),
        in_progress: Some(Arc::clone(outputs) as _),
        remux: Some(Arc::new(LibraryJob {
            inner: Arc::new(remux(headroom, Some(Arc::clone(&watch))).with_edits(edits(
                program.edit_encoders(Arc::clone(&services.preferences)),
            ))),
            jobs: Arc::clone(jobs),
        }) as _),
        stems: Some(Arc::new(LibraryJob {
            inner: stems(headroom, Some(watch)),
            jobs: Arc::clone(jobs),
        }) as _),
        files: Some(trash as _),
        book: Some(shelf.book()),
        clips_mobile: canvases.is_some(),
        knows_games: shelf.games().is_some(),
        ..MediaServices::none()
    };
    (media, saver)
}

/// Whether `program` or one of the `canvases` beside it records or streams.
pub(crate) fn on_air(
    program: &crate::recording::Program,
    canvases: Option<&crate::recording::canvases::Canvases>,
) -> impl Fn() -> bool + Send + Sync + 'static {
    let outputs = Arc::clone(&program.outputs);
    let canvases = canvases.map(crate::recording::canvases::Canvases::outputs);
    let runs = |outputs: &ProgramOutputs| outputs.is_recording() || outputs.is_streaming();
    move || {
        runs(&outputs)
            || canvases
                .as_ref()
                .is_some_and(|canvases| canvases.beside().iter().any(|beside| runs(beside)))
    }
}

/// The critical level of the disk space settings in `preferences`, the
/// defaults when none are kept or they cannot be read: what the outputs
/// of this module leave free.
#[must_use]
pub fn headroom(preferences: &dyn PreferencesStore) -> u64 {
    space_limits(preferences).thresholds().critical_floor
}

/// The disk space levels `preferences` keep, the defaults when none are
/// kept or they cannot be read.
fn space_limits(preferences: &dyn PreferencesStore) -> DiskSpaceLimits {
    match preferences.disk_space_limits() {
        Ok(limits) => limits.unwrap_or_default(),
        Err(error) => {
            warn!(%error, "the disk space levels could not be read; using the defaults");
            DiskSpaceLimits::DEFAULT
        }
    }
}

/// The free-space watch of the replay save, the remux and the stem
/// export (ADR-0261): the real disk and reserve files, with the levels
/// and the size of the reserve `preferences` keep read before each
/// output. Building it reads nothing.
#[must_use]
pub fn output_space_watch(preferences: Arc<dyn PreferencesStore>) -> Arc<OutputSpaceWatch> {
    output_space_watch_on(
        Arc::new(FsVolumeSpace),
        Arc::new(FsEmergencyReserve),
        preferences,
    )
}

/// [`output_space_watch`] reading free space through `probe` and holding
/// reserves through `reserves`.
fn output_space_watch_on(
    probe: Arc<dyn VolumeSpaceProbe>,
    reserves: Arc<dyn EmergencyReserve>,
    preferences: Arc<dyn PreferencesStore>,
) -> Arc<OutputSpaceWatch> {
    let reserve = crate::upkeep::reserve_size(Arc::clone(&preferences));
    let thresholds = move || space_limits(preferences.as_ref()).thresholds();
    Arc::new(
        OutputSpaceWatch::new(probe, reserves)
            .with_thresholds(Arc::new(thresholds))
            .with_reserve(reserve),
    )
}

/// The PC canvas's picture on air, as the Production tab draws it: the
/// Program view's in studio mode, where the stage draws the scene being
/// prepared, and the stage's otherwise. It never starts nor stops either:
/// the views do. In studio mode it is nothing while the Program is not
/// drawn, never the Preview, which viewers do not see.
struct OnAirPicture {
    stage: Arc<dyn ProgramPreview>,
    program: Arc<dyn ProgramPreview>,
    /// The studio the two views follow; `None` without studio mode.
    studio: Option<Arc<StudioService>>,
}

impl OnAirPicture {
    fn of(services: &UiServices) -> Self {
        let studio = services.studio.shared(&services.scenes.service);
        Self {
            stage: Arc::clone(&services.preview),
            program: Arc::clone(&services.studio.program),
            studio: studio.cloned(),
        }
    }

    fn on_air(&self) -> &dyn ProgramPreview {
        let prepares = self.studio.as_ref().is_some_and(|s| s.is_enabled());
        if prepares {
            &*self.program
        } else {
            &*self.stage
        }
    }
}

impl ProgramPreview for OnAirPicture {
    fn status(&self) -> PreviewStatus {
        self.on_air().status()
    }

    fn start(&self, _: u32, _: u32) {}

    fn stop(&self) {}

    fn latest(&self) -> Option<Arc<PreviewFrame>> {
        self.on_air().latest()
    }

    fn picture(&self) -> Option<Arc<PreviewFrame>> {
        self.on_air().picture()
    }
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
pub fn library() -> Arc<FileRecordingLibrary> {
    Arc::new(FileRecordingLibrary::default())
}

/// The Library tab's player; `None` on a system without a video reader
/// yet. Building it opens no file and no device.
#[must_use]
pub fn player() -> Option<Arc<dyn ClipPlayer>> {
    let videos = crate::scene_inputs::video_files()?;
    Some(Arc::new(ClipPlayerService::new(
        videos,
        Some(clip_sounds()),
    )))
}

/// A second player, for the video under the pointer: it has no sound to
/// open.
fn glance() -> Option<Arc<dyn ClipPlayer>> {
    let videos = crate::scene_inputs::video_files()?;
    Some(Arc::new(ClipPlayerService::new(videos, None)))
}

/// The sound of the videos played, on the default listening device, apart
/// from the audio engine: it enters no mix and no track.
fn clip_sounds() -> Arc<dyn ClipSounds> {
    // The device tells how much it played; the clock only stamps blocks,
    // which nothing here reads.
    let clock = Arc::new(openrecord_media_core::SystemMediaClock::new());
    Arc::new(openrecord_audio::ClipSoundPlayer::new(
        openrecord_audio_devices::default_backend(clock),
        crate::scene_inputs::sound_files(),
    ))
}

/// The pictures of the Library tab: screenshots and thumbnails.
#[must_use]
pub fn pictures() -> LibraryPictures {
    LibraryPictures::new(
        Arc::new(ImageFileLoader::new().with_largest_file(LARGEST_PICTURE)),
        crate::scene_inputs::video_files(),
    )
}

/// The library of a run: [`library`], with its index in the data
/// directory `data` (ADR-0322) when the settings are saved; a run that
/// keeps its settings in memory writes none. Building it reads nothing.
fn library_at_run(settings: Persistence, data: Option<PathBuf>) -> Arc<FileRecordingLibrary> {
    match data.filter(|_| settings == Persistence::Saved) {
        Some(data) => Arc::new(
            FileRecordingLibrary::default()
                .with_index(Arc::new(FsLibraryIndex::new(data.join(LIBRARY_INDEX_FILE)))),
        ),
        None => library(),
    }
}

/// Remuxes the library asks for, leaving `headroom` bytes free, each
/// watched by `watch` while it writes when there is one.
#[must_use]
pub fn remux(headroom: u64, watch: Option<Arc<OutputSpaceWatch>>) -> RemuxService {
    let service =
        RemuxService::new(Arc::new(FileRemuxer), Arc::new(FsVolumeSpace)).with_headroom(headroom);
    match watch {
        Some(watch) => service.with_space_watch(watch),
        None => service,
    }
}

/// What the library's edits decode and encode pictures with (ADR-0405):
/// `encoders`, and the player's own reader of videos; `None` on a system
/// without one yet, where a cut to the exact frame says so.
fn edits(encoders: Arc<dyn EditEncoders>) -> Option<EditPorts> {
    Some(EditPorts {
        files: Arc::new(FileRemuxer),
        videos: crate::scene_inputs::video_files()?,
        encoders,
    })
}

/// Stem exports the library asks for, decoded by the codecs of this
/// host, leaving `headroom` bytes free, each watched by `watch` while it
/// writes when there is one.
#[must_use]
pub fn stems(headroom: u64, watch: Option<Arc<OutputSpaceWatch>>) -> Arc<StemExportService> {
    let exporter = FileStemExporter::new(Arc::new(StemCodecs::new()));
    let service =
        StemExportService::new(Arc::new(exporter), Arc::new(FsVolumeSpace)).with_headroom(headroom);
    Arc::new(match watch {
        Some(watch) => service.with_space_watch(watch),
        None => service,
    })
}

/// `inner`, run as one of `jobs`: the exit cancels it and waits for it,
/// and nothing starts once the exit has begun.
struct LibraryJob<T> {
    inner: Arc<T>,
    jobs: Arc<RemuxJobs>,
}

/// Give `services` the recordings folder, and what brings clips into it.
pub(crate) fn hand_folder(
    services: &mut UiServices,
    recordings: Arc<RecordingsFolderService>,
    jobs: &Arc<RemuxJobs>,
) {
    services.other_programs = other_programs(&services.preferences, &recordings, jobs);
    services.recordings_folder = recordings as _;
}

/// What can be brought from the other programs of this computer
/// (ADR-0428). A copy of clips runs as one of `jobs`.
fn other_programs(
    preferences: &Arc<dyn PreferencesStore>,
    recordings: &Arc<RecordingsFolderService>,
    jobs: &Arc<RemuxJobs>,
) -> OtherProgramServices {
    OtherProgramServices {
        profiles: Some(Arc::new(ProfileImport::new(
            Arc::new(ObsStudioProfiles::new()),
            Arc::clone(preferences),
        ))),
        clips: Some(Arc::new(LibraryJob {
            inner: Arc::new(ClipImport::new(
                Arc::new(FsOtherProgramClips::new()),
                recordings.kept_in(MediaKind::Replay),
                Arc::new(FsVolumeSpace),
                Arc::clone(preferences),
            )),
            jobs: Arc::clone(jobs),
        })),
    }
}

impl<T: ClipImporter> ClipImporter for LibraryJob<T> {
    fn found(&self) -> Option<PathBuf> {
        self.inner.found()
    }

    fn look(&self, folder: &Path) -> Result<ClipsFound, ClipImportError> {
        self.inner.look(folder)
    }

    fn bring(
        &self,
        folder: &Path,
        progress: &(dyn Fn(u64, u64) + Sync),
        cancel: &CancellationToken,
    ) -> Result<ClipsBrought, ClipImportError> {
        self.jobs
            .run(cancel, |cancel| self.inner.bring(folder, progress, cancel))
            .unwrap_or(Err(ClipImportError::Cancelled))
    }
}

impl<T: RecordingRemuxer> RecordingRemuxer for LibraryJob<T> {
    fn targets(&self) -> Vec<Container> {
        self.inner.targets()
    }

    fn remux(
        &self,
        source: &Path,
        target: Container,
        cancel: &CancellationToken,
    ) -> Result<Remuxed, RemuxFailure> {
        self.jobs
            .run(cancel, |cancel| self.inner.remux(source, target, cancel))
            .unwrap_or(Err(RemuxFailure::Remux(RemuxError::Cancelled)))
    }

    fn cut(
        &self,
        source: &Path,
        part: (Duration, Duration),
        cancel: &CancellationToken,
    ) -> Result<Remuxed, RemuxFailure> {
        self.jobs
            .run(cancel, |cancel| self.inner.cut(source, part, cancel))
            .unwrap_or(Err(RemuxFailure::Remux(RemuxError::Cancelled)))
    }

    fn edits(&self) -> bool {
        self.inner.edits()
    }

    fn cut_exact(
        &self,
        source: &Path,
        part: (Duration, Duration),
        cancel: &CancellationToken,
    ) -> Result<Remuxed, RemuxFailure> {
        self.jobs
            .run(cancel, |cancel| self.inner.cut_exact(source, part, cancel))
            .unwrap_or(Err(RemuxFailure::Remux(RemuxError::Cancelled)))
    }

    fn tall(
        &self,
        source: &Path,
        part: (Duration, Duration),
        frame: TallFrame,
        cancel: &CancellationToken,
    ) -> Result<Remuxed, RemuxFailure> {
        self.jobs
            .run(cancel, |cancel| {
                self.inner.tall(source, part, frame, cancel)
            })
            .unwrap_or(Err(RemuxFailure::Remux(RemuxError::Cancelled)))
    }
}

impl<T: RecordingStemExporter> RecordingStemExporter for LibraryJob<T> {
    fn export(
        &self,
        source: &Path,
        progress: &mut dyn FnMut(StemProgress),
        cancel: &CancellationToken,
    ) -> Result<StemsExported, StemFailure> {
        self.jobs
            .run(cancel, |cancel| self.inner.export(source, progress, cancel))
            .unwrap_or(Err(StemFailure::Stems(StemError::Cancelled)))
    }
}

/// The Replay control's save: `save` writes the replay and returns its
/// file, or one sentence for the user.
pub struct ReplayControl<F>(F);

impl<F> ReplayControl<F>
where
    F: Fn(ClipLength) -> Result<PathBuf, String> + Send + Sync,
{
    /// The save `save` makes.
    #[must_use]
    pub fn new(save: F) -> Self {
        Self(save)
    }
}

impl<F> ReplaySaver for ReplayControl<F>
where
    F: Fn(ClipLength) -> Result<PathBuf, String> + Send + Sync,
{
    fn save(&self, length: ClipLength) -> Result<PathBuf, String> {
        (self.0)(length)
    }
}

/// The library's Delete: moves a recording to `bin` with its recovery
/// journal and its dismissal marker, never a file `in_progress` lists.
#[must_use]
pub fn trash(bin: Arc<dyn RecycleBin>, in_progress: Arc<dyn ActiveOutputs>) -> RecordingTrash {
    RecordingTrash::new(bin, in_progress).with_companions(&[JOURNAL_EXTENSION, DISMISSAL_EXTENSION])
}

#[cfg(test)]
#[path = "media_tests.rs"]
mod tests;
