//! Open Record desktop application entry point and composition root.
//!
//! Responsibilities:
//!
//! - Initialize telemetry (tracing subscribers, structured logs), then
//!   take the app user model id the installer's shortcuts carry, before
//!   any window (ADR-0247).
//! - Apply the settings import or reset scheduled in Settings > Advanced
//!   before any store opens, and hand the Settings backup section the
//!   archive over the settings folder (ADR-0159, [`settings_backup`]).
//! - Wire platform sign-in for the saved destinations, on the platforms
//!   this build is registered with ([`sign_in_apps`], ADR-0370) or set up
//!   in `oauth-providers.json`, checked every hour on Twitch, with the refresh tokens beside the stream
//!   keys in the credential store (ADR-0189, ADR-0253, [`accounts`]).
//! - Wire the persistent destination list and the operating system's
//!   credential store (ADR-0014), the preferences file and the workspace
//!   layout file (ADR-0041).
//! - Wire the persistent audio routing and keep its destination mixes in
//!   step with the destination list (ADR-0021).
//! - Start the real-time audio engine once, on a thread of its own, with
//!   the saved routing, or the default one when it did not load: Desktop
//!   Audio, loopback of the default render endpoint through WASAPI on
//!   Windows; no microphone unless the routing has one. It is stopped
//!   after the window closed and the last recording stopped (ADR-0074).
//! - Wire the user's scene collections, one file each, with a
//!   `scenes.json` of an older version copied in once (ADR-0129), the
//!   import and export of scene files (ADR-0026), and save the open
//!   collection once more when the window closes.
//! - List the cameras and capture cards for the source menu through Media
//!   Foundation on Windows (ADR-0164).
//! - Share one studio over the scene service with the studio row, whose
//!   Program view draws the PC canvas's Program through the preview's
//!   captures, a stinger read from its folder played over its Program
//!   changes (ADR-0194). Record and Go Live compose that Program with
//!   NVENC (TASK.md 5.7b), and a recording's `{scene}` names it. Studio
//!   mode is put back as the last run left it (ADR-0273,
//!   [`studio_wiring`]).
//! - Draw the active scene for the preview stage, with display capture on
//!   Windows (Windows.Graphics.Capture, or DXGI Desktop Duplication where
//!   the system lacks it, ADR-0140), still images, text drawn with the
//!   system fonts (ADR-0139), each layer's filters applied on the CPU
//!   (ADR-0127), and the Direct3D 11 preview renderer on
//!   Windows or the CPU one (ADR-0028, ADR-0030).
//! - Give the fullscreen projectors their pictures: the Program of a
//!   canvas, the Preview or one scene (ADR-0334, [`projectors`]).
//! - Follow the user's rules of Advanced Automation, with the window or
//!   without it (ADR-0466, [`automation`]).
//! - Wire the Record control (ADR-0027): on Windows the primary display,
//!   NVENC H.264 or the software AV1 encoder, with the routed audio tracks
//!   in AAC (ADR-0074), into the folder chosen in Settings or the user's
//!   Videos folder; elsewhere the control says recording is not available
//!   yet. A recording still running when the window closes is stopped.
//! - Wire the Go Live control (ADR-0072): the program pipeline, whose
//!   capture and encoder Record shares with NVENC (ADR-0090), fanned out
//!   by the stream service over the RTMP and RTMPS adapter (ADR-0023) to
//!   every enabled destination, with the routed stream mix (ADR-0075). A
//!   stream still running when the window closes is ended. The
//!   stream service's status per destination feeds the Channels panel and
//!   the transport bar, and a failed destination can be retried alone.
//!   Before a start the upload is
//!   checked against the upload the user entered, and Go Live sends to the
//!   user's relay instead when one is on (ADR-0179); both are kept in
//!   `upload.json` beside the saved destination list. Each destination's
//!   stream profile is checked against the video encoders of this
//!   computer, probed at startup on a thread of its own (ADR-0178).
//! - Tell the audio engine whether a recording runs and whether the
//!   program is live, read from the two controls once a start succeeded,
//!   for the routing's conditional nodes (ADR-0200).
//! - Wrap the Record launcher with the automatic remux, which copies each
//!   recording that stopped cleanly into classic MP4 when the preferences
//!   ask for it (ADR-0122). At exit no remux starts from the exit's own
//!   Stop, and one still running is cancelled and removes its files
//!   (ADR-0177).
//! - Hand the Production tab the outputs beside a recording (ADR-0121,
//!   ADR-0122, [`media`]): the replay save, screenshots of the program
//!   preview, and the recordings library with its conversion to classic
//!   MP4 and its delete. The replay buffer follows its settings as they
//!   change in Settings (ADR-0149).
//! - Check the recordings folder for interrupted recordings at startup,
//!   on a thread of its own, unless that is turned off, and wire the recovery report that repairs
//!   them to copies (ADR-0025). The file being recorded is never touched.
//! - Wire the operating system's resource counters (ADR-0015), and the
//!   capability probes the System section of Settings > Advanced reports
//!   (ADR-0167).
//! - Wire the platform's exposure tracker, which tells the views whether a
//!   part of the window can be seen (ADR-0034).
//! - Wire the display languages the system prefers, which the interface
//!   follows unless the user picks one in Settings (ADR-0118), the
//!   system's high-contrast setting, which the palette follows
//!   (ADR-0157), and its animation setting, which the motion follows
//!   while its choice is System (ADR-0161).
//! - Wire the platform's virtual camera backend (ADR-0016), fed with the
//!   active scene while an application watches it (ADR-0180), and the
//!   install and removal of its component (ADR-0033). A camera still
//!   running when the window closes is stopped. Started as that
//!   elevated step (`--vcam-install`, `--vcam-uninstall`), the process
//!   does only the step and exits, before anything else runs.
//! - Share the pages of browser sources, each drawn by a process of its
//!   own, between the previews, Record, Go Live and the virtual camera
//!   (ADR-0313, [`browser_pages`]). Started as such a process, the program
//!   draws its page and does nothing else.
//! - Open the plugin host and hand the Plugins page of Settings its
//!   catalog; start the plugins the user turned on before, never in safe
//!   mode, and stop them at exit (ADR-0256, [`plugins`]).
//! - Let one Open Record run per user: a second start brings the window
//!   of the first forward and ends before any setting is read (ADR-0314,
//!   [`one_instance`]).
//! - Install the crash log hook before anything else, decide whether this
//!   start is a safe one, which opens no saved scene, layout, audio
//!   routing or plugin, and end the run in four phases within one budget
//!   ([`lifecycle`], ADR-0219, ADR-0265).
//! - Wire the folder of repaired copies, the size of the emergency
//!   reserve and how long crash logs and update installers are kept
//!   (ADR-0344, [`upkeep`]).
//! - Run the GPUI shell exposed by [`openrecord_ui`].
//!
//! See `docs/adr/0002-hexagonal-architecture.md`.

#![forbid(unsafe_code)]
// A release build on Windows is a windowed program: started from its
// shortcut it opens no console window next to the app (ADR-0035). Its log
// lines then go nowhere; a debug build keeps the console.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod accounts;
mod adaptive;
mod automation;
mod background;
mod browser_pages;
mod card_effects;
mod chat_wiring;
mod clip_feedback;
mod clip_shelf;
mod delay_clips;
#[cfg(not(windows))]
mod display_capture;
#[cfg(windows)]
mod early_device;
mod instant_delay;
mod kept_live;
mod lifecycle;
mod media;
mod notices;
mod one_instance;
mod opus_outputs;
mod performance;
mod plugin_analysis;
mod plugin_destinations;
mod plugin_filters;
mod plugin_pictures;
mod plugin_sounds;
mod plugins;
mod preview;
mod preview_media;
mod projectors;
mod recording;
mod recovery;
mod reports;
mod saves;
mod scene_audio;
mod scene_inputs;
mod settings_backup;
mod sign_in_apps;
mod sound;
mod sound_notices;
mod source_recordings;
mod stats;
mod stream_titles;
mod studio_wiring;
mod twitch_checks;
mod upkeep;
mod widgets;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::audio_engine::AudioEnginePort;
use openrecord_application::ports::capture::VideoCapturePort;
use openrecord_application::ports::live::upload::{InMemoryUploadSettings, UploadSettingsStore};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::program::StillImageLoader;
use openrecord_application::ports::recorder::{Recorder, RecordingLauncher, SceneOnAir};
use openrecord_application::ports::resources::OutputMeters;
use openrecord_application::ports::updates::UpdateInstaller;
use openrecord_application::services::adaptive_policy::AdaptiveLoop;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::breadcrumbs::{leave, Breadcrumb, Step};
use openrecord_application::services::capabilities::CapabilityService;
use openrecord_application::services::clip_canvases::ClipsBeside;
use openrecord_application::services::clip_keeper::ClipKeeper;
use openrecord_application::services::destination_audio_sync::RoutingAwareDestinations;
use openrecord_application::services::live::relay::UploadService;
use openrecord_application::services::live::LiveService;
use openrecord_application::services::program_canvas::FollowedProgram;
use openrecord_application::services::program_output::ProgramOutputs;
use openrecord_application::services::program_preview::rate::{PreviewedCanvas, RateSource};
use openrecord_application::services::program_preview::{
    PreviewConfig, PreviewPorts, ProgramPreviewService,
};
use openrecord_application::services::recorder::RecorderService;
use openrecord_application::services::recorder_space::SpaceValve;
use openrecord_application::services::recordings_folder::{MediaKind, RecordingsFolderService};
use openrecord_application::services::safe_mode::StartupMode;
use openrecord_application::services::scene::{SaveState, SceneCollections, SceneService};
use openrecord_application::services::source_status::SourceReconnects;
use openrecord_application::services::startup_trace::{self, mark};
use openrecord_application::services::streaming::{StreamingConfig, StreamingService};
use openrecord_application::services::studio::shared_capture::SharedCapturePort;
use openrecord_application::services::studio::stingers::StudioStingers;
use openrecord_application::services::studio::StudioService;
use openrecord_application::services::updates::{checks_for_updates, UpdateCheck, UpdatePlatform};
use openrecord_capture::{ImageFileLoader, ImageSequenceLoader};
use openrecord_compositor::FolderStingerLoader;
use openrecord_domain::studio::StudioCanvas;
use openrecord_domain::version::Version;
use openrecord_media_core::{MediaClock, SystemMediaClock};
use openrecord_platform::{
    SystemAnimations, SystemDisplayLanguages, SystemExposureTracker, SystemHighContrast,
    SystemResourceMonitor, SystemWindowBackdrop,
};
use openrecord_storage::paths::{
    DESTINATIONS_FILE, PREFERENCES_FILE, SCENES_FILE, SCENE_COLLECTIONS_DIR,
};
use openrecord_storage::scenes::JsonSceneLibrary;
use openrecord_storage::workspace::{JsonWorkspaceStore, WORKSPACE_FILE};
use openrecord_storage::{
    AudioRoutingFileError, DestinationFileError, FileRemovedDestinations, JsonAudioPresetCodec,
    JsonAudioRoutingRepository, JsonDestinationRepository, JsonEffectPresetFiles,
    JsonPreferencesStore, JsonSceneFiles, JsonUploadSettingsStore, OsCredentialStore,
    PreferencesFileError, AUDIO_ROUTING_FILE, REMOVED_DESTINATIONS_FILE, UPLOAD_SETTINGS_FILE,
};
use openrecord_streaming::StreamTransports;
use openrecord_ui::{
    AudioServices, MediaServices, NotificationInbox, Persistence, SavedFile, ScenePersistence,
    SceneServices, UiServices, UpdateServices,
};
use openrecord_updates::{installed_by_setup, portable, DownloadingInstaller, GithubReleases};
use tracing::{error, info, warn};
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::EnvFilter;

