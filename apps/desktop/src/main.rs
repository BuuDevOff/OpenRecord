//! Open Record desktop application entry point and composition root.
//!
//! Responsibilities:
//!
//! - Initialize telemetry (tracing subscribers, structured logs).
//! - Run the GPUI shell exposed by [`openrecord_ui`].
//!
//! Adapter wiring (storage, platform, media-core, capture, compositor,
//! audio, encoding, muxing, streaming, recovery, plugins) lands in later
//! ADRs. See `docs/adr/0002-hexagonal-architecture.md`.

#![forbid(unsafe_code)]

use std::sync::Arc;

use tracing::info;
use tracing_subscriber::EnvFilter;

fn main() {
    init_tracing();
    info!(
        version = env!("CARGO_PKG_VERSION"),
        "openrecord desktop starting"
    );
    // Adapters replace these in-memory services as they are wired.
    let mut services = openrecord_ui::UiServices::in_memory();
    services.resources = Arc::new(openrecord_platform::SystemResourceMonitor::new());
    openrecord_ui::run(services);
    info!("openrecord desktop exiting");
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,openrecord=debug"));
    tracing_subscriber::fmt().with_env_filter(filter).init();
}
