//! Open Record — plugin host.
//!
//! Open Record will:
//!
//! - Define a versioned plugin manifest and capability model.
//! - Provide a stable host interface to avoid relying on an unstable Rust
//!   ABI across binaries.
//! - Evaluate a WASM sandbox for control-plane extensions and isolated
//!   native processes for performance-critical media plugins.
//! - Verify signed packages, enforce permissions, resource quotas and
//!   crash containment.
//! - Ship example plugins (source, audio effect, widget, destination).
//!
//! See `TASK.md` section 12.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Placeholder for the plugin host.
#[derive(Debug, Default)]
pub struct PluginHost;
