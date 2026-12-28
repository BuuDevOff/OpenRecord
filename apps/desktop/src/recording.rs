//! What the Record and Go Live controls capture, and where the files go
//! (ADR-0027, ADR-0072, ADR-0074).
//!
//! - On Windows, [`program`] composes the scene on air, or captures the
//!   primary display until it holds a source: H.264 from NVENC or a
//!   Media Foundation encoder (ADR-0324), rav1e AV1 made smaller on a
//!   computer with neither (ADR-0321). Record
//!   writes it with the tracks the audio routing records in AAC next to it into a fragmented MP4 with its
//!   recovery journal; without sound the recording still starts and says
//!   why. Go Live captures and encodes it on the program pipeline
//!   ([`program`]) and sends the packets, with the routed sound, to every
//!   enabled destination. With H.264, Record runs on that same capture and
//!   encoder (ADR-0090); with rav1e, whose rate cannot change while it
//!   runs, it keeps a pipeline of its own.
//! - Elsewhere it reports that recording and streaming are not available
//!   on this system yet.
//!
//! The program feeds a replay buffer (ADR-0121) while a recording or a
//! stream runs; [`Program::replay_saver`] gives it the saved settings and
//! saves what it holds into the recordings folder, and
//! [`Program::follow_replay_settings`] gives it the settings again each
//! time they change in Settings. [`with_auto_remux`]
//! copies each finished recording into classic MP4 when the preferences
//! ask for it (ADR-0122), and hands back the [`RemuxJobs`] the app
//! cancels at exit (ADR-0177).
//!
//! [`fed_camera`] feeds the virtual camera with the active scene while an
//! application watches it (ADR-0180), and [`stop_camera_on_exit`] stops
//! it, with its feed, when the window closes.
//!
//! [`hand_encoders`] tells the destination service which video encoders
//! this computer has, so stream profiles are checked against them
//! (ADR-0178).
//!
//! [`recordings_folder`] builds the one recordings folder the recorder,
//! the Recording page of Settings and the startup recovery scanner share
//! (the rule is the application's `RecordingsFolderService`). Nothing here
//! logs a path: the folder holds the account name.

mod auto_remux;
pub mod canvases;
#[cfg(all(test, windows))]
mod composed_live_tests;
#[cfg(all(test, windows))]
mod composed_record_tests;
mod conditions;
mod finish;
#[cfg(windows)]
mod launch;
mod links;
#[cfg(all(test, windows))]
mod live;
#[cfg(windows)]
mod plan;
#[cfg(all(test, windows))]
mod program_live;
#[cfg(windows)]
mod program_record;
#[cfg(all(test, windows))]
mod program_record_tests;
// The save is reached once the composition root hands the saver to the UI.
#[cfg_attr(not(test), allow(dead_code))]
mod replay;
mod scene_later;
mod silent_stream;
#[cfg(all(test, windows))]
mod sound_tests;
mod stamp;
#[cfg(windows)]
mod windows;

use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use openrecord_application::ports::emergency_reserve::EmergencyReserve;
use openrecord_application::ports::live::{GoLive, LiveError};
use openrecord_application::ports::preferences::{
    is_valid_auto_remux, DiskSpaceLimits, PreferencesStore,
};
#[cfg(not(windows))]
use openrecord_application::ports::recorder::{LaunchError, LaunchedRecording};
use openrecord_application::ports::recorder::{
    Recorder, RecorderError, RecordingFolder, RecordingLauncher,
};
use openrecord_application::ports::recordings_folder::RecordingsFolderSettings;
use openrecord_application::ports::resources::OutputMeters;
use openrecord_application::ports::virtual_camera::{VirtualCameraPort, VirtualCameraStatus};
use openrecord_application::ports::volume_space::VolumeSpaceProbe;
use openrecord_application::services::disk_space_monitor::{DiskSpaceMonitor, DiskSpaceSettings};
use openrecord_application::services::program_canvas::FollowedProgram;
use openrecord_application::services::program_output::ProgramOutputs;
#[cfg(not(windows))]
use openrecord_application::services::program_output::{
    ProgramLauncher, ProgramPipeline, ProgramRate,
};
use openrecord_application::services::recorder_space::{
    SpaceStopHook, SpaceValve, SpaceWatchedRecorder,
};
use openrecord_application::services::recordings_folder::RecordingsFolderService;
use openrecord_application::services::remux::{AutoRemux, RemuxService};
use openrecord_application::services::replay_buffer::ReplaySettings;
use openrecord_media_core::MediaClock;
use openrecord_muxing::FileRemuxer;
use openrecord_storage::{FsEmergencyReserve, FsFolderCheck, FsVolumeSpace};
pub use replay::{ReplaySaveError, ReplaySaver};
pub use scene_later::{scene_holds_a_source, SceneLater};

pub use auto_remux::RemuxJobs;
#[cfg(test)]
pub use conditions::follow_conditions_awake;
pub use conditions::{
    follow_conditions, sound_watch, ArmedLive, ArmedRecorder, ConditionWatch, CONDITIONS_POLL,
};
pub use links::SceneLinks;

/// How often a stop at exit asks again while a start or stop is in flight.
const BUSY_RETRY: Duration = Duration::from_millis(50);

/// How often [`Program::follow_replay_settings`] reads the replay
/// settings in the app: a change made in Settings reaches the buffer
/// within this time.
pub const REPLAY_SETTINGS_POLL: Duration = Duration::from_secs(1);

/// Debug builds: the folder recordings go to instead of the one chosen in
/// Settings and the Videos folder (ADR-0027), for development runs that
/// must not write there. Release builds ignore it.
pub const RECORDINGS_DIR_VARIABLE: &str = "OPENRECORD_RECORDINGS_DIR";

/// The recordings folder: in debug builds the folder
/// [`RECORDINGS_DIR_VARIABLE`] names when it is set and not empty, else
/// the folder chosen in Settings (kept in `preferences`), else `Open
/// Record` in the user's Videos folder. Folders are made and checked when
/// a recording starts or a folder is chosen, never here.
///
/// The composition root builds it once and hands the same instance to the
/// recorder, the Recording page and the startup recovery scanner, which
/// reads [`RecordingsFolderService::current`]: all three follow the same
/// rule and the same choice.
#[must_use]
pub fn recordings_folder(preferences: Arc<dyn PreferencesStore>) -> Arc<RecordingsFolderService> {
    let override_dir = cfg!(debug_assertions)
        .then(|| std::env::var_os(RECORDINGS_DIR_VARIABLE))
        .flatten()
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from);
    folder_service(
        preferences,
        openrecord_storage::paths::recordings_dir(),
        override_dir,
    )
}

/// [`recordings_folder`] with the default and the override passed in.
fn folder_service(
    preferences: Arc<dyn PreferencesStore>,
    default: Option<PathBuf>,
    override_dir: Option<PathBuf>,
) -> Arc<RecordingsFolderService> {
    let mut service = RecordingsFolderService::new(
        preferences,
        Arc::new(FsFolderCheck),
        default,
        openrecord_platform::clock::local_time,
    );
    if let Some(dir) = override_dir {
        tracing::warn!("{RECORDINGS_DIR_VARIABLE} is set: recordings go to the folder it names");
        service = service.with_override(dir);
    }
    match service.state() {
        Ok(state) if state.folder.is_none() => {
            tracing::warn!(
                "no folder chosen and no Videos folder: the Record control cannot record"
            );
        }
        Ok(state) => tracing::info!(folder = state.source.log_name(), "recordings folder"),
        Err(error) => tracing::warn!(%error, "the recordings folder setting could not be read"),
    }
    Arc::new(service)
}

