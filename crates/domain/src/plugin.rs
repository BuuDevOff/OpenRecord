//! Plugins (ADR-0064): identifier, version, capabilities and manifest.
//!
//! - [`PluginId`] is a reverse-DNS identifier such as
//!   `org.example.chat-filter`.
//! - [`PluginVersion`] is `MAJOR.MINOR.PATCH`, without pre-release or build
//!   parts; [`VersionRange`] is the range of host API versions a plugin was
//!   built for.
//! - [`Capability`] is one power a plugin asks for, each with a
//!   [`CapabilityRisk`]; some exist only for a [`PluginKind`].
//! - [`PluginManifest`] gathers them, with [`PluginManifest::validate`]
//!   for every rule that needs no file and the consent checks the host
//!   applies before it installs, updates or enables a plugin.
//! - [`ConsentPrompt`] is what the permission prompt shows: one line per
//!   capability to consent to, elevated first, with its text's identifier.
//! - [`effect::EffectDescription`] is an effect of a plugin on the graphics
//!   card: its passes and what the user sets.
//!
//! The model is pure: no serde, no I/O. Reading the manifest file, checking
//! the package's signature and running a plugin are the plugins adapter's.

mod capability;
pub mod consent;
pub mod effect;
mod id;
pub mod limits;
mod manifest;
pub mod settings;
mod version;

pub use capability::{Capability, CapabilityRisk, PluginKind};
pub use consent::{ConsentLine, ConsentPrompt};
pub use id::{PluginId, PluginIdError};
pub use manifest::{ManifestError, PluginLimits, PluginManifest};
pub use version::{PluginVersion, PluginVersionError, VersionRange};