/// In a build made to be measured, every block of the heap is counted
/// under the code that asked for it (ADR-0478).
#[cfg(feature = "heap-sites")]
#[global_allocator]
static HEAP: openrecord_telemetry::heap_sites::SiteAllocator =
    openrecord_telemetry::heap_sites::SiteAllocator;

/// How long closing the window waits for a start or stop in flight.
const EXIT_WAIT: Duration = Duration::from_secs(60);

#[allow(clippy::too_many_lines)] // one start, step by step; each mark of its trace is a line
fn main() {
    // Before anything of the app: this program may have been started to
    // draw the page of a browser source, in a job of its own (ADR-0313).
    browser_pages::draw_if_asked();
    // The times of this start are said once, when asked (ADR-0478).
    trace_startup();
    // Then: a redacted crash log for every panic, then this start
    // counted before anything opens, safe or not (ADR-0219, ADR-0265).
    let first = lifecycle::crash_logs_first();
    // Then, before logging or any window: the elevated install step of
    // the virtual camera relaunches this executable (ADR-0033).
    if let Some(code) = openrecord_virtual_camera::run_setup_step() {
        std::process::exit(code);
    }
    start_process(first.recent());
    mark("log open");
    // After an update of a portable copy, the version it replaced still
    // ends (ADR-0365).
    portable::wait_for_replaced();
    // One Open Record per user: a second start brings the window of the
    // first forward and ends here, before any setting is read or this
    // start is counted (ADR-0314).
    let Some((run, alone)) = one_instance::begin(&first) else {
        return;
    };
    // Before anything saved is opened: this run may end where the one
    // before it did, and what that one left is sent first (ADR-0470).
    mark("alone");
    // The driver of the graphics card loads meanwhile (ADR-0487).
    #[cfg(windows)]
    if !run.mode().is_safe() && !background::started_by_system() {
        early_device::make(preview::CARD);
    }
    send_reports(&run, &first);
    mark("reports sent");
    let (services, routing) = saved_services(run.mode());
    mark("settings and scenes read");
    // One clock for the audio engine, the recordings and the previews: the
    // engine's blocks and the captured frames share one timeline
    // (ADR-0007, ADR-0022), and the sound of a video follows the picture
    // shown (ADR-0333).
    let media_clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let (services, studio) = studio_wiring::with_kept_studio(previews_on(services, &media_clock));
    run.flush_at_exit("studio mode", studio);
    mark("previews composed");
    let mut services = with_video_devices(services);
    let audio = audio_engine(&services, &media_clock, routing.clone(), run.open());
    mark("audio engine started");
    services.audio = mixer_services(&services, routing, &audio, run.mode());
    // The playback devices the Monitor bus may be given (ADR-0254), and
    // each input's device and buffer size in Settings > Audio (ADR-0285).
    audio.hand_devices(&mut services);
    // The one recordings folder: the Record control writes to it, the
    // Recording page of Settings shows and changes it, and the startup
    // recovery scan reads the folder its `current()` names at startup.
    let recordings = recording::recordings_folder(Arc::clone(&services.preferences));
    // The recording pipelines probe nothing until the Production tab
    // first asks for the status, on a background thread.
    let outputs = Arc::new(recovery::OutputsInUse::default());
    // The capture, encoder and audio tracks Go Live streams from, on the
    // engine's clock (ADR-0075). Record runs on them too with NVENC
    // (ADR-0090), on a pipeline of its own with rav1e.
    let images: Arc<dyn StillImageLoader> = Arc::new(ImageFileLoader::new());
    let (program, canvases) = program_and_canvases(&services, &media_clock, &audio, &images);
    mark("program composed");
    // What happens away from the window reaches its notifications, and
    // the system's while it is not in front (ADR-0247): a recording the
    // disk space watch stopped, an automatic remux that wrote its copy.
    let inbox = notices::hand_inbox(&mut services);
    let RecordControl {
        recorder,
        remux_jobs,
        meters,
    } = record_control(
        |valve| {
            recording::launcher(
                Arc::clone(&media_clock),
                Arc::clone(&audio),
                &program,
                valve,
                canvases.as_deref(),
            )
        },
        &services.preferences,
        &recordings,
        &outputs,
        studio_wiring::scene_on_air(&services),
        notices::stop_notices(&inbox),
    );
    let sources = source_recordings::compose(&mut services, &program, &recordings, &outputs, &run);
    let recorder = sources.followed(recorder);
    hand_recorder(&mut services, &recorder, meters, &remux_jobs);
    mark("recorder composed");
    // The outputs beside a recording (TASK.md 8.7): the replay save, the
    // screenshot, the recordings library with its remux and delete, in
    // the recordings folder, each keeping the critical disk space level
    // free.
    let shelf = clip_shelf::ClipShelf::at_run(services.preferences_persistence, &inbox);
    let (media, replays) = media::services(
        &services,
        &recordings,
        &outputs,
        &program,
        &shelf,
        &remux_jobs,
        canvases.as_deref(),
    );
    let clips = counted_saves(&mut services, media, replays, &run, &inbox);
    mark("clips and library composed");
    // A replay length or memory cap saved in Settings reaches the replay
    // buffer within a second, whatever runs (ADR-0149).
    let replay_settings = program.follow_replay_settings(
        Arc::clone(&services.preferences),
        recording::REPLAY_SETTINGS_POLL,
    );
    // Not at startup when Settings > Recovery turned that off (ADR-0249).
    services.recovery = recovery::start(
        recordings.current().as_deref(),
        sources.folders(),
        outputs,
        &services.preferences,
    );
    media::hand_folder(&mut services, recordings, &remux_jobs);
    mark("recovery started");
    let (mut services, plugins) = plugins::at_launch(with_system_ports(services), run.mode());
    mark("plugins launched");
    run.stop_at_exit("plugins", plugins);
    run.end_at_exit("browser sources", browser_pages::closed_at_exit());
    let camera = fed_camera(&services, images, &media_clock);
    services.virtual_camera = Arc::clone(&camera);
    services.updates = update_services();
    run.end_at_exit("own files", upkeep::compose(&mut services, &first));
    services.camera_setup = camera_setup();
    mark("camera, updates and own files composed");
    // The Go Live control (ADR-0072): the enabled destinations of the
    // destination service, over the program pipeline.
    let live = go_live(
        &mut services,
        &program,
        &audio,
        &media_clock,
        canvases.as_deref(),
        clips,
        stream_service,
    );
    let (conditions, rules) =
        routing_conditions(&mut services, &recorder, &live, &audio, &program, &inbox);
    mark("go live and routing composed");
    let background = keep_clips(&mut services, &program, canvases.as_deref(), &shelf, &run);
    let readers = start_readers(&run, &mut services, program.outputs, canvases.as_deref());
    let saved_scenes = saved_scenes(&services);
    automation::compose(&mut services, &rules, &run, &inbox);
    list_camera(&services, run.mode());
    services.startup = run.window_opens();
    services.startup.background = background;
    mark("composition done");
    run_window(run, services, alone, rules, move |run| {
        // The threads that only read first, then the followers, in order.
        end_readers(run, readers);
        end_followers(run, replay_settings, conditions);
        // Skipped when Windows ends the session; in four phases within one
        // budget (ADR-0265).
        run.exit(live, remux_jobs, camera, recorder, saved_scenes, audio);
    });
}

/// Keep the times of this start when `OPENRECORD_STARTUP_TRACE` is set, to
/// say them once the window has drawn (ADR-0478). Its value may be the
/// moment the process was asked for, in microseconds since the Unix epoch,
/// by whoever started it: the times then count from there.
fn trace_startup() {
    if let Ok(origin) = std::env::var("OPENRECORD_STARTUP_TRACE") {
        startup_trace::begin(origin.trim().parse().ok());
        mark("main");
    }
    // A build made to be measured lists its heap when a file asks.
    #[cfg(feature = "heap-sites")]
    if let Some(prefix) = std::env::var_os("OPENRECORD_HEAP_SITES") {
        openrecord_telemetry::heap_sites::answer_requests(prefix.into());
    }
}