/// The launcher of this system: on `program`'s pipeline when its encoder
/// can switch its rate (ADR-0090), otherwise on a pipeline of its own,
/// the picture stamped on `clock` with the audio of `sound`, whose engine
/// runs on the same clock. The files and journals of both write through
/// `valve`, the one [`watch_space`] gives the recorder (ADR-0084). A
/// canvas composed beside the program is recorded on its own pipeline
/// through `canvases` (ADR-0276).
#[cfg(windows)]
#[must_use]
pub fn launcher(
    clock: Arc<dyn MediaClock>,
    sound: Arc<crate::sound::AppAudio>,
    program: &Program,
    valve: SpaceValve,
    canvases: Option<&canvases::Canvases>,
) -> Arc<dyn RecordingLauncher> {
    let own = launch::AvLauncher::new(
        windows::WgcVideo::new(windows::EncoderChoice::Auto)
            .with_output_settings(program.windows.preferences())
            .recording_scene_of(Arc::clone(&program.windows)),
        Some(sound),
        clock,
    )
    .with_valve(valve.clone());
    #[cfg(test)]
    let own = match &program.volume {
        Some(volume) => own.with_volume(volume()),
        None => own,
    };
    let recorder = program_record::ProgramRecorder::new(
        Arc::clone(&program.windows),
        Arc::clone(&program.outputs),
        Arc::new(own),
    )
    .with_valve(valve)
    .with_codec_choice(program.windows.preferences());
    #[cfg(test)]
    let recorder = match &program.volume {
        Some(volume) => recorder.with_volume(volume()),
        None => recorder,
    };
    Arc::new(match canvases {
        Some(canvases) => recorder.with_canvases(canvases.recording()),
        None => recorder,
    })
}

/// `inner`, stopped before the disk that holds `folder` is full, with
/// the emergency reserve held while it records (ADR-0084). The levels and
/// the size of the reserve (ADR-0344) are read from `preferences` at each
/// start, the defaults of ADR-0063 when none are saved or they cannot be
/// read. A write that
/// finds the volume full through `valve`, the one the launcher passes
/// its outputs through, gets the reserve back, is written again in its
/// room and stops the recording, whose file is then finished.
///
/// The watch's free space is also given as the transport bar's output
/// meters (ADR-0162), `None` when the watch could not start. Each time
/// the watch stops a recording, `on_space_stop` is called on its thread,
/// for the user to be told outside the window (ADR-0247).
#[must_use]
pub fn watch_space(
    inner: Arc<dyn Recorder>,
    folder: Arc<dyn RecordingFolder>,
    preferences: Arc<dyn PreferencesStore>,
    valve: SpaceValve,
    on_space_stop: Option<SpaceStopHook>,
) -> (Arc<dyn Recorder>, Option<Arc<dyn OutputMeters>>) {
    watch_space_on(
        (Arc::new(FsVolumeSpace), Arc::new(FsEmergencyReserve)),
        inner,
        folder,
        preferences,
        valve,
        on_space_stop,
    )
}

/// [`watch_space`] reading free space through the first of `disk` and
/// holding the reserve through the second.
pub fn watch_space_on(
    disk: (Arc<dyn VolumeSpaceProbe>, Arc<dyn EmergencyReserve>),
    inner: Arc<dyn Recorder>,
    folder: Arc<dyn RecordingFolder>,
    preferences: Arc<dyn PreferencesStore>,
    valve: SpaceValve,
    on_space_stop: Option<SpaceStopHook>,
) -> (Arc<dyn Recorder>, Option<Arc<dyn OutputMeters>>) {
    let reserve = crate::upkeep::reserve_size(Arc::clone(&preferences));
    let thresholds = move || match preferences.disk_space_limits() {
        Ok(limits) => limits.unwrap_or_default().thresholds(),
        Err(error) => {
            tracing::warn!(%error, "the disk space levels could not be read; using the defaults");
            DiskSpaceLimits::DEFAULT.thresholds()
        }
    };
    let (probe, reserves) = disk;
    match DiskSpaceMonitor::new(probe, reserves, DiskSpaceSettings::DEFAULT) {
        Ok(monitor) => {
            let watched = SpaceWatchedRecorder::new(inner, folder, monitor)
                .with_thresholds(Arc::new(thresholds))
                .with_reserve(reserve)
                .with_valve(valve);
            let watched = Arc::new(match on_space_stop {
                Some(hook) => watched.with_space_stop_hook(hook),
                None => watched,
            });
            (Arc::clone(&watched) as _, Some(watched as _))
        }
        Err(error) => {
            tracing::warn!(%error, "the disk space watch could not start");
            (inner, None)
        }
    }
}

/// What Go Live streams from: the program pipeline's capture and encoder,
/// and the outputs on it, which feed a replay buffer.
pub struct Program {
    /// The shared capture and encoder, and the outputs on it.
    pub outputs: Arc<ProgramOutputs>,
    /// The launcher of its pipeline, which says whether Record runs on it.
    #[cfg(windows)]
    windows: Arc<windows::WindowsProgram>,
    /// Tests: makes the volume its recordings are written on.
    #[cfg(all(test, windows))]
    volume: Option<Box<dyn Fn() -> launch::TestVolume>>,
}

/// The program of this system: the active scene of `scenes` composed on
/// the GPU (ADR-0061 section 14) at the first enabled canvas of Settings >
/// Video, kept in `preferences` and read at each start (ADR-0130), and
/// made smaller for the software AV1 encoder (ADR-0321); the
/// primary display until a scene holds an item. With `followed`, the
/// scene composed is that studio canvas's Program, its stinger played
/// over its stinger transitions (ADR-0141), instead of the active scene.
/// A source asked for through the Reconnect of `links` is opened again
/// (ADR-0197), and its chat and alert widgets are drawn (ADR-0331).
/// Nothing is probed until the first status, start or stop.
#[must_use]
pub fn program_on_canvases(
    clock: Arc<dyn MediaClock>,
    sound: Arc<crate::sound::AppAudio>,
    scenes: Arc<openrecord_application::services::scene::SceneService>,
    images: Arc<dyn openrecord_application::ports::program::StillImageLoader>,
    preferences: Arc<dyn PreferencesStore>,
    followed: Option<FollowedProgram>,
    links: SceneLinks,
) -> Program {
    build_program(
        clock,
        sound,
        scenes,
        images,
        Some(preferences),
        followed,
        links,
    )
}

/// [`program_on_canvases`] at the video path's own canvas, for tests.
#[cfg(test)]
#[must_use]
pub fn program(
    clock: Arc<dyn MediaClock>,
    sound: Arc<crate::sound::AppAudio>,
    scenes: Arc<openrecord_application::services::scene::SceneService>,
    images: Arc<dyn openrecord_application::ports::program::StillImageLoader>,
) -> Program {
    build_program(
        clock,
        sound,
        scenes,
        images,
        None,
        None,
        SceneLinks::default(),
    )
}

