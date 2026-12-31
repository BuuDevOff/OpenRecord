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
//! Packages (ADR-0233): a [`package`] folder is checked against its
//! [`signature`], the user's [`trust`] store and the [`registry`] index,
//! and the [`host::PackageHost`] installs, updates, rolls back,
//! uninstalls and starts plugins behind the application's plugin host
//! port. The [`runtime::PluginRuntime`] polls it on a thread of its own
//! while plugins run, inside Open Record (ADR-0256).
//!
//! Pictures, sound and streams (ADR-0306): [`media::PluginMedia`] asks a
//! running plugin for pictures, has it process sound and hands it the
//! encoded stream.
//!
//! A plugin that is a WebAssembly [`component`] runs inside Open Record
//! in a sandbox (ADR-0311), under the same supervisor.
//!
//! The messages and the plugin side are in `openrecord-plugin-kit`, a crate
//! small enough for a plugin to build, and are here at the same paths
//! (ADR-0456).
//!
//! See `TASK.md` section 12.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod added;
pub mod card_effect;
pub mod compatibility;
pub mod component;
pub mod destinations;
mod durable;
mod effects;
mod effects_offered;
pub mod gate;
pub mod host;
pub mod lifecycle;
mod listeners;
pub mod manifest;
pub mod media;
pub mod pack;
pub mod package;
pub mod process;
pub mod protocol;
pub mod quota;
pub mod registry;
pub mod runtime;
#[cfg(test)]
mod scratch;
pub mod signature;
mod sounds;
pub mod supervisor;
pub mod trust;
mod video_filters;

/// The plugin side, for plugins written in Rust (ADR-0456).
pub use openrecord_plugin_kit::sdk;

/// Placeholder for the plugin host.
#[derive(Debug, Default)]
pub struct PluginHost;
