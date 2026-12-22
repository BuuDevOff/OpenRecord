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
//! The stable host interface (ADR-0215): plugin processes speak the
//! versioned [`protocol`] on their standard input and output, started by
//! [`process`] and run by a [`supervisor::Supervisor`], which checks the
//! capability gate and the [`quota`]s on every request and contains a
//! plugin that crashes or stops answering through its [`lifecycle`]. The
//! example plugin process (`src/bin/example_plugin.rs`) is what the tests
//! start.
//!
//! See `TASK.md` section 12.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod compatibility;
pub mod gate;
pub mod lifecycle;
pub mod manifest;
pub mod process;
pub mod protocol;
pub mod quota;
pub mod supervisor;

/// Placeholder for the plugin host.
#[derive(Debug, Default)]
pub struct PluginHost;