/// Run the window until it closes, then `end` the run; another start brings
/// it forward meanwhile. The rules act no more then, before the recording is
/// stopped: one could start it again (ADR-0466). The interface calls the end
/// itself: macOS ends the process without a return from there (ADR-0489).
fn run_window(
    run: lifecycle::Run,
    mut services: UiServices,
    alone: one_instance::Alone,
    rules: automation::RulesSlot,
    end: impl FnOnce(&lifecycle::Run) + 'static,
) {
    alone.hand_to(&mut services);
    services.startup.system_quit =
        openrecord_platform::SystemQuitRequests::hear().map(|requests| Arc::new(requests) as _);
    leave(Breadcrumb::of(Step::Ready));
    openrecord_ui::run(services, move |opened| {
        run.window_ran(opened);
        automation::end(&rules);
        alone.window_closed();
        end(&run);
        info!("openrecord desktop exiting");
    });
}

/// Give `services` the Record control, and the disk space left, in the
/// transport bar while recording (ADR-0162), when something reads it. The
/// end of each automatic remux of `remux_jobs` is said to the user.
fn hand_recorder(
    services: &mut UiServices,
    recorder: &Arc<dyn Recorder>,
    meters: Option<Arc<dyn OutputMeters>>,
    remux_jobs: &recording::RemuxJobs,
) {
    let inbox = notices::hand_inbox(services);
    remux_jobs.when_failed(notices::remux_failed_notice(Arc::clone(&inbox)));
    remux_jobs.when_remuxed(notices::remux_notice(inbox));
    services.recorder = Arc::clone(recorder);
    if let Some(meters) = meters {
        services.output_meters = meters;
    }
}

/// The scenes the exit saves once more: those kept in a file.
fn saved_scenes(services: &UiServices) -> Option<Arc<SceneService>> {
    (services.scenes.persistence == ScenePersistence::Saved)
        .then(|| Arc::clone(&services.scenes.service))
}

/// Give `services` the outputs of `media`, their saves counted. Returned is
/// what saves the clips of a delayed stream through `replays`, each end
/// said in `inbox`. The exit of `run` waits for both.
fn counted_saves(
    services: &mut UiServices,
    media: MediaServices,
    replays: Arc<recording::ReplaySaver>,
    run: &lifecycle::Run,
    inbox: &Arc<NotificationInbox>,
) -> Arc<delay_clips::DelayClips> {
    // A replay is only in memory until its file is complete: the exit
    // waits for a save in progress.
    let saves;
    (services.media, saves) = saves::counted(media);
    // What the viewers of a delayed stream did not see, saved when the
    // user asks, and waited for as a replay is (ADR-0300).
    let clips = Arc::new(delay_clips::DelayClips::new(
        replays,
        saves.in_flight(),
        notices::delay_clip_notice(Arc::clone(inbox)),
    ));
    run.finish_at_exit("saves", saves);
    clips
}

/// Open the log, then take the id Windows knows the program by, which
/// must come before any window (ADR-0247).
fn start_process(recent: &openrecord_telemetry::RecentLog) {
    init_tracing(recent);
    info!(
        version = env!("CARGO_PKG_VERSION"),
        "openrecord desktop starting"
    );
    notices::take_app_id();
}

/// The virtual camera of this copy; the one of the Microsoft Store has none,
/// as its component needs an administrator (ADR-0472).
fn virtual_camera() -> Arc<dyn openrecord_application::ports::virtual_camera::VirtualCameraPort> {
    if openrecord_platform::package::is_packaged() {
        return openrecord_virtual_camera::unsupported_virtual_camera(
            openrecord_virtual_camera::STORE_REASON,
        );
    }
    openrecord_virtual_camera::platform_virtual_camera()
}

/// What this copy can install for that camera.
fn camera_setup() -> Arc<dyn openrecord_application::ports::virtual_camera::VirtualCameraSetup> {
    if openrecord_platform::package::is_packaged() {
        return openrecord_virtual_camera::unavailable_camera_setup(
            openrecord_virtual_camera::STORE_REASON,
        );
    }
    openrecord_virtual_camera::platform_camera_setup()
}

/// The virtual camera, composing the program of the scenes of
/// `services` while an application watches it (ADR-0180), with `images`
/// and stamped on `clock`; Reconnect reopens its sources too (ADR-0197).
/// It shows the studio's Program, as Record and Go Live do (ADR-0273).
fn fed_camera(
    services: &UiServices,
    images: Arc<dyn StillImageLoader>,
    clock: &Arc<dyn MediaClock>,
) -> Arc<dyn openrecord_application::ports::virtual_camera::VirtualCameraPort> {
    recording::fed_camera(
        virtual_camera(),
        Arc::clone(&services.scenes.service),
        images,
        Arc::clone(clock),
        recording::SceneLinks::of(services),
        followed_program(services),
    )
}

/// Put the installed virtual camera in the system's list, off, on a thread
/// of its own: a program opened before the camera is turned on then knows
/// it already (ADR-0426). Nothing waits for the thread, not even the exit.
fn list_camera(services: &UiServices, mode: StartupMode) {
    let elsewhere = std::env::var_os(openrecord_storage::paths::CONFIG_DIR_ENV)
        .is_some_and(|folder| !folder.is_empty());
    if !lists_camera(mode, services.preferences_persistence, elsewhere) {
        return;
    }
    let camera = services.camera();
    let spawned = std::thread::Builder::new()
        .name("virtual camera at launch".into())
        .spawn(move || {
            if let Err(error) = camera.list() {
                warn!(%error, "the virtual camera is not in the list until it is started");
            }
        });
    if let Err(error) = spawned {
        warn!(%error, "no thread to list the virtual camera; it is listed once started");
    }
}

/// Whether a launch lists the camera. The list is the account's, so only a
/// launch that reads the user's own settings touches it: a safe start, with
/// preferences that could not be opened or with settings kept `elsewhere`,
/// as a measurement has, would replace the name the user gave the camera.
fn lists_camera(mode: StartupMode, preferences: Persistence, elsewhere: bool) -> bool {
    !mode.is_safe() && preferences == Persistence::Saved && !elsewhere
}

/// What [`record_control`] builds.
struct RecordControl {
    /// The Record control.
    recorder: Arc<dyn Recorder>,
    /// The automatic remuxes it runs, for the exit to cancel.
    remux_jobs: Arc<recording::RemuxJobs>,
    /// The free space of its space watch, `None` when the watch could not
    /// start.
    meters: Option<Arc<dyn OutputMeters>>,
}

/// The program (ADR-0075) composing the first enabled canvas of
/// Settings > Video, read at each start (ADR-0130), with the PC canvas's
/// Program of the studio; and every other enabled canvas on a pipeline
/// of its own beside it, made at the first start that asks for it
/// (ADR-0276). Nothing is probed or opened here.
fn program_and_canvases(
    services: &UiServices,
    clock: &Arc<dyn MediaClock>,
    audio: &Arc<sound::AppAudio>,
    images: &Arc<dyn StillImageLoader>,
) -> (
    recording::Program,
    Option<Arc<recording::canvases::Canvases>>,
) {
    let program = recording::program_on_canvases(
        Arc::clone(clock),
        Arc::clone(audio),
        Arc::clone(&services.scenes.service),
        Arc::clone(images),
        Arc::clone(&services.preferences),
        followed_program(services),
        recording::SceneLinks::of(services),
    );
    let canvases = recording::canvases::canvases(&program, Arc::clone(&services.preferences));
    (program, canvases)
}

/// The PC canvas's Program of the studio the studio row drives, for
/// Record, Go Live and the virtual camera to compose instead of the
/// active scene (TASK.md 5.7b), with each canvas's stinger the studio's
/// stingers read, for a follower of the Mobile canvas; `None` without
/// a shared studio. Outside studio mode the row puts each scene picked
/// on air, so the program follows the scene shown in Production.
fn followed_program(services: &UiServices) -> Option<FollowedProgram> {
    let studio = services.studio.shared(&services.scenes.service)?;
    let followed = FollowedProgram::new(Arc::clone(studio), StudioCanvas::Pc);
    if let Some(stingers) = &services.studio.stingers {
        let canvas = followed.clone();
        // Called under the stingers' lock: it only hands the stinger over.
        stingers.connect(Arc::new(move |on, stinger| {
            canvas.on(on).set_stinger(stinger);
        }));
    }
    Some(followed)
}

/// The Record control (ADR-0027) over what `launcher` makes, writing into
/// `recordings` with each file listed in `outputs` while it is written
/// (ADR-0025). Each finished recording is also copied to classic MP4 when
/// `preferences` ask for it (ADR-0122), and the remuxes it runs are
/// returned for the exit to cancel (ADR-0177). The recorder stops before
/// the disk is full and says when space is low. One valve is between the
/// recordings' writes and the space watch, the one `launcher` is given: a
/// write that finds the volume full gets the emergency reserve back and
/// stops the recording (ADR-0084). `stops` is told when the watch stops a
/// recording and when one ends on its own. That watch's free space is
/// returned too, for the transport bar (ADR-0162). A pattern's `{scene}` is
/// the name of the scene `scene` says is on air at the start (TASK.md
/// 8.1f).
fn record_control(
    launcher: impl FnOnce(SpaceValve) -> Arc<dyn RecordingLauncher>,
    preferences: &Arc<dyn PreferencesStore>,
    recordings: &Arc<RecordingsFolderService>,
    outputs: &Arc<recovery::OutputsInUse>,
    scene: Arc<dyn SceneOnAir>,
    stops: notices::StopNotices,
) -> RecordControl {
    let valve = SpaceValve::new();
    let launcher = launcher(valve.clone());
    let (launcher, remux_jobs) = recording::with_auto_remux(launcher, Arc::clone(preferences));
    let recorder = Arc::new(
        RecorderService::new(
            recovery::track(launcher, outputs),
            recordings.kept_in(MediaKind::Recording),
        )
        .with_scene(scene)
        .with_ended_hook(stops.ended),
    );
    let (recorder, meters) = recording::watch_space(
        recorder,
        recordings.kept_in(MediaKind::Recording),
        Arc::clone(preferences),
        valve,
        Some(stops.low_space),
    );
    RecordControl {
        recorder,
        remux_jobs,
        meters,
    }
}

