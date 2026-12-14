//! Open Record desktop application entry point and composition root.
//!
//! Responsibilities:
//!
//! - Initialize telemetry (tracing subscribers, structured logs).
//! - Wire the persistent destination list and the operating system's
//!   credential store (ADR-0014), the preferences file and the workspace
//!   layout file (ADR-0041).
//! - Wire the persistent audio routing and keep its destination mixes in
//!   step with the destination list (ADR-0021). The audio engine itself
//!   is not started yet.
//! - Wire the persistent scene collection and the import and export of
//!   scene files (ADR-0026), and save the collection once more when the
//!   window closes.
//! - Draw the active scene for the preview stage, with display capture on
//!   Windows, still images, and the Direct3D 11 preview renderer on
//!   Windows or the CPU one (ADR-0028, ADR-0030).
//! - Wire the Record control (ADR-0027): on Windows the primary display,
//!   NVENC H.264 or the software AV1 encoder, into the folder chosen in
//!   Settings or the user's Videos folder; elsewhere the control says
//!   recording is not available yet. A recording still running when the
//!   window closes is stopped.
//! - Wire the Go Live control (ADR-0072): the same capture and encoder,
//!   shared with a recording that runs at the same time, fanned out by the
//!   stream service over the RTMP and RTMPS adapter (ADR-0023) to every
//!   enabled destination. Video only. A stream still running when the
//!   window closes is ended. The stream service's status per destination
//!   feeds the Channels panel and the transport bar, and a failed
//!   destination can be retried alone.
//! - Check the recordings folder for interrupted recordings at startup,
//!   on a thread of its own, and wire the recovery report that repairs
//!   them to copies (ADR-0025). The file being recorded is never touched.
//! - Wire the operating system's resource counters (ADR-0015).
//! - Wire the platform's exposure tracker, which tells the views whether a
//!   part of the window can be seen (ADR-0034).
//! - Wire the platform's virtual camera backend (ADR-0016) and the
//!   install and removal of its component (ADR-0033). Started as that
//!   elevated step (`--vcam-install`, `--vcam-uninstall`), the process
//!   does only the step and exits, before anything else runs.
//! - Run the GPUI shell exposed by [`openrecord_ui`].
//!
//! The remaining adapter wiring (audio, plugins) lands in later ADRs.
//! See `docs/adr/0002-hexagonal-architecture.md`.

#![forbid(unsafe_code)]
// A release build on Windows is a windowed program: started from its
// shortcut it opens no console window next to the app (ADR-0035). Its log
// lines then go nowhere; a debug build keeps the console.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod preview;
mod recording;
mod recovery;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::capture::VideoCapturePort;
use openrecord_application::ports::updates::UpdateInstaller;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::destination_audio_sync::RoutingAwareDestinations;
use openrecord_application::services::live::LiveService;
use openrecord_application::services::program_preview::{
    PreviewConfig, PreviewPorts, ProgramPreviewService,
};
use openrecord_application::services::recorder::RecorderService;
use openrecord_application::services::scene::{SaveState, SceneService};
use openrecord_application::services::streaming::{StreamingConfig, StreamingService};
use openrecord_application::services::updates::{checks_for_updates, UpdateCheck, UpdatePlatform};
use openrecord_capture::ImageFileLoader;
use openrecord_domain::version::Version;
use openrecord_media_core::{MediaClock, SystemMediaClock};
use openrecord_platform::{SystemExposureTracker, SystemResourceMonitor, SystemWindowBackdrop};
use openrecord_storage::paths::{DESTINATIONS_FILE, PREFERENCES_FILE, SCENES_FILE};
use openrecord_storage::workspace::{JsonWorkspaceStore, WORKSPACE_FILE};
use openrecord_storage::{
    JsonAudioPresetCodec, JsonAudioRoutingRepository, JsonDestinationRepository,
    JsonPreferencesStore, JsonSceneFiles, JsonSceneRepository, OsCredentialStore,
    AUDIO_ROUTING_FILE,
};
use openrecord_streaming::{RtmpConfig, RtmpTransport};
use openrecord_ui::{Persistence, ScenePersistence, UiServices, UpdateServices};
use openrecord_updates::{DownloadingInstaller, GithubReleases};
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

/// How long closing the window waits for a start or stop in flight.
const EXIT_WAIT: Duration = Duration::from_secs(60);

