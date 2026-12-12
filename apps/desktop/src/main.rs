//! Open Record desktop application entry point and composition root.
//!
//! Responsibilities:
//!
//! - Initialize telemetry (tracing subscribers, structured logs).
//! - Wire the persistent destination list and the operating system's
//!   credential store (ADR-0014).
//! - Wire the persistent audio routing and keep its destination mixes in
//!   step with the destination list (ADR-0021). The audio engine itself
//!   is not started yet.
//! - Wire the operating system's resource counters (ADR-0015).
//! - Run the GPUI shell exposed by [`openrecord_ui`].
//!
//! The remaining adapter wiring (media-core, capture, compositor, audio,
//! encoding, muxing, streaming, recovery, plugins) lands in later ADRs.
//! See `docs/adr/0002-hexagonal-architecture.md`.

#![forbid(unsafe_code)]

use std::sync::Arc;

use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::destination_audio_sync::RoutingAwareDestinations;
use openrecord_platform::SystemResourceMonitor;
use openrecord_storage::paths::DESTINATIONS_FILE;
use openrecord_storage::{
    JsonAudioPresetCodec, JsonAudioRoutingRepository, JsonDestinationRepository, OsCredentialStore,
    AUDIO_ROUTING_FILE,
};
use openrecord_ui::UiServices;
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

fn main() {
    init_tracing();
    info!(
        version = env!("CARGO_PKG_VERSION"),
        "openrecord desktop starting"
    );
    // Adapters replace the remaining in-memory services as they are wired.
    let (services, persistent) = with_persistent_destinations(UiServices::in_memory());
    let mut services = if persistent {
        with_audio_routing(services)
    } else {
        services
    };
    services.resources = Arc::new(SystemResourceMonitor::new());
    openrecord_ui::run(services);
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
/// Returns whether the list is the saved one.
fn with_persistent_destinations(services: UiServices) -> (UiServices, bool) {
    // The debug-only Production demo switch seeds sample channels through
    // the wired repository; it must never write into the user's list.
    if cfg!(debug_assertions) && std::env::var_os("OPENRECORD_UI_DEMO").is_some() {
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
                    moved_to = %aside.display(),
                    "the destination list was unreadable and was moved aside; starting with an empty list"
                );
            }
            let repository = opened.repository;
            info!(path = %repository.path().display(), "destination list");
            let credentials = OsCredentialStore::new(repository.profile_id());
            let services = UiServices {
                destinations: Arc::new(repository),
                credentials: Arc::new(credentials),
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
            moved_to = %aside.display(),
            "the audio routing was unreadable and was moved aside; starting with the default routing"
        );
    }
    info!(path = %opened.repository.path().display(), "audio routing");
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