/// Tell the engine of `audio` whether `recorder` records and whether
/// `live` streams (ADR-0200), so a route of the routing that holds only
/// while recording or live opens and closes with them, whatever stopped
/// them. The controls of `services` become theirs woken by a start, so
/// nothing is read before one. Until the returned watch is dropped. The
/// sound that is missing meanwhile, all of it in what `program` streams
/// included, is said in `inbox`. The rules put in the returned slot see
/// both too (ADR-0466).
fn routing_conditions(
    services: &mut UiServices,
    recorder: &Arc<dyn Recorder>,
    live: &Arc<LiveService>,
    audio: &Arc<sound::AppAudio>,
    program: &recording::Program,
    inbox: &Arc<NotificationInbox>,
) -> (recording::ConditionWatch, automation::RulesSlot) {
    let rules = automation::RulesSlot::default();
    let told = automation::outputs_told(Arc::clone(&rules), Arc::clone(&services.stream_status));
    let told = source_recordings::told_of_main(told, Arc::clone(recorder));
    let sound = sound_notices::sound_watch(
        audio,
        services.audio.routing.clone(),
        program.silent_stream(),
        Arc::clone(recorder),
        Arc::clone(inbox),
    );
    let audio = Arc::clone(audio);
    let watch = recording::follow_conditions(
        services.every_recorder(recorder),
        Arc::clone(live) as _,
        Box::new(move || {
            // Never waits: an engine still starting is told once it runs.
            let engine = audio.engine(Duration::ZERO).ok()?;
            Some(engine as Arc<dyn AudioEnginePort>)
        }),
        sound,
        told,
        recording::CONDITIONS_POLL,
    );
    if let Some(sources) = &services.source_recordings {
        let arm = watch.arm();
        sources.when_started(move || arm.wake());
    }
    services.recorder = Arc::new(recording::ArmedRecorder::new(
        Arc::clone(recorder),
        watch.arm(),
    ));
    services.live = Arc::new(recording::ArmedLive::new(
        Arc::clone(live) as _,
        watch.arm(),
    ));
    (watch, rules)
}

/// A streaming service over every protocol a destination may use: RTMP
/// and RTMPS (ADR-0023), SRT and WHIP (ADR-0312), and over the plugins that
/// take the stream (ADR-0452). Opens nothing.
fn stream_service() -> StreamingService {
    StreamingService::new(
        Arc::new(StreamTransports {
            plugins: Some(plugin_destinations::shared()),
            ..StreamTransports::default()
        }),
        StreamingConfig::default(),
    )
}

/// The Go Live control (ADR-0072) over the outputs of `program`: the enabled
/// destinations of the destination service of `services`, over the services
/// `make` makes, [`stream_service`] in the app. Its status per destination
/// goes to `services` for the Channels panel and the transport bar. Before
/// a start the upload is checked, and it streams to the relay when one is
/// on (ADR-0179), as [`upload_service`] keeps them. Settings > Output sets
/// the encoder `program` opens for Go Live and Record (ADR-0263).
fn go_live(
    services: &mut UiServices,
    program: &recording::Program,
    audio: &Arc<sound::AppAudio>,
    clock: &Arc<dyn MediaClock>,
    canvases: Option<&recording::canvases::Canvases>,
    clips: Arc<delay_clips::DelayClips>,
    make: impl Fn() -> StreamingService,
) -> Arc<LiveService> {
    services.output_encoder = recording::output_encoder(program);
    // The previews draw as often as it is given a picture (ADR-0372).
    preview::rate::program_encoding().follow(&services.output_encoder);
    recording::offer_graphics_cards(services, program);
    let outputs = Arc::clone(&program.outputs);
    // Instant Delay on the capture's clock, dormant until a stream
    // starts with a delay set (ADR-0258).
    let delay = instant_delay::compose(services, &outputs, Arc::clone(clock), clips);
    // The sources the saved choice keeps live past it, read when a
    // program's sound is planned (ADR-0243).
    audio.keep_sources_live(Arc::new(kept_live::KeptSources::new(
        Arc::clone(&services.preferences),
        Arc::clone(&services.destinations),
    )));
    let streaming = Arc::new(make());
    // Each destination whose profile takes another canvas streams from
    // that canvas's pipeline, each canvas's statuses read together
    // (ADR-0276).
    let on_canvases = recording::canvases::canvas_live(canvases, &streaming, make);
    services.stream_status = Arc::clone(&on_canvases.status);
    // The Stats panel's media figures, over these destinations, `audio`'s
    // engine, the program pipeline and those of the canvases beside it
    // (ADR-0267).
    let beside = canvases.map(recording::canvases::Canvases::outputs);
    stats::with_media_meters(services, audio, &outputs, beside);
    // Saved beside the destination list when it is the saved one.
    let upload_dir = (services.persistence == Persistence::Saved)
        .then(openrecord_storage::config_dir)
        .flatten();
    let upload = shared_upload(services, upload_dir.as_deref());
    // Through a relay every channel has the same delay (ADR-0420).
    delay.relayed_by(Arc::clone(&upload));
    let live = LiveService::new(
        outputs,
        streaming,
        Arc::clone(&services.destination_service),
    )
    .with_upload(upload)
    .with_delay(delay)
    // No stream without a scene (ADR-0411).
    .with_scene(studio_wiring::scene_on_air(services));
    // The channels' titles, set on their platforms once the stream runs,
    // with the accounts connected in Settings (ADR-0190, ADR-0348).
    let live = stream_titles::with_titles(live, services);
    twitch_checks::start(services);
    let live = Arc::new(on_canvases.live(live));
    services.live = Arc::clone(&live) as _;
    live
}

/// The upload the user entered and the optional relay (ADR-0179), over
/// the destination service and credential store of `services`, the relay's
/// key kept where the destinations keep theirs. The settings are kept in
/// `upload.json` in `dir`, the per-user config directory, when there is
/// one: the destination list is saved; in memory otherwise.
fn upload_service(services: &UiServices, dir: Option<&Path>) -> Arc<UploadService> {
    Arc::new(UploadService::new(
        upload_settings(dir),
        Arc::clone(&services.credentials),
        Arc::clone(&services.destination_service),
    ))
}

/// [`upload_service`] over `services` and `dir`, also given to `services`
/// for Settings > Destinations, which edits what Go Live reads.
fn shared_upload(services: &mut UiServices, dir: Option<&Path>) -> Arc<UploadService> {
    let upload = upload_service(services, dir);
    services.upload = Some(Arc::clone(&upload));
    upload
}

/// The upload settings in `upload.json` of `dir`, or in memory without
/// one or when the file cannot be used. A file that cannot be read is
/// left as it was and the defaults apply until the user changes them.
fn upload_settings(dir: Option<&Path>) -> Arc<dyn UploadSettingsStore> {
    if let Some(dir) = dir {
        match JsonUploadSettingsStore::open(dir.join(UPLOAD_SETTINGS_FILE)) {
            Ok(opened) => {
                if let Some(unread) = opened.unread {
                    warn!(%unread, "the upload settings were not read; the defaults apply until they change");
                }
                return Arc::new(opened.store);
            }
            Err(error) => warn!(%error, "the upload settings are kept in memory for this session"),
        }
    }
    Arc::new(InMemoryUploadSettings::default())
}

/// The audio routing kept in `path` (`audio-routing.json`, ADR-0021). An
/// unreadable file is moved aside, which `services` tell the user, and the
/// default routing used; a file
/// this build cannot use (a newer version, a claim on it) leaves the
/// routing unloaded, with a warning, and `None` is returned.
fn open_audio_routing(path: &Path, services: &mut UiServices) -> Option<Arc<AudioRoutingService>> {
    let opened = match JsonAudioRoutingRepository::open(path) {
        Ok(opened) => opened,
        Err(error) => {
            warn!(%error, "the audio routing is not loaded for this session");
            let newer = matches!(error, AudioRoutingFileError::NewerSchema { .. });
            notices::tell_not_kept(services, newer);
            return None;
        }
    };
    if let Some(aside) = &opened.set_aside {
        error!(
            moved_to = %file_name(aside),
            "the audio routing was unreadable and was moved aside; starting with the default routing"
        );
        notices::tell_set_aside(services, SavedFile::Audio);
    }
    info!("audio routing opened");
    match AudioRoutingService::open(Arc::new(opened.repository), Arc::new(JsonAudioPresetCodec)) {
        Ok(routing) => Some(Arc::new(routing)),
        Err(error) => {
            warn!(%error, "the audio routing is not loaded for this session");
            None
        }
    }
}

/// Stop what records and plays after the window closed, in order: the
/// recording still running, which reads the engine's taps until it
/// stops, waiting up to `wait` for a start or stop in flight; then the
/// audio engine and every device stream (ADR-0074). Returns whether a
/// recording was stopped and whether an engine was running.
#[cfg(all(test, windows))]
fn stop_media_on_exit(
    recorder: &dyn openrecord_application::ports::recorder::Recorder,
    audio: &sound::AppAudio,
    wait: Duration,
) -> (bool, bool) {
    let recording = recording::stop_on_exit(recorder, wait);
    let engine = audio.stop();
    (recording, engine)
}

/// The mixer's services: it edits the `routing` the engine `audio` runs
/// and shows its meters (ADR-0074), or says why there is none in `mode`.
fn mixer_services(
    services: &UiServices,
    routing: Option<Arc<AudioRoutingService>>,
    audio: &sound::AppAudio,
    mode: StartupMode,
) -> AudioServices {
    match routing {
        Some(routing) => AudioServices {
            // The sound of the scenes on air plays as its inputs
            // (ADR-0274, ADR-0304).
            routing: Some(scene_audio::follow_scenes(services, routing)),
            meters: audio.meters(),
            levels: audio.meter_levels(),
            unavailable: String::new(),
            preset_files: Arc::new(JsonEffectPresetFiles),
        },
        None => AudioServices::unavailable(lifecycle::routing_unavailable(mode)),
    }
}

/// The services with the destinations, the audio routing and what else
/// was saved, as `mode` lets it be read; the routing too. Adapters replace
/// the remaining in-memory services as they are wired.
fn saved_services(mode: StartupMode) -> (UiServices, Option<Arc<AudioRoutingService>>) {
    leave(Breadcrumb::of(Step::OpeningSavedSources));
    let (services, persistent) = with_persistent_destinations(UiServices::in_memory());
    let (services, routing) = with_saved_routing(services, mode, persistent);
    let services = services.with_destination_service();
    // Stream profiles are checked against this computer's encoders once
    // a thread of its own has probed them (ADR-0178).
    recording::hand_encoders(Arc::clone(&services.destination_service));
    (with_what_was_kept(services, mode), routing)
}