fn main() {
    // First, before logging or any window: the elevated install step of
    // the virtual camera relaunches this executable (ADR-0033).
    if let Some(code) = openrecord_virtual_camera::run_setup_step() {
        std::process::exit(code);
    }
    init_tracing();
    info!(
        version = env!("CARGO_PKG_VERSION"),
        "openrecord desktop starting"
    );
    // Adapters replace the remaining in-memory services as they are wired.
    let (services, persistent) = with_persistent_destinations(UiServices::in_memory());
    let services = if persistent {
        with_audio_routing(services)
    } else {
        services
    }
    .with_destination_service();
    let services = with_persistent_preferences(services);
    let services = with_persistent_workspace(services);
    let services = with_persistent_scenes(services);
    let mut services = with_program_preview(services);
    // The one recordings folder: the Record control writes to it, the
    // Recording page of Settings shows and changes it, and the startup
    // recovery scan reads the folder its `current()` names at startup.
    let recordings = recording::recordings_folder(Arc::clone(&services.preferences));
    // Nothing is probed until the Production tab first asks for the
    // status, on a background thread.
    let outputs = Arc::new(recovery::OutputsInUse::default());
    // One capture and one encoder for the Record and Go Live controls.
    let program = recording::program();
    let recorder = Arc::new(RecorderService::new(
        recovery::track(program.recording, &outputs),
        Arc::clone(&recordings) as _,
    ));
    services.recorder = Arc::clone(&recorder) as _;
    services.recovery = recovery::start(recordings.current().as_deref(), outputs);
    services.recordings_folder = recordings as _;
    services.resources = Arc::new(SystemResourceMonitor::new());
    services.window_backdrop = Arc::new(SystemWindowBackdrop::new());
    // Its thread and hooks start with the first watched region.
    services.exposure = Arc::new(SystemExposureTracker::new());
    services.virtual_camera = openrecord_virtual_camera::platform_virtual_camera();
    services.updates = update_services();
    services.camera_setup = openrecord_virtual_camera::platform_camera_setup();
    // The Go Live control (ADR-0072): the enabled destinations of the
    // destination service, over the program the recorder shares.
    let streaming = Arc::new(StreamingService::new(
        Arc::new(RtmpTransport::new(RtmpConfig::default())),
        StreamingConfig::default(),
    ));
    // Its status per destination feeds the Channels panel and the
    // transport bar.
    services.stream_status = Arc::clone(&streaming) as _;
    let live = Arc::new(LiveService::new(
        program.outputs,
        streaming,
        Arc::clone(&services.destination_service),
    ));
    services.live = Arc::clone(&live) as _;
    let saved_scenes = (services.scenes.persistence == ScenePersistence::Saved)
        .then(|| Arc::clone(&services.scenes.service));
    openrecord_ui::run(services);
    // Skipped when the operating system ends the process instead. The
    // stream ends first: it takes at most its drain time.
    recording::stop_live_on_exit(live.as_ref(), EXIT_WAIT);
    recording::stop_on_exit(recorder.as_ref(), EXIT_WAIT);
    if let Some(scenes) = saved_scenes {
        flush_scenes_on_exit(&scenes);
    }
    info!("openrecord desktop exiting");
}

