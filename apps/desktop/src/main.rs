//! Open Record desktop application entry point and composition root.
//!
//! Responsibilities:
//!
//! - Initialize telemetry (tracing subscribers, structured logs).
//! - Wire the persistent destination list and the operating system's
//!   credential store (ADR-0014), and the preferences file.
//! - Wire the persistent scene collection and the import and export of
//!   scene files (ADR-0026), and save the collection once more when the
//!   window closes.
//! - Wire the operating system's resource counters (ADR-0015).
//! - Wire the platform's virtual camera backend (ADR-0016).
//! - Build the stream fan-out service over the RTMP and RTMPS adapter
//!   (ADR-0023). It stays idle: no UI control starts a stream yet.
//! - Run the GPUI shell exposed by [`openrecord_ui`].
//!
//! The remaining adapter wiring (media-core, capture, compositor, audio,
//! encoding, muxing, the stream controls and status, recovery, plugins)
//! lands in later ADRs.
//! See `docs/adr/0002-hexagonal-architecture.md`.

#![forbid(unsafe_code)]

use std::sync::Arc;

use openrecord_application::services::scene::{SaveState, SceneService};
use openrecord_application::services::streaming::{StreamingConfig, StreamingService};
use openrecord_platform::SystemResourceMonitor;
use openrecord_storage::paths::{DESTINATIONS_FILE, PREFERENCES_FILE, SCENES_FILE};
use openrecord_storage::{
    JsonDestinationRepository, JsonPreferencesStore, JsonSceneFiles, JsonSceneRepository,
    OsCredentialStore,
};
use openrecord_streaming::{RtmpConfig, RtmpTransport};
use openrecord_ui::{Persistence, ScenePersistence, UiServices};
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

fn main() {
    init_tracing();
    info!(
        version = env!("CARGO_PKG_VERSION"),
        "openrecord desktop starting"
    );
    // Adapters replace the remaining in-memory services as they are wired.
    let services = with_persistent_destinations(UiServices::in_memory());
    let services = with_persistent_preferences(services);
    let mut services = with_persistent_scenes(services);
    services.resources = Arc::new(SystemResourceMonitor::new());
    services.virtual_camera = openrecord_virtual_camera::platform_virtual_camera();
    // Kept for the whole session. Nothing starts a stream yet: no UI
    // control is wired to it (ADR-0023).
    let _streaming = Arc::new(StreamingService::new(
        Arc::new(RtmpTransport::new(RtmpConfig::default())),
        StreamingConfig::default(),
    ));
    let saved_scenes = (services.scenes.persistence == ScenePersistence::Saved)
        .then(|| Arc::clone(&services.scenes.service));
    openrecord_ui::run(services);
    if let Some(scenes) = saved_scenes {
        flush_scenes_on_exit(&scenes);
    }
    info!("openrecord desktop exiting");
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
fn with_persistent_destinations(services: UiServices) -> UiServices {
    // The debug-only Production demo switch seeds sample channels through
    // the wired repository; it must never write into the user's list.
    if cfg!(debug_assertions) && debug_variable_set("OPENRECORD_UI_DEMO") {
        warn!("OPENRECORD_UI_DEMO is set: destinations are kept in memory for this session");
        return services;
    }
    let Some(dir) = openrecord_storage::config_dir() else {
        warn!("no per-user config directory: destinations and stream keys are kept in memory for this session");
        return services;
    };
    match JsonDestinationRepository::open(dir.join(DESTINATIONS_FILE)) {
        Ok(opened) => {
            if let Some(aside) = &opened.set_aside {
                warn!(
                    moved_to = %aside.display(),
                    "the destination list was unreadable and was moved aside; starting with an empty list"
                );
            }
            let repository = opened.repository;
            info!(path = %repository.path().display(), "destination list");
            let credentials = OsCredentialStore::new(repository.profile_id());
            UiServices {
                destinations: Arc::new(repository),
                credentials: Arc::new(credentials),
                persistence: Persistence::Saved,
                ..services
            }
        }
        Err(error) => {
            warn!(%error, "destinations and stream keys are kept in memory for this session");
            services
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
                    moved_to = %aside.display(),
                    "the preferences file was unreadable and was moved aside; using the defaults"
                );
            }
            info!(path = %opened.store.path().display(), "preferences");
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
            warn!(path = %path.display(), %error, "scenes are kept in memory for this session");
            return services;
        }
    };
    if let Some(aside) = &opened.set_aside {
        warn!(
            moved_to = %aside.display(),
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
                path = %path.display(),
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

/// Save the scene collection once more after the window closed: the UI
/// saves shortly after each change, and this catches the last ones. It is
/// skipped when the operating system ends the process instead.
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