/// The audio engine ([`start_audio`]), giving the WHIP destinations of
/// `services` their mix in Opus (ADR-0312).
fn audio_engine(
    services: &UiServices,
    clock: &Arc<dyn MediaClock>,
    routing: Option<Arc<AudioRoutingService>>,
    open: impl Fn() -> bool + Send + 'static,
) -> Arc<sound::AppAudio> {
    let destinations = Arc::clone(&services.destination_service);
    let audio =
        start_audio(clock, routing, open).with_opus(opus_outputs::OpusOutputs::new(destinations));
    plugin_analysis::follow(audio.analysed(Arc::clone(clock)));
    Arc::new(audio)
}

/// Start the audio engine with `routing`, or the default routing when it
/// did not load, stamped on `clock` (ADR-0074): WASAPI on Windows, with
/// its mixer thread in MMCSS "Pro Audio"; PipeWire or PulseAudio on Linux
/// (ADR-0384), which also works when its server starts after the
/// application; Core Audio on macOS (ADR-0387). It opens no device before
/// `open` says that this version may be used.
fn start_audio(
    clock: &Arc<dyn MediaClock>,
    routing: Option<Arc<AudioRoutingService>>,
    open: impl Fn() -> bool + Send + 'static,
) -> sound::AppAudio {
    sound::AppAudio::start_keeping(
        sound::EngineParts {
            config: openrecord_audio::AudioEngineConfig::default(),
            devices: openrecord_audio_devices::default_backend(Arc::clone(clock)),
            realtime: openrecord_audio_devices::default_realtime(),
            clock: Arc::clone(clock),
        },
        routing,
        sound::AudioEncoders::platform(),
        // The buffer sizes chosen in Settings > Audio (ADR-0285).
        sound::kept_buffer_sizes(),
        open,
    )
}

/// The crash and error reports, sent once the user said yes (ADR-0367, ADR-0377). A development build never sends any.
fn send_reports(run: &lifecycle::Run, first: &lifecycle::FirstSteps) {
    use openrecord_application::ports::system_capabilities::PlatformCapabilities as _;
    use openrecord_application::ports::telemetry_consent::TELEMETRY_ENDPOINT;

    let to = (!cfg!(debug_assertions)).then(|| {
        let os = openrecord_platform::SystemPlatformCapabilities.os_version();
        openrecord_updates::HttpsFaultReports::new(TELEMETRY_ENDPOINT, os)
    });
    run.send_reports(first.recent(), to);
}

/// The threads that read what the outputs do: the performance statistics,
/// and the adaptive policy.
type Readers = (Option<performance::Measuring>, Option<AdaptiveLoop>);

/// Start both, once the outputs' ports of `services` are final, and what
/// tells the viewers to the plugins that ask.
fn start_readers(
    run: &lifecycle::Run,
    services: &mut UiServices,
    outputs: Arc<ProgramOutputs>,
    canvases: Option<&recording::canvases::Canvases>,
) -> Readers {
    viewer_counts::start(services);
    let measuring = measure_performance(run, services, Arc::clone(&outputs), canvases);
    (measuring, adaptive::start(services, outputs))
}

/// End both, once the statistics are written down; a statistic being sent
/// is not waited for.
fn end_readers(run: &lifecycle::Run, (measuring, adaptive): Readers) {
    drop(measuring);
    end_adaptive(run, adaptive);
}

/// The performance statistics of each recording and stream made with
/// `outputs` and the pipelines of `canvases`, and the usage statistics,
/// measured and sent once the user said yes (ADR-0368, ADR-0369).
/// A development build measures none.
/// Call it once the stream status and the media meters of `services` are
/// the real ones.
fn measure_performance(
    run: &lifecycle::Run,
    services: &mut UiServices,
    outputs: Arc<ProgramOutputs>,
    canvases: Option<&recording::canvases::Canvases>,
) -> Option<performance::Measuring> {
    use openrecord_application::ports::system_capabilities::PlatformCapabilities as _;
    use openrecord_application::ports::telemetry_consent::TELEMETRY_ENDPOINT;

    if cfg!(debug_assertions) {
        return None;
    }
    let beside = canvases.map(recording::canvases::Canvases::outputs);
    let readings = performance::AppReadings::new(
        stats::Pipelines::new(outputs, beside),
        Arc::clone(stats::media_metrics()),
        performance::Parts::of(services, Some(run.since_start())),
    );
    let reports = openrecord_updates::HttpsPerformanceReports::new(
        TELEMETRY_ENDPOINT,
        env!("CARGO_PKG_VERSION"),
        openrecord_platform::SystemPlatformCapabilities.os_version(),
    );
    performance::start(
        run.statistics(),
        readings,
        reports,
        performance::LOOK_PERIOD,
    )
}

/// The update check and installer (ADR-0036). A development build and
/// the `0.0.0` placeholder version never look for updates. On Windows x64
/// the update is downloaded into the temporary folder and installed; where
/// it cannot be, the release page opens. The Microsoft Store updates its own
/// copy, which looks for nothing (ADR-0472).
fn update_services() -> UpdateServices {
    let version = env!("CARGO_PKG_VERSION");
    let current = match version.parse::<Version>() {
        Ok(current) => current,
        Err(error) => {
            warn!(%error, "the program's version is not SemVer: no update check");
            return UpdateServices::none(version);
        }
    };
    if openrecord_platform::package::is_packaged()
        || !checks_for_updates(&current, cfg!(debug_assertions))
    {
        return UpdateServices::none(version);
    }
    let (platform, installer) = update_installer();
    UpdateServices {
        check: Some(Arc::new(UpdateCheck::new(
            Arc::new(GithubReleases::new()),
            current,
            platform,
        ))),
        installer,
        version: version.to_owned(),
    }
}

/// How this copy is updated: by the release's setup program when that
/// installed it, by itself when it is a portable copy in a folder it can
/// write to (ADR-0365), from the disk image opened for the user on macOS
/// (ADR-0398), and by the user elsewhere.
fn update_installer() -> (UpdatePlatform, Option<Arc<dyn UpdateInstaller>>) {
    let by_hand = (UpdatePlatform::DownloadPage, None);
    let downloads = upkeep::update_folder();
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        let image = DownloadingInstaller::mac_disk_image(downloads);
        return (UpdatePlatform::MacDiskImage, Some(Arc::new(image)));
    }
    let linux = cfg!(all(target_os = "linux", target_arch = "x86_64"));
    if !linux && !cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        return by_hand;
    }
    let Ok(program) = std::env::current_exe() else {
        return by_hand;
    };
    if linux {
        if !portable::is_unpacked_release(&program) || !portable::can_replace(&program) {
            return by_hand;
        }
        let archive = DownloadingInstaller::linux_portable(downloads, program);
        return (UpdatePlatform::LinuxPortable, Some(Arc::new(archive)));
    }
    if installed_by_setup(&program) {
        let setup = DownloadingInstaller::windows_setup(downloads);
        (UpdatePlatform::WindowsX64, Some(Arc::new(setup)))
    } else if portable::can_replace(&program) {
        let archive = DownloadingInstaller::windows_portable(downloads, program);
        (UpdatePlatform::WindowsPortable, Some(Arc::new(archive)))
    } else {
        by_hand
    }
}

/// The ports that read the operating system: its resource counters
/// (ADR-0015), the capability probes (ADR-0167), the window's backdrop
/// (ADR-0032), the exposure tracker (ADR-0034), and the languages,
/// contrast and animations the system is set to.
fn with_system_ports(mut services: UiServices) -> UiServices {
    services.resources = Arc::new(SystemResourceMonitor::new());
    services = with_capabilities(services);
    services.window_backdrop = Arc::new(SystemWindowBackdrop::new());
    // The chat's adapters and time zone; no chat is joined and no key read
    // before the user opens the chat (ADR-0255, ADR-0305).
    services = chat_wiring::with_chat(services);
    // Its thread and hooks start with the first watched region.
    services.exposure = Arc::new(SystemExposureTracker::new());
    services = with_system_languages(services);
    services = with_system_contrast(services);
    // Toasts open at the first event told while the window is behind;
    // global hotkeys register once a shortcut is switched on for the
    // background (ADR-0247, ADR-0248).
    services = notices::with_system_notices(services);
    with_system_motion(services)
}

/// The display languages the system prefers (ADR-0118): the interface
/// speaks the first one it has, unless the user picks one in Settings.
/// The shell reads them once, as the window opens.
fn with_system_languages(services: UiServices) -> UiServices {
    UiServices {
        system_languages: Arc::new(SystemDisplayLanguages),
        ..services
    }
}

/// The system's high-contrast setting (ADR-0157): the palette turns to
/// its high-contrast form while it is on. The shell reads it when the
/// window opens, is activated or changes appearance.
fn with_system_contrast(services: UiServices) -> UiServices {
    UiServices {
        system_contrast: Arc::new(SystemHighContrast),
        ..services
    }
}

/// The system's animation setting (ADR-0161): while the motion choice of
/// Settings is System, the interface stops animating when the system's
/// animations are off. The shell reads it at start and when the window
/// is activated.
fn with_system_motion(services: UiServices) -> UiServices {
    UiServices {
        system_motion: Arc::new(SystemAnimations),
        ..services
    }
}

/// The capability probes of the System section of Settings > Advanced
/// (ADR-0167). Nothing is probed here: the page asks for the report on
/// its background executor, as drivers load while it is made.
fn with_capabilities(services: UiServices) -> UiServices {
    UiServices {
        capabilities: Some(capability_service()),
        ..services
    }
}

