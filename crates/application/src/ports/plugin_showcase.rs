//! The shop window of the Marketplace (ADR-0453): pictures, longer texts,
//! how often a plugin is downloaded and what is trending, as Open Record's
//! site says them.
//!
//! It is not signed, and decides nothing: which plugins exist, their names,
//! their versions, what they ask for and what is downloaded all come from
//! the signed list ([`super::plugin_registry`]). What is said here of a
//! plugin the list does not hold is never shown.
//!
//! [`PluginShowcasePort::refresh`] is the only call that reaches the
//! network, at the press that reads the list. What it read is kept on the
//! disk, so the page is whole at the next launch without connecting.

use std::collections::BTreeMap;

use openrecord_domain::plugin::PluginId;
use thiserror::Error;

/// A picture of the shop window, as [`PluginShowcasePort::picture`] takes
/// it back. It is not an address: nothing else can be read with it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ShowcasePicture(pub String);

/// What the shop window says of one plugin. Everything may be missing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShowcaseEntry {
    /// Its logo, square.
    pub logo: Option<ShowcasePicture>,
    /// A wide picture.
    pub banner: Option<ShowcasePicture>,
    /// What it looks like in use.
    pub images: Vec<ShowcasePicture>,
    /// What it does, at length, in plain text.
    pub details: String,
    /// The same by language tag, such as `fr-FR`.
    pub local_details: BTreeMap<String, String>,
    /// How many times it was downloaded; `None` when it is not known.
    pub downloads: Option<u64>,
}

/// The shop window as last read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Showcase {
    /// What it says of each plugin.
    pub entries: BTreeMap<PluginId, ShowcaseEntry>,
    /// The one put forward.
    pub featured: Option<PluginId>,
    /// Those downloaded more than usual lately, the first one first.
    pub trending: Vec<PluginId>,
    /// The new ones, the newest first.
    pub fresh: Vec<PluginId>,
    /// Those with a new version, the newest first.
    pub updated: Vec<PluginId>,
}

/// Why the shop window was not read. The one read before is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum ShowcaseError {
    /// The site cannot be reached.
    #[error("The Marketplace's pictures cannot be reached.")]
    Offline,
    /// Its answer cannot be read.
    #[error("The Marketplace's pictures cannot be read.")]
    Unreadable,
}

/// The shop window of Open Record's registry. There is none for a registry
/// the user named themself.
pub trait PluginShowcasePort: Send + Sync {
    /// The one last read, from the disk the first time; `None` before that.
    /// Connects to nothing. May read a file: call it from a background
    /// executor.
    fn showcase(&self) -> Option<Showcase>;

    /// Read it again, with its pictures that are not on the disk yet, and
    /// remove from the disk those nothing shows any more. Blocks.
    ///
    /// # Errors
    ///
    /// See [`ShowcaseError`]. A picture that cannot be read is left out,
    /// and is not an error.
    fn refresh(&self) -> Result<(), ShowcaseError>;

    /// The file of a picture, PNG, JPEG or WebP, from the disk: `None` when
    /// it is not there. Connects to nothing. Blocks.
    fn picture(&self, picture: &ShowcasePicture) -> Option<Vec<u8>>;
}