/// The program, at the canvases `canvases` keep when there are some,
/// composing the Program `followed` when there is one, its sources
/// linked to the views by `links`.
#[cfg(windows)]
fn build_program(
    clock: Arc<dyn MediaClock>,
    sound: Arc<crate::sound::AppAudio>,
    scenes: Arc<openrecord_application::services::scene::SceneService>,
    images: Arc<dyn openrecord_application::ports::program::StillImageLoader>,
    canvases: Option<Arc<dyn PreferencesStore>>,
    followed: Option<FollowedProgram>,
    links: SceneLinks,
) -> Program {
    let mut program =
        windows::WindowsProgram::new(windows::EncoderChoice::Auto, Some(sound), clock).with_scene(
            windows::SceneSource {
                scenes,
                images,
                reconnects: links.reconnects,
                widgets: links.widgets,
            },
        );
    if let Some(canvases) = canvases {
        // A source shown on several canvases is captured once (ADR-0276).
        program = program
            .with_canvases(Arc::clone(&canvases))
            .sharing_captures(canvases);
    }
    if let Some(followed) = followed {
        program = program.with_program(followed);
    }
    Program::over(Arc::new(program))
}

#[cfg(windows)]
impl Program {
    /// The outputs on the pipeline of `windows`, which feed a replay
    /// buffer.
    fn over(windows: Arc<windows::WindowsProgram>) -> Self {
        let outputs = Arc::new(ProgramOutputs::new(
            Arc::clone(&windows) as _,
            Arc::new(stamp::stamped_muxer()),
        ));
        outputs.set_replay(Some(replay::replay_buffer()));
        Self {
            outputs,
            windows,
            #[cfg(test)]
            volume: None,
        }
    }
}

/// `camera` fed with the active scene of `scenes` while an application
/// watches it (ADR-0180): its canvases compose the scene on the default
/// adapter with captures of their own, stamped on `clock`, and nothing is
/// composed while no application watches. It is the camera port the UI
/// drives. A source asked for through the Reconnect of `links` is opened
/// again (ADR-0197), and its chat and alert widgets are drawn (ADR-0331).
/// With `followed`, the camera shows the studio's Program rather than
/// the active scene, as Record and Go Live do (ADR-0273).
#[cfg(windows)]
#[must_use]
pub fn fed_camera(
    camera: Arc<dyn VirtualCameraPort>,
    scenes: Arc<openrecord_application::services::scene::SceneService>,
    images: Arc<dyn openrecord_application::ports::program::StillImageLoader>,
    clock: Arc<dyn MediaClock>,
    links: SceneLinks,
    followed: Option<FollowedProgram>,
) -> Arc<dyn VirtualCameraPort> {
    let scene = windows::SceneSource {
        scenes,
        images,
        reconnects: links.reconnects,
        widgets: links.widgets,
    };
    windows::camera::fed_camera(camera, scene, clock, followed)
}

/// No program canvas for the camera on this system yet: `camera` as it
/// is.
#[cfg(not(windows))]
#[must_use]
pub fn fed_camera(
    camera: Arc<dyn VirtualCameraPort>,
    _scenes: Arc<openrecord_application::services::scene::SceneService>,
    _images: Arc<dyn openrecord_application::ports::program::StillImageLoader>,
    _clock: Arc<dyn MediaClock>,
    _links: SceneLinks,
    _followed: Option<FollowedProgram>,
) -> Arc<dyn VirtualCameraPort> {
    camera
}

/// The encoder Settings > Output sets (ADR-0263): the one `program`
/// opens, named once the program has chosen it. Nothing is probed at
/// startup.
#[cfg(windows)]
#[must_use]
pub fn output_encoder(
    program: &Program,
) -> Arc<dyn openrecord_application::services::encoder_settings::output_plan::OutputEncoderSource> {
    Arc::new(windows::ProgramEncoder::new(Arc::clone(&program.windows)))
}

/// No encoder is named on this system: it records nothing yet.
#[cfg(not(windows))]
#[must_use]
pub fn output_encoder(
    _program: &Program,
) -> Arc<dyn openrecord_application::services::encoder_settings::output_plan::OutputEncoderSource> {
    Arc::new(openrecord_application::services::encoder_settings::output_plan::NoOutputEncoder)
}

/// Give Settings > Advanced the graphics cards `program` may run on
/// (ADR-0345). Nothing is listed before that page asks. No card is chosen
/// on the other systems, which record nothing yet.
#[cfg(windows)]
pub fn offer_graphics_cards(services: &mut openrecord_ui::UiServices, program: &Program) {
    services.graphics_cards = Some(Arc::new(windows::SystemCards::new(Arc::clone(
        &program.windows,
    ))));
}

/// Hand `destinations` the video encoders of this computer (ADR-0178), on
/// a thread of its own so the window never waits for the probe: NVENC on
/// the first NVIDIA adapter when it offers it, the Media Foundation
/// encoders and the software AV1 encoder. Until then, and when the probe fails, profiles are checked
/// against the catalog and the canvas set only.
#[cfg(windows)]
pub fn hand_encoders(
    destinations: Arc<openrecord_application::services::destinations::DestinationService>,
) {
    let spawned = std::thread::Builder::new()
        .name("openrecord-encoder-probe".to_owned())
        .spawn(move || hand_over_encoders(&destinations, windows_encoders()));
    if let Err(error) = spawned {
        tracing::warn!(%error, "the encoders were not probed; stream profiles are not checked against them");
    }
}

/// No encoder of this system is known yet: profiles are checked against
/// the catalog and the canvas set only.
#[cfg(not(windows))]
pub fn hand_encoders(
    _destinations: Arc<openrecord_application::services::destinations::DestinationService>,
) {
}

/// The video encoder ports of this computer, each looked for when it is
/// reached: NVENC on the first NVIDIA adapter, when there is one, the
/// software AV1 encoder, and the Media Foundation encoders the program
/// opens without NVENC, listed and not opened.
#[cfg(windows)]
fn windows_encoders(
) -> impl Iterator<Item = Box<dyn openrecord_application::ports::encoding::EncodingPort>> {
    use openrecord_application::ports::encoding::EncodingPort;
    use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device, NVIDIA_VENDOR_ID};
    let nvenc = || match D3d11Device::create(AdapterPreference::Vendor(NVIDIA_VENDOR_ID)) {
        Ok(device) => {
            Some(Box::new(openrecord_nvenc::NvencBackend::new(device)) as Box<dyn EncodingPort>)
        }
        Err(error) => {
            tracing::info!(%error, "no NVIDIA device: NVENC is not offered for streams");
            None
        }
    };
    std::iter::once_with(nvenc)
        .flatten()
        .chain(std::iter::once_with(|| {
            Box::new(openrecord_encoding::Rav1eBackend) as Box<dyn EncodingPort>
        }))
        .chain(std::iter::once_with(|| {
            Box::new(windows::listed_backend()) as Box<dyn EncodingPort>
        }))
}