/// The probes of this system: the operating system and the window's
/// transparency, the GPU adapters and the capture APIs, and NVENC's
/// driver library on Windows and Linux; macOS has none.
fn capability_service() -> CapabilityService {
    let platform = Arc::new(openrecord_platform::SystemPlatformCapabilities);
    #[cfg(windows)]
    {
        CapabilityService::new(
            platform,
            Arc::new(openrecord_capture::windows::WindowsCaptureCapabilities),
            Arc::new(openrecord_nvenc::NvencDriverProbe),
        )
    }
    #[cfg(not(windows))]
    {
        #[cfg(target_os = "linux")]
        let (capture, encoder) = (
            Arc::new(openrecord_capture::linux::LinuxCaptureCapabilities),
            Arc::new(openrecord_nvenc::NvencDriverProbe),
        );
        #[cfg(target_os = "macos")]
        let (capture, encoder) = (
            Arc::new(openrecord_capture::macos::MacOsCaptureCapabilities),
            Arc::new(
                openrecord_application::ports::system_capabilities::FixedCapabilities::unknown(),
            ),
        );
        CapabilityService::new(platform, capture, encoder)
    }
}

fn init_tracing(recent: &openrecord_telemetry::RecentLog) {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,openrecord=debug"));
    let redactor = openrecord_telemetry::Redactor::from_environment();
    log_to(std::io::stdout, filter, redactor, recent.clone()).init();
}

/// The log of the app: what `filter` lets through, written to `out`
/// without the secrets and personal values `redactor` knows, its last lines
/// kept in `recent` as well.
fn log_to<W>(
    out: W,
    filter: EnvFilter,
    redactor: openrecord_telemetry::Redactor,
    recent: openrecord_telemetry::RecentLog,
) -> impl tracing::Subscriber + Send + Sync
where
    W: for<'a> tracing_subscriber::fmt::MakeWriter<'a> + Send + Sync + 'static,
{
    use openrecord_telemetry::RedactedLog;
    use tracing_subscriber::fmt::layer;
    use tracing_subscriber::layer::{Layer as _, SubscriberExt as _};

    // Under every line of every crate: keys, tokens, URL paths, the
    // user's folder and name are taken out.
    let kept = RedactedLog::new(recent.clone(), redactor.clone());
    tracing_subscriber::registry()
        .with(without_stream_secrets(without_drawn_text(filter)))
        .with(layer().with_writer(RedactedLog::new(out, redactor)))
        .with(
            layer()
                .with_ansi(false)
                .with_writer(kept)
                .with_filter(tracing_subscriber::filter::LevelFilter::INFO),
        )
        .with(recent)
}

/// `filter` without the warnings of `usvg`, which lays out the text
/// sources, the chat and the alerts: it warns of every character no
/// installed font has with the character itself, so the user's text would
/// be spelled out in the log (ADR-0139).
fn without_drawn_text(filter: EnvFilter) -> EnvFilter {
    match "usvg=error".parse() {
        Ok(directive) => filter.add_directive(directive),
        Err(_) => filter,
    }
}

/// `filter` without what the SRT and WebRTC crates say (ADR-0312): the
/// first prints handshakes, with their stream ID, and the others the
/// addresses of both ends. The streaming adapters log what matters. Nor
/// what the HTTPS client says of its requests: `ureq_proto` prints the
/// bytes of their heads, access token included, sixteen a line, which the
/// log's redaction cannot put together again, and `ureq` prints addresses.
fn without_stream_secrets(filter: EnvFilter) -> EnvFilter {
    [
        "srt_protocol=off",
        "str0m=off",
        "is=off",
        "dimpl=off",
        "ureq=warn",
        "ureq_proto=off",
    ]
    .iter()
    .filter_map(|directive| directive.parse().ok())
    .fold(filter, EnvFilter::add_directive)
}

/// Replace the in-memory destination and credential ports of `services`
/// with `destinations.json` in the per-user config directory and the
/// operating system's credential store (ADR-0014). The directory is
/// `%LOCALAPPDATA%\OpenRecord` on Windows, `~/Library/Application
/// Support/OpenRecord` on macOS and `$XDG_CONFIG_HOME/openrecord` (or
/// `~/.config/openrecord`) on Linux, unless `OPENRECORD_CONFIG_DIR` is set.
///
/// The two ports are replaced together or not at all: keys are never
/// written to the operating system for a list that is not saved, and a
/// saved list never refers to keys kept only in memory. When the list
/// cannot be used, a warning is logged and this session keeps both in
/// memory. Nothing is read from or written to the credential store here.
/// Returns whether the list is the saved one.
///
/// First of all, before any store opens a file there, the import or
/// reset scheduled in Settings > Advanced is applied to the directory,
/// and the Settings backup section is handed its archive (ADR-0159).
fn with_persistent_destinations(services: UiServices) -> (UiServices, bool) {
    let mut services = settings_backup::applied(services);
    // The debug-only Production demo switch seeds sample channels through
    // the wired repository; it must never write into the user's list.
    if cfg!(debug_assertions) && debug_variable_set("OPENRECORD_UI_DEMO") {
        warn!("OPENRECORD_UI_DEMO is set: destinations are kept in memory for this session");
        return (services, false);
    }
    let Some(dir) = openrecord_storage::config_dir() else {
        warn!("no per-user config directory: destinations and stream keys are kept in memory for this session");
        return (services, false);
    };
    match destinations_in(&mut services, &dir) {
        Ok(repository) => {
            let credentials = OsCredentialStore::new(repository.profile_id());
            let services = UiServices {
                destinations: Arc::new(repository),
                credentials: Arc::new(credentials),
                persistence: Persistence::Saved,
                ..services
            };
            // Sign-in keeps its tokens beside the stream keys (ADR-0253).
            (accounts::with_accounts(services, &dir), true)
        }
        Err(error) => {
            warn!(%error, "destinations and stream keys are kept in memory for this session");
            (services, false)
        }
    }
}

/// The destination list kept in `dir`. One that cannot be read is moved
/// aside, which `services` tell the user, and the list starts empty.
fn destinations_in(
    services: &mut UiServices,
    dir: &Path,
) -> Result<JsonDestinationRepository, DestinationFileError> {
    let opened =
        JsonDestinationRepository::open(dir.join(DESTINATIONS_FILE)).inspect_err(|error| {
            let newer = matches!(error, DestinationFileError::NewerSchema { .. });
            notices::tell_not_kept(services, newer);
        });
    opened.map(|opened| {
        if let Some(aside) = &opened.set_aside {
            error!(
                moved_to = %file_name(aside),
                "the destination list was unreadable and was moved aside; starting with an empty list"
            );
            notices::tell_set_aside(services, SavedFile::Channels);
        }
        info!("destination list opened");
        opened.repository
    })
}

/// Whether the environment variable `name` is set to a non-empty value. An
/// empty value counts as unset: some shells (PowerShell 7) keep a variable
/// assigned an empty string instead of removing it.
fn debug_variable_set(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|value| !value.is_empty())
}

/// Debug-only variables that drive the UI for captures and layout checks
/// (`OPENRECORD_UI_THEME` changes the appearance through the Display
/// settings, which would then be saved).
const DEBUG_UI_VARIABLES: [&str; 4] = [
    "OPENRECORD_UI_DEMO",
    "OPENRECORD_UI_START",
    "OPENRECORD_UI_THEME",
    "OPENRECORD_UI_FOCUS",
];

/// `services` with what earlier runs left: the preferences, the scenes and
/// the layout, and whether browser sources are on, each as a start in
/// `mode` may open it (ADR-0265, ADR-0313).
fn with_what_was_kept(services: UiServices, mode: StartupMode) -> UiServices {
    let services = with_persistent_preferences(services);
    browser_pages::at_launch(lifecycle::with_saved_state(services, mode), mode)
}

/// Replace the in-memory preferences of `services` with `preferences.json`
/// in the per-user config directory (see [`with_persistent_destinations`]
/// for the directory). When the file cannot be used, a warning is logged
/// and this session keeps the preferences in memory; a newer or
/// unreadable file is never overwritten.
fn with_persistent_preferences(services: UiServices) -> UiServices {
    if cfg!(debug_assertions)
        && DEBUG_UI_VARIABLES
            .iter()
            .any(|name| debug_variable_set(name))
    {
        warn!("a debug UI variable is set: preferences are kept in memory for this session");
        return services;
    }
    let Some(dir) = openrecord_storage::config_dir() else {
        warn!("no per-user config directory: preferences are kept in memory for this session");
        return services;
    };
    with_preferences_in(services, &dir)
}

/// [`with_persistent_preferences`] with the `preferences.json` of `dir`.
/// An unreadable one is moved aside, which the user is told.
fn with_preferences_in(mut services: UiServices, dir: &Path) -> UiServices {
    match JsonPreferencesStore::open(dir.join(PREFERENCES_FILE)) {
        Ok(opened) => {
            if let Some(aside) = &opened.set_aside {
                error!(
                    moved_to = %file_name(aside),
                    "the preferences file was unreadable and was moved aside; using the defaults"
                );
                notices::tell_set_aside(&mut services, SavedFile::Settings);
            }
            info!("preferences opened");
            UiServices {
                preferences: Arc::new(opened.store),
                preferences_persistence: Persistence::Saved,
                ..services
            }
        }
        Err(error) => {
            warn!(%error, "preferences are kept in memory for this session");
            let newer = matches!(error, PreferencesFileError::NewerSchema { .. });
            notices::tell_not_kept(&mut services, newer);
            services
        }
    }
}

/// Replace the in-memory workspace layout of `services` with
/// `workspace.json` in the per-user config directory (ADR-0041), the
/// directory of [`with_persistent_destinations`]. The file is read here,
/// once, so the Production tab never reads the disk on the UI thread. A
/// corrupt file or one of another format version is not read: the layout
/// starts from the defaults and the file is kept until the user changes
/// the layout. Debug UI variables keep the layout in memory, as they keep
/// the preferences.
fn with_persistent_workspace(services: UiServices) -> UiServices {
    if cfg!(debug_assertions)
        && DEBUG_UI_VARIABLES
            .iter()
            .any(|name| debug_variable_set(name))
    {
        warn!(
            "a debug UI variable is set: the workspace layout is kept in memory for this session"
        );
        return services;
    }
    let Some(dir) = openrecord_storage::config_dir() else {
        warn!(
            "no per-user config directory: the workspace layout is kept in memory for this session"
        );
        return services;
    };
    with_workspace_in(services, &dir)
}