/// The update check and installer (ADR-0036). A development build and
/// the `0.0.0` placeholder version never look for updates. On Windows x64
/// the release's setup program is downloaded into the temporary folder and
/// started; elsewhere the release page opens.
fn update_services() -> UpdateServices {
    let version = env!("CARGO_PKG_VERSION");
    let current = match version.parse::<Version>() {
        Ok(current) => current,
        Err(error) => {
            warn!(%error, "the program's version is not SemVer: no update check");
            return UpdateServices::none(version);
        }
    };
    if !checks_for_updates(&current, cfg!(debug_assertions)) {
        return UpdateServices::none(version);
    }
    let windows_x64 = cfg!(all(target_os = "windows", target_arch = "x86_64"));
    let platform = if windows_x64 {
        UpdatePlatform::WindowsX64
    } else {
        UpdatePlatform::DownloadPage
    };
    let installer = windows_x64.then(|| {
        Arc::new(DownloadingInstaller::windows_setup(
            std::env::temp_dir().join("OpenRecord-update"),
        )) as Arc<dyn UpdateInstaller>
    });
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

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,openrecord=debug"));
    tracing_subscriber::fmt().with_env_filter(filter).init();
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
fn with_persistent_destinations(services: UiServices) -> (UiServices, bool) {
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
    match JsonDestinationRepository::open(dir.join(DESTINATIONS_FILE)) {
        Ok(opened) => {
            if let Some(aside) = &opened.set_aside {
                warn!(
                    moved_to = %file_name(aside),
                    "the destination list was unreadable and was moved aside; starting with an empty list"
                );
            }
            let repository = opened.repository;
            info!("destination list opened");
            let credentials = OsCredentialStore::new(repository.profile_id());
            let services = UiServices {
                destinations: Arc::new(repository),
                credentials: Arc::new(credentials),
                persistence: Persistence::Saved,
                ..services
            };
            (services, true)
        }
        Err(error) => {
            warn!(%error, "destinations and stream keys are kept in memory for this session");
            (services, false)
        }
    }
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
    match JsonPreferencesStore::open(dir.join(PREFERENCES_FILE)) {
        Ok(opened) => {
            if let Some(aside) = &opened.set_aside {
                warn!(
                    moved_to = %file_name(aside),
                    "the preferences file was unreadable and was moved aside; using the defaults"
                );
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

/// Wire import and export of scene files, and replace the in-memory scene
/// collection of `services` with `scenes.json` in the per-user config
/// directory (ADR-0026), the directory of
/// [`with_persistent_destinations`].
///
/// When the file cannot be used (a newer version, a file larger than this
/// build reads, a corrupt file that cannot be moved aside, no config
/// directory) a warning is logged and this session keeps its scenes in
/// memory; the file is left as it was. Logs carry the config file's path,
/// identifiers and counts, never the collection's names, image paths or
/// window titles.
fn with_persistent_scenes(mut services: UiServices) -> UiServices {
    // Files the user picks: they work whatever the collection's storage.
    services.scenes.files = Arc::new(JsonSceneFiles::new());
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
    let path = dir.join(SCENES_FILE);
    let opened = match JsonSceneRepository::open(&path) {
        Ok(opened) => opened,
        Err(error) => {
            warn!(%error, "scenes are kept in memory for this session");
            return services;
        }
    };
    if let Some(aside) = &opened.set_aside {
        warn!(
            moved_to = %file_name(aside),
            "the scene collection was unreadable and was moved aside; starting with an empty collection"
        );
    }
    if let Some(version) = opened.migrated_from {
        info!(
            from_version = version,
            "the scene collection was migrated; its original is kept next to it on the first save"
        );
    }
    match SceneService::new(Arc::new(opened.repository)) {
        Ok(service) => {
            info!(
                scenes = service.snapshot().scenes().len(),
                sources = service.snapshot().sources().len(),
                revision = service.revision(),
                "scene collection"
            );
            services.scenes.service = Arc::new(service);
            services.scenes.persistence = ScenePersistence::Saved;
        }
        Err(error) => {
            warn!(%error, "scenes are kept in memory for this session");
        }
    }
    services
}

/// Draw the active scene of the wired collection for the preview stage
/// (ADR-0028). The preview runs only while the stage is on screen. Its
/// renders are timed on the capture's clock and summarised in the debug
/// log (ADR-0030).
fn with_program_preview(mut services: UiServices) -> UiServices {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let (capture, capture_unavailable) = display_capture(&clock);
    let renderer = preview::renderer(clock);
    let preview = Arc::new(ProgramPreviewService::new(
        Arc::clone(&services.scenes.service),
        PreviewPorts {
            capture,
            capture_unavailable,
            images: Arc::new(ImageFileLoader::new()),
            renderer,
        },
        PreviewConfig::DEFAULT,
    ));
    services.capture_targets = Arc::clone(&preview) as _;
    services.preview = preview;
    services
}

/// Display capture through Windows.Graphics.Capture, frames on the CPU,
/// stamped on `clock`.
#[cfg(windows)]
fn display_capture(clock: &Arc<dyn MediaClock>) -> (Option<Arc<dyn VideoCapturePort>>, String) {
    let port = openrecord_capture::windows::WindowsCapturePort::new(Arc::clone(clock));
    (Some(Arc::new(port)), String::new())
}

/// Display capture is wired on Windows only so far.
#[cfg(not(windows))]
fn display_capture(_clock: &Arc<dyn MediaClock>) -> (Option<Arc<dyn VideoCapturePort>>, String) {
    (
        None,
        "Display capture is not available on this system yet.".to_owned(),
    )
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
        Err(error) => warn!(%error, "the latest scene changes could not be saved"),
    }
}

/// Open `audio-routing.json` next to the destination list (ADR-0021) and
/// put the routing-aware decorator around the destination port, so that
/// removing a destination also removes its audio mix. Mixes of
/// destinations that are no longer in the list are dropped now (the file
/// is written only if one is). Only called when the destination list is
/// the saved one: checked against a list kept in memory, every saved mix
/// would look orphaned.
///
/// The routing is not sent to an audio engine yet: no engine runs in the
/// desktop application so far. When the file cannot be used, a warning is
/// logged and the destination port is left as it was.
fn with_audio_routing(services: UiServices) -> UiServices {
    let Some(dir) = openrecord_storage::config_dir() else {
        return services;
    };
    let opened = match JsonAudioRoutingRepository::open(dir.join(AUDIO_ROUTING_FILE)) {
        Ok(opened) => opened,
        Err(error) => {
            warn!(%error, "the audio routing is not loaded for this session");
            return services;
        }
    };
    if let Some(aside) = &opened.set_aside {
        warn!(
            moved_to = %file_name(aside),
            "the audio routing was unreadable and was moved aside; starting with the default routing"
        );
    }
    info!("audio routing opened");
    let routing = match AudioRoutingService::open(
        Arc::new(opened.repository),
        Arc::new(JsonAudioPresetCodec),
    ) {
        Ok(routing) => Arc::new(routing),
        Err(error) => {
            warn!(%error, "the audio routing is not loaded for this session");
            return services;
        }
    };
    let destinations = RoutingAwareDestinations::new(Arc::clone(&services.destinations), routing);
    match destinations.reconcile() {
        Ok(0) => {}
        Ok(removed) => info!(removed, "dropped the audio mixes of deleted destinations"),
        Err(error) => warn!(%error, "could not drop the audio mixes of deleted destinations"),
    }
    UiServices {
        destinations: Arc::new(destinations),
        ..services
    }
}
