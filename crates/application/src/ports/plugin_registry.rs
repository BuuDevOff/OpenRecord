//! The plugin registry someone browses in the Marketplace (ADR-0320).
//!
//! A registry vouches for plugins with a signed index (ADR-0064,
//! ADR-0233). The adapter keeps the last index accepted, so what it lists
//! can be browsed offline. [`PluginRegistryPort::refresh`] and
//! [`PluginRegistryPort::download`] are the only calls that reach the
//! network, each after a user action, and block: call them from a
//! background executor. Nothing here installs a plugin: a download is a
//! package's folder, which the user then reviews and allows like one
//! picked from the disk (ADR-0290).

use std::path::PathBuf;

use openrecord_domain::plugin::{PluginId, PluginVersion};
use thiserror::Error;

/// What a plugin brings, as the Marketplace sorts them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PluginCategory {
    /// A source of pictures or sound for scenes.
    Source,
    /// An effect on a strip of the mixer.
    AudioEffect,
    /// A widget drawn over the scene.
    Widget,
    /// Somewhere to stream to.
    Destination,
    /// A theme of the interface.
    Theme,
}

impl PluginCategory {
    /// Every category, in the order the Marketplace shows them.
    pub const ALL: [Self; 5] = [
        Self::Source,
        Self::AudioEffect,
        Self::Widget,
        Self::Destination,
        Self::Theme,
    ];
}

/// One plugin of the registry, as the signed index describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistryListing {
    /// Its identifier.
    pub id: PluginId,
    /// Its name; its identifier when the index gives none.
    pub name: String,
    /// Who publishes it, as the index says; may be empty.
    pub publisher: String,
    /// What it does; may be empty.
    pub summary: String,
    /// Its category, if the index gives one this build knows.
    pub category: Option<PluginCategory>,
    /// The newest version offered: never one the registry withdrew.
    pub version: PluginVersion,
}

/// The last index accepted, as the user browses it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RegistryShelf {
    /// Every plugin with a version offered, in the index's order.
    pub listings: Vec<RegistryListing>,
    /// The index's expiry has passed: it can be read, and nothing is
    /// downloaded from it until it is refreshed.
    pub expired: bool,
}

/// Why the registry did not answer as asked. Nothing changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum PluginRegistryError {
    /// The registry cannot be reached.
    #[error("The plugin registry cannot be reached.")]
    Offline,
    /// The user's trust file names no registry.
    #[error("No plugin registry is set up.")]
    NotSetUp,
    /// The index is not signed by a key the user trusts for it.
    #[error("The registry's list is not signed by a trusted key.")]
    Untrusted,
    /// The index, or a package's manifest, breaks its format.
    #[error("The registry's answer cannot be read.")]
    Unreadable,
    /// The index is in a newer format than this build reads.
    #[error("The registry's list needs a newer version of Open Record.")]
    NewerFormat,
    /// The index has expired, or is older than one already accepted.
    #[error("The registry's list is out of date.")]
    OutOfDate,
    /// The registry does not offer that version any more.
    #[error("The registry does not offer that version.")]
    NotOffered,
    /// The index or the package could not be written.
    #[error("The registry's files could not be stored.")]
    Storage,
}

/// The registry the user's trust file names.
pub trait PluginRegistryPort: Send + Sync {
    /// The last index accepted, from memory; `None` before the first.
    fn shelf(&self) -> Option<RegistryShelf>;

    /// Whether the last index accepted withdraws version `version` of `id`,
    /// from memory; false before the first. The shelf leaves such versions
    /// out.
    fn is_withdrawn(&self, id: &PluginId, version: PluginVersion) -> bool;

    /// Read the registry's index again and accept it if it verifies.
    /// Installed plugins whose version it withdraws are stopped and turned
    /// off; their identifiers are returned.
    ///
    /// # Errors
    ///
    /// See [`PluginRegistryError`]; the last index accepted is kept.
    fn refresh(&self) -> Result<Vec<PluginId>, PluginRegistryError>;

    /// Download version `version` of `id` into a folder of its own and
    /// give that folder, for the package to be checked, shown and
    /// installed as one picked from the disk. A later download, or the
    /// next start, removes it.
    ///
    /// # Errors
    ///
    /// See [`PluginRegistryError`]; nothing is left behind.
    fn download(
        &self,
        id: &PluginId,
        version: PluginVersion,
    ) -> Result<PathBuf, PluginRegistryError>;
}