/// [`with_persistent_workspace`] with the `workspace.json` of `dir`, which
/// also keeps where the panels' own windows were (ADR-0315).
fn with_workspace_in(services: UiServices, dir: &Path) -> UiServices {
    match JsonWorkspaceStore::open(dir.join(WORKSPACE_FILE)) {
        Ok(opened) => {
            if let Some(unread) = opened.unread {
                warn!(
                    file = WORKSPACE_FILE,
                    reason = %unread,
                    "the workspace layout was not read; using the default layout until it changes"
                );
            }
            info!("workspace layout opened");
            UiServices {
                workspace: Arc::new(opened.store),
                ..services
            }
        }
        Err(error) => {
            warn!(%error, "the workspace layout is kept in memory for this session");
            services
        }
    }
}

/// Import and export of scene files, finding the displays, windows and
/// cameras that those of other programs name (ADR-0425).
fn scene_files() -> JsonSceneFiles {
    #[cfg(windows)]
    let files = JsonSceneFiles::with_devices(Arc::new(
        openrecord_capture::windows::WindowsOtherProgramDevices,
    ));
    #[cfg(not(windows))]
    let files = JsonSceneFiles::new();
    files
}

/// Wire import and export of scene files, and replace the in-memory scene
/// collection of `services` with the user's scene collections, one file
/// each in `scene-collections` of the per-user config directory
/// (ADR-0129), the directory of [`with_persistent_destinations`]. See
/// [`with_scene_library`].
fn with_persistent_scenes(mut services: UiServices) -> UiServices {
    // Files the user picks: they work whatever the collection's storage.
    services.scenes.files = Arc::new(scene_files());
    // The debug-only demo seeds sample scenes; they must never be saved
    // over the user's collection.
    if cfg!(debug_assertions) && debug_variable_set("OPENRECORD_UI_DEMO") {
        warn!("OPENRECORD_UI_DEMO is set: scenes are kept in memory for this session");
        return services;
    }
    let Some(dir) = openrecord_storage::config_dir() else {
        warn!("no per-user config directory: scenes are kept in memory for this session");
        return services;
    };
    with_scene_library(services, &dir)
}

/// The scene collections of the library in `SCENE_COLLECTIONS_DIR` of
/// `dir`, the open one edited by the one scene service of the run, which
/// the preview, the program and the collection menu share (ADR-0129). A
/// `scenes.json` in `dir` left by an older version (ADR-0026) is copied
/// in once, when the library holds no collection, and left as it was.
///
/// When the library cannot be opened (it is open in this process
/// already, or cannot be listed) a warning is logged and this session
/// keeps its scenes in memory. Collections that cannot be read (corrupt,
/// newer, too large) are listed and left untouched; when none can be
/// read an empty one is made. Logs carry keys and counts, never the
/// collections' names, image paths or window titles.
fn with_scene_library(mut services: UiServices, dir: &Path) -> UiServices {
    let library = match JsonSceneLibrary::open(dir.join(SCENE_COLLECTIONS_DIR)) {
        Ok(library) => library,
        Err(error) => {
            warn!(%error, "scenes are kept in memory for this session");
            return services;
        }
    };
    match library.adopt(&dir.join(SCENES_FILE)) {
        Ok(Some(key)) => info!(
            key = key.as_str(),
            "the scene collection of scenes.json was copied into the library; scenes.json is left as it was"
        ),
        Ok(None) => {}
        Err(error) => {
            warn!(
                %error,
                "scenes.json could not be read and was left as it was; it is not in the library"
            );
            notices::tell_scenes_unread(&mut services);
        }
    }
    let open_last = library.read_current().ok().flatten();
    let opened = match SceneCollections::open(Arc::new(library)) {
        Ok(opened) => opened,
        Err(error) => {
            warn!(%error, "scenes are kept in memory for this session");
            return services;
        }
    };
    for key in &opened.unreadable {
        error!(
            key = key.as_str(),
            "a scene collection cannot be read; it is listed and left untouched"
        );
    }
    if open_last.is_some_and(|key| opened.unreadable.contains(&key)) {
        notices::tell_scenes_unread(&mut services);
    }
    if opened.created {
        info!("no scene collection could be opened: an empty one was made");
    }
    let collections = Arc::new(opened.collections);
    let service = collections.service();
    info!(
        key = collections.open_key().as_str(),
        scenes = service.snapshot().scenes().len(),
        sources = service.snapshot().sources().len(),
        revision = service.revision(),
        "scene collection"
    );
    let files = Arc::clone(&services.scenes.files);
    services.scenes = SceneServices::from_collections(collections, files, ScenePersistence::Saved);
    services
}

/// Draw the active scene of the wired collection for the preview stage
/// (ADR-0028), text sources included (ADR-0139), and share one studio
/// with the studio row and its Program view ([`with_studio`]). The
/// previews run only while they are on screen, and open their captures
/// through one [`SharedCapturePort`], so a source both show is captured
/// once (ADR-0194). Their renders are timed on the capture's clock and
/// summarised in the debug log (ADR-0030). Call it once the scene service
/// is final: the studio is over it. The projectors draw through the same
/// captures, once one is opened ([`projectors`]).
///
/// `clock` is the audio engine's: while nothing is recorded or streamed,
/// the sound of the videos these views show is heard (ADR-0333).
fn previews_on(mut services: UiServices, clock: &Arc<dyn MediaClock>) -> UiServices {
    let clock = Arc::clone(clock);
    let (capture, capture_unavailable) = display_capture(&clock);
    services = with_display_pictures(services, &clock);
    services = with_content_protection(services);
    // Reconnect in the source tree and the inspector opens the source
    // again in both previews and the program canvases (ADR-0197).
    let reconnects = Arc::new(SourceReconnects::new());
    let media = preview_media::PreviewMedia::new(&clock, Arc::clone(&reconnects))
        .with_widgets(widgets::Widgets::of(&services));
    services.source_reconnects = Some(reconnects);
    let capture =
        capture.map(|port| Arc::new(SharedCapturePort::new(port)) as Arc<dyn VideoCapturePort>);
    // What is recorded on the previews' device reads their captures (ADR-0475).
    #[cfg(windows)]
    if let Some(port) = &capture {
        recording::share_with_previews(Arc::clone(port), preview::CARD);
    }
    let ports = move |renderer| PreviewPorts {
        capture: capture.clone(),
        capture_unavailable: capture_unavailable.clone(),
        images: Arc::new(ImageFileLoader::new()),
        renderer,
    };
    // Capture to preview, for the Stats panel (ADR-0267).
    let preview = Arc::new(
        program_preview(
            Arc::clone(&services.scenes.service),
            ports(preview::renderer(Arc::clone(&clock))),
            &media,
        )
        .with_rates(preview_rates(&services, StudioCanvas::Pc))
        .with_sound_clock(Arc::clone(&clock))
        .with_render_metrics(Arc::clone(stats::media_metrics()) as _, Arc::clone(&clock)),
    );
    services.capture_targets = Arc::clone(&preview) as _;
    services.preview = preview;
    let program = ports(preview::renderer(Arc::clone(&clock)));
    let services = with_studio(services, program, Arc::clone(&clock), &media);
    // A renderer of its own: nothing is made on the GPU before it draws.
    let mobile = ports(preview::renderer(Arc::clone(&clock)));
    let services = studio_wiring::with_mobile_program(services, mobile, Arc::clone(&clock), &media);
    let prepared = ports(preview::renderer(Arc::clone(&clock)));
    let services =
        studio_wiring::with_mobile_preview(services, prepared, Arc::clone(&clock), &media);
    // The projector menus open windows on the user's click (ADR-0334).
    projectors::with_projectors(services, clock, Box::new(ports), media)
}

/// [`previews_on`] a clock of its own, for the tests without sound.
#[cfg(test)]
fn with_program_preview(services: UiServices) -> UiServices {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    previews_on(services, &clock)
}

/// One studio over the scene service of `services` (TASK.md 5.7a,
/// ADR-0194), shared with the studio row: the Program view draws the PC
/// canvas's Program through `ports`, timed on `clock`, its fades and
/// wipes mixed on the CPU (ADR-0195), and the stinger read for the PC
/// canvas played over its Program changes (ADR-0141).
fn with_studio(
    services: UiServices,
    ports: PreviewPorts,
    clock: Arc<dyn MediaClock>,
    media: &preview_media::PreviewMedia,
) -> UiServices {
    let scenes = Arc::clone(&services.scenes.service);
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    let program = Arc::new(
        program_preview(scenes, ports, media)
            .with_rates(preview_rates(&services, StudioCanvas::Pc))
            .with_program(Arc::clone(&studio), StudioCanvas::Pc, Arc::clone(&clock))
            .with_sound_clock(Arc::clone(&clock))
            .with_transitions(preview::transitions(clock)),
    );
    let stingers = Arc::new(StudioStingers::new(
        Arc::clone(&studio),
        Arc::new(FolderStingerLoader::new(Arc::new(
            ImageSequenceLoader::new(),
        ))),
    ));
    let view = Arc::clone(&program);
    // Called under the stingers' lock: it only hands the stinger over.
    stingers.connect(Arc::new(move |canvas, stinger| {
        if canvas == StudioCanvas::Pc {
            view.set_stinger(stinger);
        }
    }));
    services.with_studio(studio, program, stingers)
}

/// Where the displays sit and a still picture of each, for the region
/// picker of a display source (ADR-0196): on Windows through
/// Windows.Graphics.Capture, or DXGI Desktop Duplication where the system
/// lacks it (ADR-0140), stamped on `clock`. Nothing is listed or
/// captured until the picker asks. Elsewhere the picker says why it
/// cannot place the displays.
#[cfg(windows)]
fn with_display_pictures(services: UiServices, clock: &Arc<dyn MediaClock>) -> UiServices {
    use openrecord_application::services::display_pictures::CaptureDisplayPictures;
    use openrecord_capture::windows::duplication::DxgiDuplicationPort;
    use openrecord_capture::windows::WindowsCapturePort;
    let pictures = if WindowsCapturePort::is_supported() {
        let port = Arc::new(WindowsCapturePort::new(Arc::clone(clock)));
        CaptureDisplayPictures::new(Arc::clone(&port) as _, port)
    } else {
        let port = Arc::new(DxgiDuplicationPort::new(Arc::clone(clock)));
        CaptureDisplayPictures::new(Arc::clone(&port) as _, port)
    };
    UiServices {
        display_pictures: Arc::new(pictures),
        ..services
    }
}

