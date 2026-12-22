//! Plugin host port (ADR-0064).
//!
//! Beside the older `PluginsPort` stub of [`super::plugins`], which stays
//! unchanged. Every call is synchronous and may read or write the disk:
//! call it from a background executor. Errors carry no path, no plugin text
//! and no key material; the UI shows the manifest's own name and publisher
//! from the review.
//!
//! Nothing installs, updates or enables itself: each call here follows a
//! user action, and
//! [`PluginCatalog`](crate::services::plugin_catalog::PluginCatalog)
//! checks the manifest and the grants before it calls the host. Faults are
//! seen in [`InstalledPlugin::status`].

use std::path::Path;

use openrecord_domain::plugin::{Capability, PluginId, PluginManifest, PluginVersion};
use thiserror::Error;

/// Opaque handle to a package the host verified and unpacked, valid until
/// it is installed or the host discards it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StagedPackage(u64);

impl StagedPackage {
    /// The handle the host numbered `raw`.
    #[must_use]
    pub const fn from_raw(raw: u64) -> Self {
        Self(raw)
    }

    /// The host's number for the handle.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Who vouches for a package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SignatureState {
    /// Listed in the signed registry index, signed by the publisher key
    /// the index names.
    Registry,
    /// Signed by a key in the local trust store.
    TrustedKey,
    /// Not signed: a component package accepted in developer mode only.
    DeveloperUnsigned,
}

/// A package verified and staged, waiting for the user's decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageReview {
    /// The package's manifest.
    pub manifest: PluginManifest,
    /// Who vouches for it.
    pub signature: SignatureState,
    /// Opaque handle to the verified, unpacked files.
    pub staged: StagedPackage,
}

/// Where an installed plugin stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PluginStatus {
    /// Installed and not running.
    Disabled,
    /// Turned on, and not started in this run, such as in safe mode: it
    /// starts at the next normal launch.
    NotStarted,
    /// Enabled, being loaded.
    Starting,
    /// Loaded and running.
    Running,
    /// Stopped by a fault, waiting for its next restart.
    Faulted {
        /// Faults within the last 10 minutes.
        faults: u32,
    },
    /// Disabled after too many faults, until the user enables it again.
    Quarantined,
}

/// One installed plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledPlugin {
    /// The active version's manifest.
    pub manifest: PluginManifest,
    /// Capabilities the user granted.
    pub granted: Vec<Capability>,
    /// The version a rollback returns to, if one is kept.
    pub previous: Option<PluginVersion>,
    /// Where it stands.
    pub status: PluginStatus,
}

/// Why the host refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum PluginHostError {
    /// No accepted signature.
    #[error("The package is not signed by a trusted key.")]
    Untrusted,
    /// A size, hash or file list does not match.
    #[error("The package is damaged or was changed.")]
    Damaged,
    /// The package or its manifest breaks a rule.
    #[error("The package is not a valid Open Record plugin.")]
    Invalid,
    /// The plugin's host API range does not contain this host's version.
    #[error("This plugin needs a different version of Open Record.")]
    Incompatible,
    /// No entry for this operating system and processor.
    #[error("This plugin does not run on this system.")]
    WrongSystem,
    /// The grants do not cover every capability the plugin asks for.
    #[error("The plugin needs permissions that were not granted.")]
    NotGranted,
    /// No plugin with that identifier, or no previous version to return
    /// to.
    #[error("No such plugin is installed.")]
    NotInstalled,
    /// The plugin files or the plugin state could not be read or written.
    #[error("Plugins could not be read or written.")]
    Storage,
}

/// Installs, enables and removes plugins.
pub trait PluginHostPort: Send + Sync {
    /// Every installed plugin, enabled or not. Loads nothing.
    fn installed(&self) -> Result<Vec<InstalledPlugin>, PluginHostError>;

    /// Verify `package` and stage it; installs nothing.
    fn review(&self, package: &Path) -> Result<PackageReview, PluginHostError>;

    /// Install or update from a review, with the user's grants. A new
    /// plugin is installed disabled; an update keeps its status.
    fn install(
        &self,
        review: PackageReview,
        granted: &[Capability],
    ) -> Result<InstalledPlugin, PluginHostError>;

    /// Load (`true`) or unload (`false`) the plugin with the capabilities
    /// it was granted.
    fn set_enabled(&self, id: &PluginId, enabled: bool) -> Result<(), PluginHostError>;

    /// Switch back to the previous version.
    fn roll_back(&self, id: &PluginId) -> Result<InstalledPlugin, PluginHostError>;

    /// Remove the plugin's versions, and its data folder if `delete_data`.
    fn uninstall(&self, id: &PluginId, delete_data: bool) -> Result<(), PluginHostError>;
}
