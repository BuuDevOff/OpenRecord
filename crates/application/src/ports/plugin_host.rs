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
    /// Not signed: nobody vouches for it (ADR-0448).
    Unsigned,
    /// Signed by a key neither the user nor the registry knows: nobody
    /// vouches for it either. The signature itself matches.
    UnknownKey,
}

impl SignatureState {
    /// Whether the registry or a key the user trusts stands behind it.
    /// Otherwise the user is warned, and must accept that very package.
    #[must_use]
    pub const fn is_vouched(self) -> bool {
        matches!(self, Self::Registry | Self::TrustedKey)
    }
}

/// A package verified and staged, waiting for the user's decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageReview {
    /// The package's manifest.
    pub manifest: PluginManifest,
    /// Who vouches for it.
    pub signature: SignatureState,
    /// See [`PackageInspection::digest`].
    pub digest: [u8; 32],
    /// Opaque handle to the verified, unpacked files.
    pub staged: StagedPackage,
    /// Whether the user was warned that nobody vouches for it, and accepted
    /// it. False from the host.
    pub accepted: bool,
}

/// A package verified where it is, before anything is written: what the
/// user is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageInspection {
    /// The package's manifest.
    pub manifest: PluginManifest,
    /// Who vouches for it.
    pub signature: SignatureState,
    /// What tells this package from any other: the SHA-256 of its manifest
    /// file, which holds the hash of every other file.
    pub digest: [u8; 32],
    /// The name the user's trust store gives the key that signed it, for
    /// [`SignatureState::TrustedKey`].
    pub signer: Option<String>,
}

/// Whom the user trusts to sign plugins.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct PluginTrust {
    /// How many publishers' keys are trusted.
    pub publishers: usize,
    /// Whether a registry is set up.
    pub registry: bool,
    /// Whether the list of whom the user trusts exists and could not be
    /// read: nobody is trusted until it is corrected.
    pub unreadable: bool,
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
    /// The package holds no signature.
    #[error("The package is not signed.")]
    Unsigned,
    /// The registry withdrew this version, or its publisher's key.
    #[error("The registry withdrew this version of the plugin.")]
    Revoked,
    /// The package is in a newer format than this build reads.
    #[error("The package needs a newer version of Open Record.")]
    NewerFormat,
    /// Signed, but not by a key accepted for this plugin, or the
    /// signature does not match.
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
    /// The program that runs scripts is not beside Open Record's (ADR-0454).
    #[error("The program that runs scripts is missing.")]
    NoScriptHost,
}

/// Installs, enables and removes plugins.
pub trait PluginHostPort: Send + Sync {
    /// Every installed plugin, enabled or not, but for those of
    /// [`PluginHostPort::unreadable`]. Loads nothing.
    fn installed(&self) -> Result<Vec<InstalledPlugin>, PluginHostError>;

    /// The installed plugins whose manifest can no longer be read, so
    /// nothing but their identifier is known. Installing one again repairs
    /// it, and it can be uninstalled.
    fn unreadable(&self) -> Vec<PluginId>;

    /// Whom the user trusts. Reads nothing from the disk.
    fn trust(&self) -> PluginTrust;

    /// Verify `package`, a package in one file, a package's folder or the
    /// folder's manifest file, with every check of
    /// [`PluginHostPort::review`], and write nothing.
    fn inspect(&self, package: &Path) -> Result<PackageInspection, PluginHostError>;

    /// Verify `package`, as [`PluginHostPort::inspect`] takes it, and
    /// stage a copy of it; installs nothing.
    fn review(&self, package: &Path) -> Result<PackageReview, PluginHostError>;

    /// Remove a staged package that will not be installed. Does nothing
    /// for one already installed or removed.
    fn discard(&self, staged: StagedPackage);

    /// Install or update from a review, with the user's grants. A new
    /// plugin is installed disabled; an update keeps its status, a
    /// running plugin being stopped first and started again after. One
    /// nobody vouches for is refused unless the review is `accepted`; the
    /// host then remembers that very package.
    fn install(
        &self,
        review: PackageReview,
        granted: &[Capability],
    ) -> Result<InstalledPlugin, PluginHostError>;

    /// Load (`true`) or unload (`false`) the plugin with the capabilities
    /// it was granted.
    fn set_enabled(&self, id: &PluginId, enabled: bool) -> Result<(), PluginHostError>;

    /// Switch back to the previous version. A running plugin is stopped
    /// first and started again after.
    fn roll_back(&self, id: &PluginId) -> Result<InstalledPlugin, PluginHostError>;

    /// Stop the plugin, then remove its versions, and its data folder if
    /// `delete_data`.
    fn uninstall(&self, id: &PluginId, delete_data: bool) -> Result<(), PluginHostError>;
}