/// The same through the capture of this system.
#[cfg(not(windows))]
fn with_display_pictures(services: UiServices, clock: &Arc<dyn MediaClock>) -> UiServices {
    use openrecord_application::services::display_pictures::CaptureDisplayPictures;
    let pictures = CaptureDisplayPictures::new(
        Arc::from(display_capture::port(clock)),
        display_capture::regions(clock),
    );
    UiServices {
        display_pictures: Arc::new(pictures),
        ..services
    }
}

/// How the system shows a window to capture, so the source tree and the
/// inspector say when a window hides itself from capture (ADR-0132,
/// ADR-0197): the window's display affinity on Windows, read about once
/// a second per window source shown. Elsewhere windows do not say it,
/// and every window is said visible.
#[cfg(windows)]
fn with_content_protection(services: UiServices) -> UiServices {
    UiServices {
        content_protection: Arc::new(openrecord_capture::windows::WindowsContentProtection::new()),
        ..services
    }
}

/// Neither X11, the portal nor ScreenCaptureKit tells it.
#[cfg(not(windows))]
fn with_content_protection(services: UiServices) -> UiServices {
    services
}

/// The cameras and capture cards the source menu lists, with their modes
/// (ADR-0164), read from the devices' attributes, no stream started.
fn with_video_devices(services: UiServices) -> UiServices {
    UiServices {
        video_devices: preview_media::devices::video_device_catalog(),
        ..services
    }
}

/// How often a preview of `canvas` draws: as often as the canvas of
/// Settings > Video it shows is recorded (ADR-0372).
fn preview_rates(services: &UiServices, canvas: StudioCanvas) -> RateSource {
    preview::rate::rates_of(
        Arc::clone(&services.preferences),
        PreviewedCanvas::Studio(canvas),
        Arc::clone(preview::rate::program_encoding()),
    )
}

/// The preview of the active scene of `scenes`, drawn through `ports`,
/// each layer passed through its filter chain on the CPU first
/// (ADR-0127), and its sources drawn with the inputs every canvas of the
/// app has, those of `media` (ADR-0332).
fn program_preview(
    scenes: Arc<SceneService>,
    ports: PreviewPorts,
    media: &preview_media::PreviewMedia,
) -> ProgramPreviewService {
    media.apply(
        ProgramPreviewService::new(scenes, ports, PreviewConfig::DEFAULT)
            .with_filters(preview::filters())
            .with_gpu_frames()
            .with_kept_rows(openrecord_ui::preview_rows::keeper()),
    )
}

/// Display and window capture through Windows.Graphics.Capture, or DXGI
/// Desktop Duplication (displays only, the pointer drawn in) where this
/// Windows build lacks WGC (ADR-0140); stamped on `clock`. WGC's frames
/// stay on the previews' device (ADR-0355), the other's are on the CPU.
#[cfg(windows)]
fn display_capture(clock: &Arc<dyn MediaClock>) -> (Option<Arc<dyn VideoCapturePort>>, String) {
    use openrecord_capture::windows::{duplication, WindowsCapturePort};
    let clock = Arc::clone(clock);
    let port: Arc<dyn VideoCapturePort> = if WindowsCapturePort::is_supported() {
        Arc::new(WindowsCapturePort::on_shared_device(clock, preview::CARD))
    } else {
        duplication::display_capture_port(clock)
    };
    (Some(port), String::new())
}

/// The display and window capture of this system (ADR-0382).
#[cfg(not(windows))]
fn display_capture(clock: &Arc<dyn MediaClock>) -> (Option<Arc<dyn VideoCapturePort>>, String) {
    (Some(Arc::from(display_capture::port(clock))), String::new())
}

/// Save the scene collection once more after the window closed: the UI
/// saves shortly after each change, and this catches the last ones. It is
/// skipped when the operating system ends the process instead.
/// The last component of `path`, for a log line: logs never carry a
/// directory, which holds the user's name.
fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_default(|name| name.to_string_lossy().into_owned())
}

fn flush_scenes_on_exit(service: &SceneService) {
    if service.save_state() == SaveState::Saved {
        info!(
            revision = service.revision(),
            "scene collection already saved"
        );
        return;
    }
    match service.flush() {
        Ok(()) => info!(revision = service.revision(), "scene collection saved"),
        Err(error) => error!(%error, "the latest scene changes could not be saved"),
    }
}

/// Take no more readings of the adaptive policy. The one in progress can
/// wait on an output stuck in its start or stop, so the exit of `run`
/// joins the thread last, within its budget.
fn end_adaptive(run: &lifecycle::Run, adaptive: Option<AdaptiveLoop>) {
    if let Some(mut adaptive) = adaptive {
        adaptive.ask_stop();
        run.end_at_exit("adaptive policy", adaptive);
    }
}

/// Keep the last moments of `program` ready for a clip while the user's
/// switch asks for it (ADR-0364), or a game `shelf` sees is open and the
/// user has clips start with games (ADR-0389), until the exit of `run` stops their
/// capture with the outputs. Not on a safe start, which captures nothing
/// by itself. Returned is what keeps them without the window (ADR-0391).
fn keep_clips(
    services: &mut UiServices,
    program: &recording::Program,
    canvases: Option<&recording::canvases::Canvases>,
    shelf: &clip_shelf::ClipShelf,
    run: &lifecycle::Run,
) -> Option<openrecord_ui::BackgroundServices> {
    let background = background::services();
    if run.mode().is_safe() {
        return background;
    }
    let keeper = ClipKeeper::start(
        Arc::clone(&program.outputs),
        canvases.map(|canvases| ClipsBeside {
            canvases: canvases.outputs(),
            hook: Some(instant_delay::clips_hook(&services.preferences)),
        }),
        Arc::clone(&services.preferences),
        shelf.games(),
        run.open(),
        recording::REPLAY_SETTINGS_POLL,
    );
    services.media.clips = Some(Arc::new(keeper.status()));
    run.stop_at_exit("clips", keeper);
    background
}

/// Follow the replay settings and the routing conditions no more. The
/// first can wait on a settings file being written, the second on an
/// audio device that does not answer as it opens, so the exit of `run`
/// joins their threads last, within its budget: neither keeps the
/// recording from being finished.
fn end_followers(
    run: &lifecycle::Run,
    replay_settings: recording::ReplaySettingsWatch,
    conditions: recording::ConditionWatch,
) {
    conditions.ask_stop();
    run.end_at_exit("replay settings", replay_settings);
    run.end_at_exit("routing conditions", conditions);
}

/// `services` with the saved audio routing on a normal start beside a
/// `saved` destination list, and that routing. While it stays closed, the
/// destinations removed from a saved list are noted.
fn with_saved_routing(
    services: UiServices,
    mode: StartupMode,
    saved: bool,
) -> (UiServices, Option<Arc<AudioRoutingService>>) {
    let (services, routing) = if lifecycle::opens_saved_routing(mode, saved) {
        with_audio_routing(services)
    } else {
        (services, None)
    };
    if saved && routing.is_none() {
        return (noting_removed_destinations(services), None);
    }
    (services, routing)
}

/// Open `audio-routing.json` next to the destination list (ADR-0021) and
/// put the routing-aware decorator around the destination port, so that
/// removing a destination also removes its audio mix. Mixes of
/// destinations that are no longer in the list are dropped now (the file
/// is written only if one is). Only called when the destination list is
/// the saved one: checked against a list kept in memory, every saved mix
/// would look orphaned.
///
/// Returns the routing too, which [`start_audio`] gives the engine. When
/// the file cannot be used, a warning is logged, the destination port is
/// left as it was and no routing is returned.
fn with_audio_routing(mut services: UiServices) -> (UiServices, Option<Arc<AudioRoutingService>>) {
    let Some(dir) = openrecord_storage::config_dir() else {
        return (services, None);
    };
    let Some(routing) = open_audio_routing(&dir.join(AUDIO_ROUTING_FILE), &mut services) else {
        return (services, None);
    };
    let destinations =
        RoutingAwareDestinations::new(Arc::clone(&services.destinations), Arc::clone(&routing));
    let removed = FileRemovedDestinations::new(dir.join(REMOVED_DESTINATIONS_FILE));
    match destinations.reconcile_noted(&removed) {
        Ok(0) => {}
        Ok(removed) => info!(removed, "dropped the audio mixes of deleted destinations"),
        Err(error) => warn!(%error, "could not drop the audio mixes of deleted destinations"),
    }
    (
        UiServices {
            destinations: Arc::new(destinations),
            ..services
        },
        Some(routing),
    )
}

/// `services`, whose saved audio routing is closed in this session (a safe
/// start, or a file that cannot be used), noting each destination removed:
/// its identifier can go to the next channel added, and the next start
/// that opens the routing then drops the old mix instead of giving it to
/// that channel.
fn noting_removed_destinations(services: UiServices) -> UiServices {
    let Some(dir) = openrecord_storage::config_dir() else {
        return services;
    };
    let removed = FileRemovedDestinations::new(dir.join(REMOVED_DESTINATIONS_FILE));
    UiServices {
        destinations: Arc::new(RoutingAwareDestinations::noting(
            Arc::clone(&services.destinations),
            Arc::new(removed),
        )),
        ..services
    }
}

#[cfg(test)]
mod french_tests;
#[cfg(test)]
#[path = "main_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "transports_tests.rs"]
mod transports_tests;
#[cfg(test)]
#[path = "upload_tests.rs"]
mod upload_tests;
// The clips are read by Media Foundation.
#[cfg(all(test, windows))]
mod video_sound_tests;
mod viewer_counts;
