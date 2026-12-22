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
//! Done so far (ADR-0064): the manifest file, read strictly by
//! [`manifest::decode`]; whether a plugin runs on this host
//! ([`compatibility`]); and the [`gate::CapabilityGate`] the host checks
//! before it links a component or answers a call. The domain model they
//! build on is `openrecord_domain::plugin`.
//!
//! See `TASK.md` section 12.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod compatibility;
pub mod gate;
pub mod lifecycle;
pub mod manifest;
pub mod protocol;
pub mod quota;

/// Placeholder for the plugin host.
#[derive(Debug, Default)]
pub struct PluginHost;