/// Give `destinations` what `ports` describe. A port that cannot say, or
/// ports that describe nothing, hand nothing: an empty list would refuse
/// every profile. Returns how many encoders were handed over.
#[cfg(windows)]
fn hand_over_encoders(
    destinations: &openrecord_application::services::destinations::DestinationService,
    ports: impl IntoIterator<Item = Box<dyn openrecord_application::ports::encoding::EncodingPort>>,
) -> usize {
    use openrecord_application::ports::encoding::{BackendDescriptor, VideoCodec};
    let mut encoders: Vec<BackendDescriptor> = Vec::new();
    for port in ports {
        match futures::executor::block_on(port.describe_backends()) {
            Ok(found) => {
                encoders.extend(windows::launched(found));
                // Record and Go Live open one H.264 encoder, the first
                // there is, and the AV1 one: with both, no other is opened,
                // nor looked for.
                let known = |codec| {
                    encoders
                        .iter()
                        .any(|found| found.supports_video_codec(codec))
                };
                if known(VideoCodec::H264) && known(VideoCodec::Av1) {
                    break;
                }
            }
            Err(error) => {
                tracing::warn!(%error, "an encoder could not be described; stream profiles are not checked against the encoders");
                return 0;
            }
        }
    }
    if encoders.is_empty() {
        tracing::warn!(
            "no video encoder found; stream profiles are not checked against the encoders"
        );
        return 0;
    }
    let count = encoders.len();
    tracing::info!(
        count,
        "stream profiles are checked against this computer's encoders"
    );
    destinations.set_encoders(encoders);
    count
}

/// Stop the virtual camera still running after the window closed, with
/// its feed, so the feed's canvas and captures end before the media do.
/// Returns whether it was running.
pub fn stop_camera_on_exit(camera: &dyn VirtualCameraPort) -> bool {
    if camera.status() != VirtualCameraStatus::Running {
        return false;
    }
    match camera.stop() {
        Ok(()) => tracing::info!("the virtual camera was stopped as the window closed"),
        Err(error) => {
            tracing::warn!(%error, "the virtual camera could not be stopped as the window closed");
        }
    }
    true
}

impl Program {
    /// Save the replay of this program into `folder`, in the container
    /// chosen for recordings, leaving free the critical level of the disk
    /// space settings in `preferences` (ADR-0084). The replay buffer takes
    /// the replay settings kept there now; [`ReplaySaver::apply_settings`]
    /// applies them again after they change. [`ReplaySaver::save`]
    /// blocks: the UI runs it on its background executor.
    // Used once the composition root hands it to the UI.
    #[cfg_attr(not(test), allow(dead_code))]
    #[must_use]
    pub fn replay_saver(
        &self,
        folder: Arc<dyn RecordingFolder>,
        preferences: &dyn PreferencesStore,
    ) -> ReplaySaver {
        let limits = match preferences.disk_space_limits() {
            Ok(limits) => limits.unwrap_or_default(),
            Err(error) => {
                tracing::warn!(%error, "the disk space levels could not be read; using the defaults");
                DiskSpaceLimits::DEFAULT
            }
        };
        let saver = ReplaySaver::new(
            Arc::clone(&self.outputs),
            folder,
            Arc::new(FsVolumeSpace),
            Arc::new(stamp::stamped_muxer()),
        )
        .with_headroom(limits.thresholds().critical_floor);
        saver.apply_settings(preferences);
        saver
    }

    /// Give the program's replay buffer the replay settings `preferences`
    /// keep each time they change, as Settings > Recording > Output saves
    /// them (ADR-0149): a thread of its own reads them every `every` and
    /// hands them to the buffer when they differ from what it runs with,
    /// whether a recording or a stream runs or not. What no longer fits
    /// leaves the buffer at once. Settings that cannot be read, or are out
    /// of bounds, give the defaults, as at the start. The thread stops
    /// when the returned watch is dropped.
    ///
    /// The preferences port says nothing when a setting is saved, and a
    /// store that forwards every method to hear it would answer the
    /// defaults for any method added to the port later, so the settings
    /// are read instead: one lock of the store's memory per read.
    #[must_use]
    pub fn follow_replay_settings(
        &self,
        preferences: Arc<dyn PreferencesStore>,
        every: Duration,
    ) -> ReplaySettingsWatch {
        let Some(replay) = self.outputs.replay() else {
            return ReplaySettingsWatch {
                stop: None,
                thread: None,
            };
        };
        let (stop, stopped) = mpsc::channel::<()>();
        let thread = std::thread::Builder::new()
            .name("replay-settings".to_owned())
            .spawn(move || loop {
                let kept = kept_replay_settings(preferences.as_ref());
                if replay.settings() != kept {
                    replay.set_settings(kept);
                    tracing::info!(
                        seconds = kept.seconds(),
                        max_bytes = kept.max_bytes(),
                        "replay buffer settings changed"
                    );
                }
                match stopped.recv_timeout(every) {
                    Err(RecvTimeoutError::Timeout) => {}
                    Ok(()) | Err(RecvTimeoutError::Disconnected) => return,
                }
            });
        match thread {
            Ok(thread) => ReplaySettingsWatch {
                stop: Some(stop),
                thread: Some(thread),
            },
            Err(error) => {
                tracing::warn!(%error, "the replay settings cannot be followed; a change applies at the next start");
                ReplaySettingsWatch {
                    stop: None,
                    thread: None,
                }
            }
        }
    }
}

/// The replay settings `preferences` keep, the defaults when none are
/// kept, they are out of bounds or they cannot be read. Logs nothing:
/// [`Program::replay_saver`] said why at the start.
fn kept_replay_settings(preferences: &dyn PreferencesStore) -> ReplaySettings {
    preferences
        .replay_preferences()
        .ok()
        .flatten()
        .and_then(|kept| kept.settings())
        .unwrap_or_default()
}

/// Follows the replay settings for [`Program::follow_replay_settings`]
/// until dropped.
#[derive(Debug)]
pub struct ReplaySettingsWatch {
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for ReplaySettingsWatch {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// `inner`, whose recordings are copied into classic MP4 after a clean
/// stop when `preferences` ask for it (ADR-0122), on a thread of their
/// own after a free-space check that leaves the stop level of the disk
/// space settings free, watched while they write (ADR-0261), and the
/// remuxes it runs. The policy is
/// read at each stop; one that cannot be read, or is not valid, leaves
/// recordings as they are. At exit, [`RemuxJobs::cancel_on_exit`] starts
/// no remux from then on and cancels the ones running, which remove what
/// they began to write (ADR-0177).
#[must_use]
pub fn with_auto_remux(
    inner: Arc<dyn RecordingLauncher>,
    preferences: Arc<dyn PreferencesStore>,
) -> (Arc<dyn RecordingLauncher>, Arc<RemuxJobs>) {
    let service = RemuxService::new(Arc::new(FileRemuxer), Arc::new(FsVolumeSpace))
        .with_headroom(crate::media::headroom(preferences.as_ref()))
        .with_space_watch(crate::media::output_space_watch(Arc::clone(&preferences)));
    auto_remux_with(inner, preferences, service)
}

/// [`with_auto_remux`] through `service`.
fn auto_remux_with(
    inner: Arc<dyn RecordingLauncher>,
    preferences: Arc<dyn PreferencesStore>,
    service: RemuxService,
) -> (Arc<dyn RecordingLauncher>, Arc<RemuxJobs>) {
    let policy = move || match preferences.auto_remux() {
        Ok(policy) if is_valid_auto_remux(policy) => policy,
        Ok(_) => {
            tracing::warn!("the automatic remux setting is not valid; it is off");
            AutoRemux::Off
        }
        Err(error) => {
            tracing::warn!(%error, "the automatic remux setting could not be read; it is off");
            AutoRemux::Off
        }
    };
    // Classic MP4 and MOV recordings are finished in place at their stop
    // (ADR-0264), before the automatic remux looks at them.
    let inner = Arc::new(finish::FinishingLauncher::new(inner));
    let launcher = auto_remux::AutoRemuxLauncher::new(inner, Arc::new(service), Arc::new(policy));
    let jobs = launcher.jobs();
    (Arc::new(launcher), jobs)
}

/// The launcher of this system, which says recording is not available.
#[cfg(not(windows))]
#[must_use]
pub fn launcher(
    _clock: Arc<dyn MediaClock>,
    _sound: Arc<crate::sound::AppAudio>,
    _program: &Program,
    _valve: SpaceValve,
    _canvases: Option<&canvases::Canvases>,
) -> Arc<dyn RecordingLauncher> {
    Arc::new(Unavailable)
}

/// The program of this system, which records nothing yet.
#[cfg(not(windows))]
fn build_program(
    _clock: Arc<dyn MediaClock>,
    _sound: Arc<crate::sound::AppAudio>,
    _scenes: Arc<openrecord_application::services::scene::SceneService>,
    _images: Arc<dyn openrecord_application::ports::program::StillImageLoader>,
    _canvases: Option<Arc<dyn PreferencesStore>>,
    _followed: Option<FollowedProgram>,
    _links: SceneLinks,
) -> Program {
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::new(Unavailable),
        Arc::new(stamp::stamped_muxer()),
    ));
    outputs.set_replay(Some(replay::replay_buffer()));
    Program { outputs }
}

