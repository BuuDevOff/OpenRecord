//! Open Record desktop application entry point and composition root.
//!
//! This binary is responsible for:
//!
//! - Initializing telemetry (tracing subscribers, structured logs).
//! - Loading settings from the storage adapter.
//! - Wiring application services (capture, compositor, audio, encoding,
//!   muxing, streaming, recovery, plugins) through the ports declared by
//!   [`openrecord_application`].
//! - Launching the GPUI shell exposed by [`openrecord_ui`].
//!
//! No domain logic lives here. This file is a composition root only; it must
//! stay small and testable. See `docs/adr/0002-hexagonal-architecture.md`.

#![forbid(unsafe_code)]

use anyhow::Result;
use tracing::info;
use tracing_subscriber::EnvFilter;

#[allow(clippy::unnecessary_wraps)] // Will return real errors once the composition root is wired up.
fn main() -> Result<()> {
    init_tracing();
    info!(
        version = env!("CARGO_PKG_VERSION"),
        "openrecord desktop starting"
    );

    // TODO(ADR-0001, ADR-0002): construct the composition root:
    //   1. storage adapter (settings + credential store)
    //   2. platform adapter (dialogs, notifications, perms)
    //   3. media-core services (clock, capability matrix)
    //   4. capture + compositor + audio adapters
    //   5. encoding + muxing + streaming adapters
    //   6. recovery journal
    //   7. plugin host
    //   8. application services (scene, recording, streaming orchestration)
    //   9. UI shell binding to application services via ports
    //
    // Until that is in place this entry point only prints a startup notice
    // and exits cleanly. Do not add functionality here that belongs in a
    // crate; this file is the composition root, not an application module.
    println!(
        "Open Record {version} — pre-alpha scaffolding.\n\
         No capture, encoding, streaming, recording or UI backend is wired \
         up yet. See TASK.md for roadmap and docs/progress.md for status.",
        version = env!("CARGO_PKG_VERSION"),
    );
    Ok(())
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,openrecord=debug"));
    tracing_subscriber::fmt().with_env_filter(filter).init();
}