/// Why nothing is recorded on this system.
#[cfg(not(windows))]
pub const NOT_ON_THIS_SYSTEM: &str = "Recording is not available on this system yet.";

/// Recording is wired on Windows only so far.
#[cfg(not(windows))]
#[derive(Debug)]
struct Unavailable;

#[cfg(not(windows))]
impl ProgramLauncher for Unavailable {
    fn setup(&self) -> Result<String, String> {
        Err(NOT_ON_THIS_SYSTEM.to_owned())
    }

    fn launch(&self, _rate: ProgramRate) -> Result<ProgramPipeline, String> {
        Err(NOT_ON_THIS_SYSTEM.to_owned())
    }
}

#[cfg(not(windows))]
impl RecordingLauncher for Unavailable {
    fn setup(&self) -> Result<String, String> {
        Err(NOT_ON_THIS_SYSTEM.to_owned())
    }

    fn launch(&self, _path: &std::path::Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        Err(LaunchError::Failed(NOT_ON_THIS_SYSTEM.to_owned()))
    }
}

/// Stop the recording still running after the window closed, so its file
/// is finished rather than left for the recovery scanner. A start or stop
/// in flight is waited for, up to `wait`. Returns whether a recording was
/// stopped.
pub fn stop_on_exit(recorder: &dyn Recorder, wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    loop {
        match recorder.stop() {
            Ok(file) => {
                tracing::info!(
                    complete = file.complete,
                    frames = file.frames,
                    "the recording was stopped as the window closed"
                );
                return true;
            }
            Err(RecorderError::NotRecording | RecorderError::Unavailable(_)) => return false,
            Err(RecorderError::Busy) if Instant::now() < deadline => {
                std::thread::sleep(BUSY_RETRY);
            }
            Err(error) => {
                tracing::warn!(%error, "the recording could not be stopped as the window closed");
                return false;
            }
        }
    }
}

/// End the stream still running after the window closed, so every
/// destination is unpublished rather than dropped. A start or stop in
/// flight is waited for, up to `wait`. Returns whether a stream was ended.
pub fn stop_live_on_exit(live: &dyn GoLive, wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    loop {
        match live.stop() {
            Ok(()) => {
                tracing::info!("the stream was ended as the window closed");
                return true;
            }
            Err(LiveError::NotLive | LiveError::Unavailable(_)) => return false,
            Err(LiveError::Busy) if Instant::now() < deadline => {
                std::thread::sleep(BUSY_RETRY);
            }
            Err(error) => {
                tracing::warn!(%error, "the stream could not be ended as the window closed");
                return false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    use openrecord_application::in_memory::InMemoryPreferencesStore;
    use openrecord_application::ports::recorder::{RecordedFile, RecorderStatus, RecordingFolder};
    use openrecord_application::ports::recordings_folder::{FolderProblem, FolderSource};

    use super::*;

    /// A recorder whose stops answer in turn, then report busy.
    struct Scripted {
        answers: Mutex<Vec<Result<RecordedFile, RecorderError>>>,
        stops: AtomicUsize,
    }

    impl Scripted {
        fn new(mut answers: Vec<Result<RecordedFile, RecorderError>>) -> Self {
            answers.reverse();
            Self {
                answers: Mutex::new(answers),
                stops: AtomicUsize::new(0),
            }
        }
    }

    impl Recorder for Scripted {
        fn status(&self) -> RecorderStatus {
            RecorderStatus::Starting
        }

        fn start(&self) -> Result<PathBuf, RecorderError> {
            Err(RecorderError::Busy)
        }

        fn stop(&self) -> Result<RecordedFile, RecorderError> {
            self.stops.fetch_add(1, Ordering::SeqCst);
            self.answers
                .lock()
                .unwrap()
                .pop()
                .unwrap_or(Err(RecorderError::Busy))
        }
    }

    fn stopped() -> RecordedFile {
        RecordedFile {
            path: PathBuf::from("clip.mp4"),
            recorded: Duration::from_secs(1),
            bytes: 1,
            frames: 30,
            dropped: 0,
            complete: true,
        }
    }

    #[test]
    fn closing_the_window_waits_for_a_start_then_stops_the_recording() {
        let recorder = Scripted::new(vec![
            Err(RecorderError::Busy),
            Err(RecorderError::Busy),
            Ok(stopped()),
        ]);
        assert!(stop_on_exit(&recorder, Duration::from_secs(10)));
        assert_eq!(recorder.stops.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn closing_the_window_with_nothing_recording_returns_at_once() {
        for answer in [
            RecorderError::NotRecording,
            RecorderError::Unavailable("Not here.".into()),
            RecorderError::Failed("A recording thread failed.".into()),
        ] {
            let recorder = Scripted::new(vec![Err(answer)]);
            assert!(!stop_on_exit(&recorder, Duration::from_secs(10)));
            assert_eq!(recorder.stops.load(Ordering::SeqCst), 1);
        }
    }

    /// A Go Live control whose stops answer in turn, then report busy.
    struct ScriptedLive {
        answers: Mutex<Vec<Result<(), LiveError>>>,
        stops: AtomicUsize,
    }

    impl GoLive for ScriptedLive {
        fn status(&self) -> openrecord_application::ports::live::LiveStatus {
            openrecord_application::ports::live::LiveStatus::Starting
        }

        fn start(&self) -> Result<usize, LiveError> {
            Err(LiveError::Busy)
        }

        fn stop(&self) -> Result<(), LiveError> {
            self.stops.fetch_add(1, Ordering::SeqCst);
            self.answers
                .lock()
                .unwrap()
                .pop()
                .unwrap_or(Err(LiveError::Busy))
        }

        fn retry(
            &self,
            _destination: openrecord_domain::ids::DestinationId,
        ) -> Result<(), LiveError> {
            Err(LiveError::NotLive)
        }
    }

    fn scripted_live(mut answers: Vec<Result<(), LiveError>>) -> ScriptedLive {
        answers.reverse();
        ScriptedLive {
            answers: Mutex::new(answers),
            stops: AtomicUsize::new(0),
        }
    }

    #[test]
    fn closing_the_window_waits_for_a_start_then_ends_the_stream() {
        let live = scripted_live(vec![Err(LiveError::Busy), Ok(())]);
        assert!(stop_live_on_exit(&live, Duration::from_secs(10)));
        assert_eq!(live.stops.load(Ordering::SeqCst), 2);
        for answer in [
            LiveError::NotLive,
            LiveError::Unavailable("Not here.".into()),
            LiveError::Failed("The stream could not start.".into()),
        ] {
            let live = scripted_live(vec![Err(answer)]);
            assert!(!stop_live_on_exit(&live, Duration::from_secs(10)));
            assert_eq!(live.stops.load(Ordering::SeqCst), 1);
        }
        let live = scripted_live(Vec::new());
        assert!(!stop_live_on_exit(&live, Duration::from_millis(120)));
        assert!(live.stops.load(Ordering::SeqCst) >= 2);
    }

    #[test]
    fn closing_the_window_gives_up_on_a_start_that_never_ends() {
        let recorder = Scripted::new(Vec::new());
        let started = Instant::now();
        assert!(!stop_on_exit(&recorder, Duration::from_millis(120)));
        assert!(started.elapsed() >= Duration::from_millis(120));
        assert!(recorder.stops.load(Ordering::SeqCst) >= 2);
    }

    /// A folder under the system's temporary directory, removed on drop.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("openrecord-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn preferences() -> Arc<InMemoryPreferencesStore> {
        Arc::new(InMemoryPreferencesStore::default())
    }

    #[test]
    fn the_default_folder_is_made_when_a_recording_starts() {
        let scratch = Scratch::new("recordings-folder");
        let nested = scratch.0.join("Videos").join("Open Record");
        let folder = folder_service(preferences(), Some(nested.clone()), None);
        assert_eq!(folder.current(), Some(nested.clone()));
        assert!(!nested.exists(), "naming the folder does not create it");
        assert_eq!(folder.directory(), Ok(nested.clone()));
        assert!(nested.is_dir());
        // Asking again finds it, and the write check left nothing.
        assert_eq!(folder.directory(), Ok(nested.clone()));
        assert_eq!(std::fs::read_dir(&nested).unwrap().count(), 0);
    }

    #[test]
    fn a_folder_chosen_in_settings_wins_over_the_default() {
        let scratch = Scratch::new("recordings-chosen");
        let default = scratch.0.join("Videos").join("Open Record");
        let chosen = scratch.0.join("Chosen");
        let preferences = preferences();
        let folder = folder_service(preferences.clone(), Some(default.clone()), None);
        let state = folder.choose(&chosen).unwrap();
        assert_eq!(state.source, FolderSource::Chosen);
        assert_eq!(
            preferences.recordings_folder().unwrap(),
            Some(chosen.clone())
        );
        assert_eq!(folder.directory(), Ok(chosen.clone()));
        assert_eq!(folder.current(), Some(chosen));
        assert!(!default.exists(), "the default was made");
    }

    #[test]
    fn the_debug_override_wins_over_a_chosen_folder() {
        let scratch = Scratch::new("recordings-override");
        let debug = scratch.0.join("Debug");
        let preferences = preferences();
        preferences
            .save_recordings_folder(Some(&scratch.0.join("Chosen")))
            .unwrap();
        let folder = folder_service(preferences, None, Some(debug.clone()));
        assert_eq!(folder.state().unwrap().source, FolderSource::Override);
        assert_eq!(folder.directory(), Ok(debug));
    }

    #[test]
    fn no_videos_folder_means_no_recording() {
        assert_eq!(
            folder_service(preferences(), None, None).directory(),
            Err(FolderProblem::NoFolder.to_string())
        );
    }

    #[test]
    fn a_file_in_the_way_is_reported_without_its_path() {
        let scratch = Scratch::new("recordings-blocked");
        std::fs::create_dir_all(&scratch.0).unwrap();
        let blocker = scratch.0.join("Open Record");
        std::fs::write(&blocker, b"not a folder").unwrap();
        let error = folder_service(preferences(), Some(blocker), None)
            .directory()
            .unwrap_err();
        assert_eq!(error, FolderProblem::NotAFolder.to_string());
        assert!(!error.contains("openrecord-"), "{error}");
    }

    /// On Windows the setup probes the GPU; the live test covers it.
    #[cfg(not(windows))]
    #[test]
    fn elsewhere_the_launcher_says_recording_is_not_available() {
        use crate::sound::{AppAudio, AudioEncoders, NoSound};
        let clock: Arc<dyn MediaClock> = Arc::new(openrecord_media_core::SystemMediaClock::new());
        let sound = Arc::new(AppAudio::unavailable(
            NoSound::NoDevices,
            AudioEncoders::platform(),
        ));
        let program = program(
            Arc::clone(&clock),
            Arc::clone(&sound),
            Arc::new(openrecord_application::services::scene::SceneService::in_memory()),
            Arc::new(openrecord_capture::ImageFileLoader::new()),
        );
        let launcher = launcher(clock, sound, &program, SpaceValve::new(), None);
        assert_eq!(launcher.setup(), Err(NOT_ON_THIS_SYSTEM.to_owned()));
        assert!(matches!(
            launcher.launch(std::path::Path::new("clip.mp4")),
            Err(LaunchError::Failed(reason)) if reason == NOT_ON_THIS_SYSTEM
        ));
    }

    /// The program of this system, built without probing anything.
    fn test_program() -> Program {
        use crate::sound::{AppAudio, AudioEncoders, NoSound};
        let clock: Arc<dyn MediaClock> = Arc::new(openrecord_media_core::SystemMediaClock::new());
        let sound = Arc::new(AppAudio::unavailable(
            NoSound::NoDevices,
            AudioEncoders::platform(),
        ));
        program(
            clock,
            sound,
            Arc::new(openrecord_application::services::scene::SceneService::in_memory()),
            Arc::new(openrecord_capture::ImageFileLoader::new()),
        )
    }

    #[test]
    fn the_program_feeds_a_replay_buffer_with_the_saved_settings() {
        use openrecord_application::ports::preferences::ReplayPreferences;
        use replay::ReplaySaveError;
        let program = test_program();
        let replay = program.outputs.replay().expect("a replay buffer");
        assert_eq!(
            replay.settings(),
            openrecord_application::services::replay_buffer::ReplaySettings::default()
        );
        let preferences = preferences();
        preferences
            .save_replay_preferences(Some(ReplayPreferences {
                seconds: 60,
                max_mib: 256,
            }))
            .unwrap();
        let scratch = Scratch::new("replay-saver");
        let folder = folder_service(preferences.clone(), Some(scratch.0.clone()), None);
        let saver = program.replay_saver(folder, preferences.as_ref());
        assert_eq!(replay.settings().seconds(), 60);
        assert_eq!(replay.settings().max_bytes(), 256 * 1024 * 1024);
        // Nothing ran on the program yet: nothing to save, nothing made.
        assert_eq!(saver.save(), Err(ReplaySaveError::Empty));
        assert!(!scratch.0.exists());
    }

    /// Wait up to 30 seconds for `done`.
    fn wait_for(what: &str, done: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !done() {
            assert!(Instant::now() < deadline, "timed out: {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_replay_setting_saved_in_settings_reaches_the_running_buffer() {
        use openrecord_application::ports::preferences::ReplayPreferences;
        let program = test_program();
        let replay = program.outputs.replay().expect("a replay buffer");
        let preferences = preferences();
        let watch = program
            .follow_replay_settings(Arc::clone(&preferences) as _, Duration::from_millis(10));
        preferences
            .save_replay_preferences(Some(ReplayPreferences {
                seconds: 60,
                max_mib: 256,
            }))
            .unwrap();
        wait_for("the new length", || replay.settings().seconds() == 60);
        assert_eq!(replay.settings().max_bytes(), 256 * 1024 * 1024);
        // Use defaults in Settings: the buffer goes back to them.
        preferences.save_replay_preferences(None).unwrap();
        wait_for("the defaults", || {
            replay.settings() == ReplaySettings::default()
        });
        // Dropped, the watch stops reading.
        drop(watch);
        preferences
            .save_replay_preferences(Some(ReplayPreferences {
                seconds: 30,
                max_mib: 64,
            }))
            .unwrap();
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(replay.settings(), ReplaySettings::default());
    }

    /// A launcher that says what it was asked.
    struct Asked(Mutex<Vec<openrecord_application::ports::recorder::RecordingContainer>>);

    impl RecordingLauncher for Asked {
        fn setup(&self) -> Result<String, String> {
            Ok("asked".into())
        }

        fn launch(
            &self,
            _path: &std::path::Path,
        ) -> Result<
            Box<dyn openrecord_application::ports::recorder::LaunchedRecording>,
            openrecord_application::ports::recorder::LaunchError,
        > {
            Err(openrecord_application::ports::recorder::LaunchError::Failed("launch".into()))
        }

        fn launch_in(
            &self,
            _path: &std::path::Path,
            container: openrecord_application::ports::recorder::RecordingContainer,
        ) -> Result<
            Box<dyn openrecord_application::ports::recorder::LaunchedRecording>,
            openrecord_application::ports::recorder::LaunchError,
        > {
            self.0.lock().unwrap().push(container);
            Err(openrecord_application::ports::recorder::LaunchError::Failed("launch_in".into()))
        }
    }

    #[test]
    fn the_automatic_remux_wraps_the_launcher_and_forwards_the_container() {
        use openrecord_application::ports::recorder::{LaunchError, RecordingContainer};
        let inner = Arc::new(Asked(Mutex::new(Vec::new())));
        let preferences = preferences();
        preferences
            .save_auto_remux(AutoRemux::To(
                openrecord_application::ports::muxing::Container::Mp4,
            ))
            .unwrap();
        let (launcher, _jobs) = with_auto_remux(Arc::clone(&inner) as _, preferences);
        assert_eq!(launcher.setup(), Ok("asked".to_owned()));
        let refused = launcher
            .launch_in(
                std::path::Path::new("clip.mkv"),
                RecordingContainer::Matroska,
            )
            .map(|_| ())
            .unwrap_err();
        assert_eq!(refused, LaunchError::Failed("launch_in".into()));
        assert_eq!(*inner.0.lock().unwrap(), vec![RecordingContainer::Matroska]);
    }

    /// A launcher whose recordings stop cleanly.
    struct Clean;

    /// A recording of [`Clean`].
    struct CleanRun(PathBuf);

    impl openrecord_application::ports::recorder::LaunchedRecording for CleanRun {
        fn recorded(&self) -> Duration {
            Duration::from_secs(1)
        }

        fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
            Ok(RecordedFile {
                path: self.0,
                ..stopped()
            })
        }
    }

    impl RecordingLauncher for Clean {
        fn setup(&self) -> Result<String, String> {
            Ok("clean".into())
        }

        fn launch(
            &self,
            path: &std::path::Path,
        ) -> Result<
            Box<dyn openrecord_application::ports::recorder::LaunchedRecording>,
            openrecord_application::ports::recorder::LaunchError,
        > {
            Ok(Box::new(CleanRun(path.to_owned())))
        }
    }

    /// A remuxer that waits for its cancellation, then says it was
    /// cancelled, counting its remuxes.
    #[derive(Default)]
    struct WaitsForCancel(AtomicUsize);

    impl openrecord_application::ports::remux::Remuxer for WaitsForCancel {
        fn targets(&self) -> Vec<openrecord_application::ports::muxing::Container> {
            vec![openrecord_application::ports::muxing::Container::Mp4]
        }

        fn plan(
            &self,
            source: &std::path::Path,
            target: openrecord_application::ports::muxing::Container,
        ) -> Result<
            openrecord_application::ports::remux::RemuxPlan,
            openrecord_application::ports::remux::RemuxError,
        > {
            Ok(openrecord_application::ports::remux::RemuxPlan {
                source: source.to_owned(),
                target,
                output_len: 1_000,
                tracks: 1,
                samples: 30,
                duration: Duration::from_secs(1),
            })
        }

        fn remux(
            &self,
            _plan: &openrecord_application::ports::remux::RemuxPlan,
            cancel: &openrecord_application::cancellation::CancellationToken,
        ) -> Result<
            openrecord_application::ports::remux::Remuxed,
            openrecord_application::ports::remux::RemuxError,
        > {
            self.0.fetch_add(1, Ordering::SeqCst);
            while !cancel.is_cancelled() {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(openrecord_application::ports::remux::RemuxError::Cancelled)
        }
    }

    #[test]
    fn the_remux_jobs_handed_back_cancel_the_launchers_remux_at_exit() {
        use openrecord_application::ports::volume_space::VolumeSpace;
        use openrecord_application::stand_ins::InMemoryVolumeSpace;
        let remuxer = Arc::new(WaitsForCancel::default());
        let space = InMemoryVolumeSpace::new(Ok(VolumeSpace {
            available: 1 << 40,
            total: 1 << 41,
        }));
        let preferences = preferences();
        preferences
            .save_auto_remux(AutoRemux::To(
                openrecord_application::ports::muxing::Container::Mp4,
            ))
            .unwrap();
        let (launcher, jobs) = auto_remux_with(
            Arc::new(Clean),
            preferences,
            RemuxService::new(Arc::clone(&remuxer) as _, Arc::new(space)),
        );
        // Never written: the remuxer is a stand-in.
        let path = std::path::Path::new("videos/clip.mp4");
        let file = launcher.launch(path).unwrap().stop().unwrap();
        assert!(file.complete);
        wait_for("the remux to start", || {
            remuxer.0.load(Ordering::SeqCst) == 1
        });
        assert_eq!(jobs.running(), 1);
        // The app's exit: the remux in flight is cancelled and waited for.
        assert!(jobs.cancel_on_exit(Duration::from_secs(30)));
        assert_eq!(jobs.running(), 0);
        // A Stop after it, such as the exit's own, starts no remux.
        let file = launcher.launch(path).unwrap().stop().unwrap();
        assert!(file.complete);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(remuxer.0.load(Ordering::SeqCst), 1);
        assert_eq!(jobs.running(), 0);
    }

    /// A camera that runs once started and counts the frames it gets.
    #[derive(Default)]
    struct Camera {
        running: std::sync::atomic::AtomicBool,
        frames: AtomicUsize,
    }

    impl VirtualCameraPort for Camera {
        fn status(&self) -> VirtualCameraStatus {
            if self.running.load(Ordering::SeqCst) {
                VirtualCameraStatus::Running
            } else {
                VirtualCameraStatus::Ready
            }
        }

        fn start(
            &self,
            _name: &openrecord_application::ports::virtual_camera::CameraName,
        ) -> Result<(), openrecord_application::ApplicationError> {
            self.running.store(true, Ordering::SeqCst);
            Ok(())
        }

        fn stop(&self) -> Result<(), openrecord_application::ApplicationError> {
            self.running.store(false, Ordering::SeqCst);
            Ok(())
        }

        fn push_frame(
            &self,
            _frame: &openrecord_media_core::VideoFrame,
        ) -> Result<(), openrecord_application::ApplicationError> {
            self.frames.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }

        /// Nobody watches it: nothing is composed, so no device is made.
        fn feed_format(
            &self,
        ) -> Option<openrecord_application::ports::virtual_camera::CameraFeedFormat> {
            None
        }
    }

    #[test]
    fn the_fed_camera_drives_the_platform_camera_and_stops_at_exit() {
        let camera = Arc::new(Camera::default());
        let scenes = Arc::new(openrecord_application::services::scene::SceneService::in_memory());
        let fed = fed_camera(
            Arc::clone(&camera) as _,
            scenes,
            Arc::new(openrecord_capture::ImageFileLoader::new()),
            Arc::new(openrecord_media_core::SystemMediaClock::new()),
            SceneLinks::default(),
            None,
        );
        assert_eq!(fed.status(), VirtualCameraStatus::Ready);
        // Closing the window with the camera stopped does nothing.
        assert!(!stop_camera_on_exit(fed.as_ref()));
        fed.start(&openrecord_application::ports::virtual_camera::CameraName::default())
            .unwrap();
        assert_eq!(camera.status(), VirtualCameraStatus::Running);
        assert_eq!(fed.status(), VirtualCameraStatus::Running);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(camera.frames.load(Ordering::SeqCst), 0, "nobody watches");
        assert!(stop_camera_on_exit(fed.as_ref()));
        assert_eq!(camera.status(), VirtualCameraStatus::Ready);
        assert!(!stop_camera_on_exit(fed.as_ref()));
    }

    /// An encoder port that cannot say what it has.
    #[cfg(windows)]
    struct Unanswering;

    #[cfg(windows)]
    #[async_trait::async_trait]
    impl openrecord_application::ports::encoding::EncodingPort for Unanswering {
        async fn describe_backends(
            &self,
        ) -> Result<
            Vec<openrecord_application::ports::encoding::BackendDescriptor>,
            openrecord_application::ApplicationError,
        > {
            Err(openrecord_application::ApplicationError::NotImplemented(
                "describe",
            ))
        }

        async fn open_video_encoder(
            &self,
            _backend: &openrecord_application::ports::encoding::BackendId,
            _config: openrecord_application::ports::encoding::VideoEncoderConfig,
        ) -> Result<
            Box<dyn openrecord_application::ports::encoding::VideoEncoder + Send>,
            openrecord_application::ports::encoding::EncoderError,
        > {
            Err(
                openrecord_application::ports::encoding::EncoderError::UnsupportedConfig(
                    "none".into(),
                ),
            )
        }

        async fn open_audio_encoder(
            &self,
            _backend: &openrecord_application::ports::encoding::BackendId,
            _config: openrecord_application::ports::encoding::AudioEncoderConfig,
        ) -> Result<
            Box<dyn openrecord_application::ports::encoding::AudioEncoder + Send>,
            openrecord_application::ports::encoding::EncoderError,
        > {
            Err(
                openrecord_application::ports::encoding::EncoderError::UnsupportedConfig(
                    "none".into(),
                ),
            )
        }
    }

    #[cfg(windows)]
    fn destination_service() -> openrecord_application::services::destinations::DestinationService {
        openrecord_application::services::destinations::DestinationService::new(
            Arc::new(openrecord_application::in_memory::InMemoryDestinationRepository::default()),
            Arc::new(openrecord_application::in_memory::InMemoryCredentialStore::default()),
        )
    }

    #[cfg(windows)]
    #[test]
    fn the_encoders_described_are_handed_to_the_destinations_and_a_failed_probe_hands_none() {
        use openrecord_application::ports::encoding::{EncodingPort, VideoCodec};
        // The software encoder, as on a computer without NVENC.
        let destinations = destination_service();
        let ports: Vec<Box<dyn EncodingPort>> = vec![Box::new(openrecord_encoding::Rav1eBackend)];
        assert_eq!(hand_over_encoders(&destinations, ports), 1);
        let handed = destinations
            .encoders()
            .expect("the encoders were handed over");
        assert_eq!(handed.len(), 1);
        assert!(handed[0].supports_video_codec(VideoCodec::Av1));
        // Without NVENC, a profile left automatic on the default canvases
        // still passes on every platform: the software encoder makes it.
        for platform in ["twitch", "youtube", "custom"] {
            let checked = destinations.check_new_profile(
                &openrecord_domain::platform::PlatformId::new(platform),
                &openrecord_domain::stream::profile::DestinationProfile::default(),
                &openrecord_domain::canvas::CanvasSet::default(),
            );
            assert!(checked.is_ok(), "{platform}: {checked:?}");
        }
        // One port that cannot say: nothing is handed, rather than a
        // list that would refuse every profile.
        let destinations = destination_service();
        let ports: Vec<Box<dyn EncodingPort>> = vec![
            Box::new(openrecord_encoding::Rav1eBackend),
            Box::new(Unanswering),
        ];
        assert_eq!(hand_over_encoders(&destinations, ports), 0);
        assert!(destinations.encoders().is_none(), "nothing was handed");
        // No port at all: nothing either.
        assert_eq!(hand_over_encoders(&destinations, Vec::new()), 0);
        assert!(destinations.encoders().is_none(), "nothing was handed");
    }

    #[test]
    fn the_program_keeps_the_preferences_and_the_studio_it_composes_from() {
        use crate::sound::{AppAudio, AudioEncoders, NoSound};
        use openrecord_application::services::scene::SceneService;
        use openrecord_application::services::studio::StudioService;
        use openrecord_domain::studio::StudioCanvas;

        let preferences: Arc<dyn PreferencesStore> = preferences();
        let scenes = Arc::new(SceneService::in_memory());
        let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
        let program = program_on_canvases(
            Arc::new(openrecord_media_core::SystemMediaClock::new()),
            Arc::new(AppAudio::unavailable(
                NoSound::NoDevices,
                AudioEncoders::platform(),
            )),
            scenes,
            Arc::new(openrecord_capture::ImageFileLoader::new()),
            Arc::clone(&preferences),
            Some(FollowedProgram::new(Arc::clone(&studio), StudioCanvas::Pc)),
            SceneLinks::default(),
        );
        // Read at each start: the program and the canvases beside it hold
        // them, and the studio whose Programs they compose, on Windows.
        assert_eq!(Arc::strong_count(&preferences) > 1, cfg!(windows));
        assert_eq!(Arc::strong_count(&studio) > 1, cfg!(windows));
        drop(program);
        assert_eq!(Arc::strong_count(&preferences), 1);
        assert_eq!(Arc::strong_count(&studio), 1);
    }
}
