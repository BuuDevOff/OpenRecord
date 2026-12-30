//! The registry index (ADR-0064, ADR-0233): which plugins and versions a
//! trusted registry vouches for, signed by a registry key.
//!
//! `index.json`, with its signature in `index.sig` (see
//! [`crate::signature`], signed as [`Signed::Index`]):
//!
//! ```json
//! {
//!   "format": "openrecord.plugin-index",
//!   "version": 1,
//!   "sequence": 12,
//!   "expires": <a time still to come>,
//!   "plugins": [
//!     {
//!       "id": "org.example.notes",
//!       "publisher_key": "<64 hex digits>",
//!       "revoked": false,
//!       "name": "Notes",
//!       "publisher": "Example",
//!       "summary": "Notes beside the preview.",
//!       "category": "widget",
//!       "versions": [
//!         {"version": "1.0.0", "manifest_sha256": "<64 hex digits>", "revoked": false}
//!       ]
//!     }
//!   ]
//! }
//! ```
//!
//! A package is a folder whose manifest hashes every file, so the index
//! vouches for a version by its manifest's SHA-256. `expires` is in
//! seconds since 1970 (UTC); `sequence` only grows. An index is accepted
//! only when its signature is by a registry key of the trust store, it
//! has not expired, and its sequence is above the last one accepted (or
//! equal, for the very same bytes), so an old or rolled-back index cannot
//! be replayed. `revoked` on a plugin revokes every version (a publisher
//! key withdrawn); on a version, that version.
//!
//! `name`, `publisher`, `summary` and `category` are what the Marketplace
//! shows before a package is fetched (ADR-0320), each optional: a plugin
//! without a name shows its identifier, and a category this build does not
//! know counts as none. They grant nothing: what a user allows is read
//! from the package's own manifest.
//!
//! Fetching goes through a [`RegistrySource`]. [`FolderRegistry`] reads a
//! mirror folder, [`WebRegistry`] the same folder through whatever reads
//! its files over the network, and [`OfflineRegistry`] is what a machine
//! without network sees: every registry action fails with
//! [`RegistryError::Offline`] there and changes nothing.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use openrecord_application::ports::plugin_registry::PluginCategory;
use openrecord_domain::plugin::{PluginId, PluginVersion};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::signature::{hex, sha256, PublicKey, Signature, Signed};
use crate::trust::TrustStore;

mod web;

pub use web::{RegistryFiles, WebRegistry};

/// The index's file name.
pub const INDEX_FILE_NAME: &str = "index.json";

/// The index signature's file name.
pub const INDEX_SIGNATURE_FILE_NAME: &str = "index.sig";

/// The envelope's `format`.
pub const INDEX_FORMAT: &str = "openrecord.plugin-index";

/// The newest format version this build reads. Version 1 is a mirror, its
/// packages in folders beside the index; version 2 says where the file of
/// each version is (ADR-0448).
pub const INDEX_VERSION: u64 = 2;

/// Largest index, in bytes.
pub const MAX_INDEX_BYTES: usize = 8 * 1024 * 1024;

/// Most plugins an index lists.
pub const MAX_INDEX_PLUGINS: usize = 10_000;

/// Most versions an index lists for one plugin.
pub const MAX_INDEX_VERSIONS: usize = 256;

/// Longest name or publisher an index gives a plugin, in characters.
pub const MAX_INDEX_NAME: usize = 80;

/// Longest address of a package, in bytes.
const MAX_FILE_URL: usize = 2048;

/// Largest package in one file: the files and the headers around them.
pub const MAX_FILE_BYTES: u64 = crate::package::MAX_PACKAGE_BYTES + 2 * 1024 * 1024;

/// Most permissions kept of a version, and the longest word for one.
const MAX_ASKS: (usize, usize) = (64, 64);

/// Longest summary an index gives a plugin, in characters.
pub const MAX_INDEX_SUMMARY: usize = 300;

/// Why the registry could not be used. Carries no text from the index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum RegistryError {
    /// The registry cannot be reached. Nothing changed.
    #[error("the plugin registry cannot be reached")]
    Offline,
    /// The trust store names no registry.
    #[error("no plugin registry is set up")]
    NoRegistry,
    /// The index is not signed by a registry key, or the signature does
    /// not match.
    #[error("the registry index is not signed by a trusted key")]
    Untrusted,
    /// The index breaks its format.
    #[error("the registry index is not in its format")]
    Malformed,
    /// The index is in a newer format.
    #[error("the registry index is in a newer format than this build reads")]
    Newer,
    /// The index's expiry has passed.
    #[error("the registry index has expired")]
    Expired,
    /// The index is older than one already accepted.
    #[error("the registry index is older than the one already accepted")]
    Replayed,
    /// The index does not list that plugin version, or lists it revoked.
    #[error("the registry does not offer that plugin version")]
    NotListed,
    /// The fetched package or the index could not be stored.
    #[error("the registry index or package could not be stored")]
    Storage,
}

/// What an accepted index says about one plugin version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Vouch {
    /// Listed, signed by the publisher key the index names.
    Listed,
    /// Listed revoked, or its plugin revoked.
    Revoked,
    /// Not listed, or signed by another key.
    Unlisted,
}

/// The sequence number and digest of the last index accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Accepted {
    /// The index's sequence.
    pub sequence: u64,
    /// The SHA-256 of its bytes.
    pub sha256: [u8; 32],
}

/// A package in one file, somewhere on the web.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseFile {
    /// Its address, in `https`.
    pub url: String,
    /// Its size, in bytes.
    pub size: u64,
    /// Its SHA-256.
    pub sha256: [u8; 32],
}

impl ReleaseFile {
    /// Whether the file at `path` is this one.
    #[must_use]
    pub fn is(&self, path: &Path) -> bool {
        crate::signature::sha256_of_file(path, self.size) == Some(self.sha256)
    }
}

/// One version an index lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexVersion {
    /// The plugin's version.
    pub version: PluginVersion,
    /// The SHA-256 of its manifest file.
    pub manifest_sha256: [u8; 32],
    /// Withdrawn by the registry.
    pub revoked: bool,
    /// The permissions it asks for, in the manifest's words. A word this
    /// build does not know is kept: it is shown, and grants nothing.
    pub asks: Vec<String>,
    /// Where its package is. Without one, an index of version 2 still
    /// vouches for the version where it is installed, and offers it no more.
    pub file: Option<ReleaseFile>,
}

/// One plugin an index lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexPlugin {
    /// Its identifier.
    pub id: PluginId,
    /// The key that signs its packages.
    pub publisher_key: PublicKey,
    /// Every version withdrawn.
    pub revoked: bool,
    /// Its versions.
    pub versions: Vec<IndexVersion>,
}

/// What an index says of a plugin to someone who browses. Empty texts and
/// no category where it says nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IndexListing {
    /// The plugin's name.
    pub name: String,
    /// Who publishes it.
    pub publisher: String,
    /// What it does, in a sentence.
    pub summary: String,
    /// The same in some languages, by their tag, such as `fr`.
    pub local_summary: BTreeMap<String, String>,
    /// The Marketplace category it is under.
    pub category: Option<PluginCategory>,
}

impl IndexListing {
    /// The listing of `plugin`, or `None` when a text is too long or
    /// holds a control character.
    fn of(plugin: &mut WirePlugin) -> Option<Self> {
        let take = |text: &mut Option<String>, most: usize| {
            let text = text.take().unwrap_or_default();
            (text.chars().count() <= most && !text.chars().any(char::is_control)).then_some(text)
        };
        Some(Self {
            name: take(&mut plugin.name, MAX_INDEX_NAME)?,
            publisher: take(&mut plugin.publisher, MAX_INDEX_NAME)?,
            summary: take(&mut plugin.summary, MAX_INDEX_SUMMARY)?,
            // One that breaks a rule is left out: the summary is shown.
            local_summary: std::mem::take(&mut plugin.local_summary)
                .into_iter()
                .filter(|(_, text)| {
                    text.chars().count() <= MAX_INDEX_SUMMARY && !text.chars().any(char::is_control)
                })
                .collect(),
            category: plugin.category.as_deref().and_then(category_of),
        })
    }
}

/// The words the index uses for the categories.
const CATEGORY_WORDS: [(PluginCategory, &str); 5] = [
    (PluginCategory::Source, "source"),
    (PluginCategory::AudioEffect, "audio-effect"),
    (PluginCategory::Widget, "widget"),
    (PluginCategory::Destination, "destination"),
    (PluginCategory::Theme, "theme"),
];

fn category_of(word: &str) -> Option<PluginCategory> {
    CATEGORY_WORDS
        .iter()
        .find_map(|(category, known)| (*known == word).then_some(*category))
}

/// A registry index whose signature, expiry and sequence were checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistryIndex {
    sequence: u64,
    expires: u64,
    /// Its packages are in folders beside it: version 1.
    folders: bool,
    plugins: Vec<IndexPlugin>,
    /// What it says of each of `plugins`, in their order.
    listings: Vec<IndexListing>,
    accepted: Accepted,
}

// A field this build does not know is passed over: the index is signed by
// a key the user trusts, and may say more to a later build.
#[derive(Serialize, Deserialize)]
struct Wire {
    format: String,
    version: u64,
    sequence: u64,
    expires: u64,
    plugins: Vec<WirePlugin>,
}

#[derive(Serialize, Deserialize)]
struct WirePlugin {
    id: String,
    publisher_key: String,
    #[serde(default)]
    revoked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    publisher: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    summary: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    local_summary: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    category: Option<String>,
    versions: Vec<WireVersion>,
}

#[derive(Serialize, Deserialize)]
struct WireVersion {
    version: String,
    manifest_sha256: String,
    #[serde(default)]
    revoked: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    asks: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    file: Option<WireFile>,
}

/// A package in one file, as the index and the user's list write it.
#[derive(Serialize, Deserialize)]
pub(crate) struct WireFile {
    url: String,
    size: u64,
    sha256: String,
}

impl WireFile {
    pub(crate) fn of(file: &ReleaseFile) -> Self {
        Self {
            url: file.url.clone(),
            size: file.size,
            sha256: hex(&file.sha256),
        }
    }

    /// The file, or `None` when a rule is broken.
    pub(crate) fn read(self) -> Option<ReleaseFile> {
        let plain = self.url.starts_with("https://")
            && self.url.len() <= MAX_FILE_URL
            && self.url.bytes().all(|byte| byte.is_ascii_graphic());
        (plain && self.size <= MAX_FILE_BYTES).then_some(())?;
        Some(ReleaseFile {
            url: self.url,
            size: self.size,
            sha256: crate::manifest::digest(&self.sha256)?,
        })
    }
}

impl RegistryIndex {
    /// Check and read an index: its `signature` by a registry key of
    /// `trust`, then its format, then that it has not expired at `now`
    /// (seconds since 1970) and is not older than `last`.
    pub fn verify(
        bytes: &[u8],
        signature: &[u8],
        trust: &TrustStore,
        now: u64,
        last: Option<Accepted>,
    ) -> Result<Self, RegistryError> {
        if trust.registry().is_none() {
            return Err(RegistryError::NoRegistry);
        }
        if bytes.len() > MAX_INDEX_BYTES {
            return Err(RegistryError::Malformed);
        }
        let signature = Signature::decode(signature).map_err(|_| RegistryError::Untrusted)?;
        if !trust.signs_index(signature.key()) {
            return Err(RegistryError::Untrusted);
        }
        signature
            .verify(Signed::Index, bytes)
            .map_err(|_| RegistryError::Untrusted)?;
        let mut wire: Wire = serde_json::from_slice(bytes).map_err(|_| RegistryError::Malformed)?;
        if wire.format != INDEX_FORMAT || wire.version == 0 {
            return Err(RegistryError::Malformed);
        }
        if wire.version > INDEX_VERSION {
            return Err(RegistryError::Newer);
        }
        let accepted = Accepted {
            sequence: wire.sequence,
            sha256: sha256(bytes),
        };
        if let Some(last) = last {
            if wire.sequence < last.sequence
                || (wire.sequence == last.sequence && accepted.sha256 != last.sha256)
            {
                return Err(RegistryError::Replayed);
            }
        }
        if wire.expires <= now {
            return Err(RegistryError::Expired);
        }
        if wire.plugins.len() > MAX_INDEX_PLUGINS {
            return Err(RegistryError::Malformed);
        }
        let listings = wire
            .plugins
            .iter_mut()
            .map(|plugin| IndexListing::of(plugin).ok_or(RegistryError::Malformed))
            .collect::<Result<_, _>>()?;
        let mut ids = HashSet::new();
        let plugins = wire
            .plugins
            .into_iter()
            .map(|plugin| {
                let id = PluginId::parse(&plugin.id).map_err(|_| RegistryError::Malformed)?;
                if !ids.insert(id.clone()) || plugin.versions.len() > MAX_INDEX_VERSIONS {
                    return Err(RegistryError::Malformed);
                }
                let mut seen = HashSet::new();
                let versions = plugin
                    .versions
                    .into_iter()
                    .map(|version| {
                        let parsed = PluginVersion::parse(&version.version)
                            .map_err(|_| RegistryError::Malformed)?;
                        if !seen.insert(parsed) {
                            return Err(RegistryError::Malformed);
                        }
                        Ok(IndexVersion {
                            version: parsed,
                            manifest_sha256: crate::manifest::digest(&version.manifest_sha256)
                                .ok_or(RegistryError::Malformed)?,
                            revoked: version.revoked,
                            asks: version
                                .asks
                                .into_iter()
                                .take(MAX_ASKS.0)
                                .filter(|ask| {
                                    ask.len() <= MAX_ASKS.1
                                        && ask.bytes().all(|byte| byte.is_ascii_graphic())
                                })
                                .collect(),
                            file: version.file.and_then(WireFile::read),
                        })
                    })
                    .collect::<Result<_, _>>()?;
                Ok(IndexPlugin {
                    id,
                    publisher_key: PublicKey::from_hex(&plugin.publisher_key)
                        .ok_or(RegistryError::Malformed)?,
                    revoked: plugin.revoked,
                    versions,
                })
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            sequence: wire.sequence,
            expires: wire.expires,
            folders: wire.version == 1,
            plugins,
            listings,
            accepted,
        })
    }

    /// The index's sequence number.
    #[must_use]
    pub const fn sequence(&self) -> u64 {
        self.sequence
    }

    /// When it expires, in seconds since 1970.
    #[must_use]
    pub const fn expires(&self) -> u64 {
        self.expires
    }

    /// What to remember so an older index is refused later.
    #[must_use]
    pub const fn accepted(&self) -> Accepted {
        self.accepted
    }

    /// Whether `version`, one this index lists, can be downloaded: neither
    /// it nor its `plugin` is withdrawn, and the index says where it is.
    #[must_use]
    pub const fn offers(&self, plugin: &IndexPlugin, version: &IndexVersion) -> bool {
        !plugin.revoked && !version.revoked && (self.folders || version.file.is_some())
    }

    /// Every plugin listed.
    #[must_use]
    pub fn plugins(&self) -> &[IndexPlugin] {
        &self.plugins
    }

    /// Every plugin listed, with what the index says of it to someone who
    /// browses.
    pub fn browsed(&self) -> impl Iterator<Item = (&IndexPlugin, &IndexListing)> {
        self.plugins.iter().zip(&self.listings)
    }

    /// Whether the index vouches for version `version` of `id` whose
    /// manifest hashes to `manifest_sha256`, signed by `key`.
    #[must_use]
    pub fn vouch(
        &self,
        id: &PluginId,
        version: PluginVersion,
        manifest_sha256: &[u8; 32],
        key: Option<PublicKey>,
    ) -> Vouch {
        let Some(plugin) = self.plugins.iter().find(|plugin| plugin.id == *id) else {
            return Vouch::Unlisted;
        };
        // Before the listing: a revocation also covers the versions and
        // manifests the index does not list.
        if self.is_revoked(id, version) {
            return Vouch::Revoked;
        }
        let listed = plugin
            .versions
            .iter()
            .any(|listed| listed.version == version && listed.manifest_sha256 == *manifest_sha256);
        if listed && key == Some(plugin.publisher_key) {
            Vouch::Listed
        } else {
            Vouch::Unlisted
        }
    }

    /// Whether `version` of `id` is revoked, whatever its manifest: what
    /// [`Self::vouch`] refuses, and what a refresh checks against
    /// installed plugins.
    #[must_use]
    pub fn is_revoked(&self, id: &PluginId, version: PluginVersion) -> bool {
        self.plugins
            .iter()
            .find(|plugin| plugin.id == *id)
            .is_some_and(|plugin| {
                plugin.revoked
                    || plugin
                        .versions
                        .iter()
                        .any(|listed| listed.version == version && listed.revoked)
            })
    }
}

/// Write an index's bytes, for a registry's tooling and for tests.
#[must_use]
pub fn encode_index(sequence: u64, expires: u64, plugins: &[IndexPlugin]) -> Vec<u8> {
    let silent = IndexListing::default();
    encode(
        sequence,
        expires,
        plugins.iter().map(|plugin| (plugin, &silent)),
    )
}

/// [`encode_index`] with what the index says of each plugin.
#[must_use]
pub fn encode_listed_index(
    sequence: u64,
    expires: u64,
    plugins: &[(IndexPlugin, IndexListing)],
) -> Vec<u8> {
    encode(
        sequence,
        expires,
        plugins.iter().map(|(plugin, listing)| (plugin, listing)),
    )
}

fn encode<'a>(
    sequence: u64,
    expires: u64,
    plugins: impl Iterator<Item = (&'a IndexPlugin, &'a IndexListing)>,
) -> Vec<u8> {
    let said = |text: &str| (!text.is_empty()).then(|| text.to_owned());
    let mut files = false;
    let plugins = plugins
        .map(|(plugin, listing)| WirePlugin {
            id: plugin.id.as_str().to_owned(),
            publisher_key: plugin.publisher_key.to_hex(),
            revoked: plugin.revoked,
            name: said(&listing.name),
            publisher: said(&listing.publisher),
            summary: said(&listing.summary),
            local_summary: listing.local_summary.clone(),
            category: listing.category.and_then(|category| {
                CATEGORY_WORDS
                    .iter()
                    .find_map(|(known, word)| (*known == category).then(|| (*word).to_owned()))
            }),
            versions: plugin
                .versions
                .iter()
                .map(|version| {
                    files |= version.file.is_some();
                    WireVersion {
                        version: version.version.to_string(),
                        manifest_sha256: hex(&version.manifest_sha256),
                        revoked: version.revoked,
                        asks: version.asks.clone(),
                        file: version.file.as_ref().map(WireFile::of),
                    }
                })
                .collect(),
        })
        .collect();
    let wire = Wire {
        format: INDEX_FORMAT.to_owned(),
        // A mirror stays readable by the builds that know version 1 only.
        version: if files { INDEX_VERSION } else { 1 },
        sequence,
        expires,
        plugins,
    };
    // Strings, numbers and booleans only: serialising cannot fail.
    serde_json::to_vec_pretty(&wire).unwrap_or_default()
}

/// Where the index and the packages come from.
pub trait RegistrySource {
    /// The index's bytes and its signature's bytes.
    fn index(&self) -> Result<(Vec<u8>, Vec<u8>), RegistryError>;

    /// Put the package folder of version `version` of `id` at `into`, a
    /// folder that does not exist yet.
    fn package(
        &self,
        id: &PluginId,
        version: PluginVersion,
        into: &Path,
    ) -> Result<(), RegistryError>;

    /// Write `file` as the new file `into`. What was written is checked by
    /// the caller.
    fn file(&self, file: &ReleaseFile, into: &Path) -> Result<(), RegistryError> {
        let _ = (file, into);
        Err(RegistryError::Offline)
    }
}

/// A machine without network: every call is [`RegistryError::Offline`].
#[derive(Debug, Clone, Copy, Default)]
pub struct OfflineRegistry;

impl RegistrySource for OfflineRegistry {
    fn index(&self) -> Result<(Vec<u8>, Vec<u8>), RegistryError> {
        Err(RegistryError::Offline)
    }

    fn package(&self, _: &PluginId, _: PluginVersion, _: &Path) -> Result<(), RegistryError> {
        Err(RegistryError::Offline)
    }
}

/// A registry mirror in a folder: `index.json`, `index.sig`, and each
/// package folder at `packages/<id>/<version>/`. A missing folder reads as
/// offline.
#[derive(Debug, Clone)]
pub struct FolderRegistry {
    root: PathBuf,
}

impl FolderRegistry {
    /// The mirror at `root`.
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }
}

impl RegistrySource for FolderRegistry {
    fn index(&self) -> Result<(Vec<u8>, Vec<u8>), RegistryError> {
        let read = |name: &str| std::fs::read(self.root.join(name));
        match (read(INDEX_FILE_NAME), read(INDEX_SIGNATURE_FILE_NAME)) {
            (Ok(index), Ok(signature)) => Ok((index, signature)),
            _ => Err(RegistryError::Offline),
        }
    }

    fn package(
        &self,
        id: &PluginId,
        version: PluginVersion,
        into: &Path,
    ) -> Result<(), RegistryError> {
        let from = self
            .root
            .join("packages")
            .join(id.as_str())
            .join(version.to_string());
        if !from.is_dir() {
            return Err(RegistryError::Offline);
        }
        copy_tree(&from, into).map_err(|_| RegistryError::Storage)
    }
}

/// Copy the folder `from` to `into`, which must not exist. Links are not
/// followed: the package reader refuses them later.
fn copy_tree(from: &Path, into: &Path) -> std::io::Result<()> {
    std::fs::create_dir(into)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let target = into.join(entry.file_name());
        if kind.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signature::SigningKey;
    use crate::trust::Registry;

    const NOW: u64 = 1_800_000_000;

    fn registry_key() -> SigningKey {
        SigningKey::from_seed(&[1; 32])
    }

    fn publisher() -> SigningKey {
        SigningKey::from_seed(&[2; 32])
    }

    fn trust() -> TrustStore {
        TrustStore::new(
            Some(Registry {
                url: "https://plugins.example.org/".into(),
                keys: vec![registry_key().public_key()],
            }),
            Vec::new(),
        )
        .unwrap()
    }

    fn id() -> PluginId {
        PluginId::parse("org.example.notes").unwrap()
    }

    fn plugins(revoked_version: bool, revoked_plugin: bool) -> Vec<IndexPlugin> {
        vec![IndexPlugin {
            id: id(),
            publisher_key: publisher().public_key(),
            revoked: revoked_plugin,
            versions: vec![
                IndexVersion {
                    version: PluginVersion::new(1, 0, 0),
                    manifest_sha256: [0xaa; 32],
                    revoked: revoked_version,
                    asks: Vec::new(),
                    file: None,
                },
                IndexVersion {
                    version: PluginVersion::new(1, 1, 0),
                    manifest_sha256: [0xbb; 32],
                    revoked: false,
                    asks: Vec::new(),
                    file: None,
                },
            ],
        }]
    }

    fn signed(sequence: u64, expires: u64, plugins: &[IndexPlugin]) -> (Vec<u8>, Vec<u8>) {
        let bytes = encode_index(sequence, expires, plugins);
        let signature = registry_key().sign(Signed::Index, &bytes).encode().to_vec();
        (bytes, signature)
    }

    #[test]
    fn a_signed_fresh_index_is_accepted_and_vouches() {
        let (bytes, signature) = signed(5, NOW + 60, &plugins(false, false));
        let index = RegistryIndex::verify(&bytes, &signature, &trust(), NOW, None).unwrap();
        assert_eq!(index.sequence(), 5);
        assert_eq!(index.expires(), NOW + 60);
        assert_eq!(index.plugins().len(), 1);
        let key = Some(publisher().public_key());
        let v1 = PluginVersion::new(1, 0, 0);
        assert_eq!(index.vouch(&id(), v1, &[0xaa; 32], key), Vouch::Listed);
        // Another manifest, another key, another plugin: not vouched for.
        assert_eq!(index.vouch(&id(), v1, &[0xbb; 32], key), Vouch::Unlisted);
        assert_eq!(
            index.vouch(&id(), v1, &[0xaa; 32], Some(registry_key().public_key())),
            Vouch::Unlisted
        );
        assert_eq!(index.vouch(&id(), v1, &[0xaa; 32], None), Vouch::Unlisted);
        let other = PluginId::parse("org.example.other").unwrap();
        assert_eq!(index.vouch(&other, v1, &[0xaa; 32], key), Vouch::Unlisted);
        assert!(!index.is_revoked(&id(), v1));
    }

    #[test]
    fn an_index_says_what_a_plugin_is_and_a_silent_one_says_nothing() {
        let notes = IndexListing {
            name: "Notes".into(),
            publisher: "Example".into(),
            summary: "Notes beside the preview.".into(),
            local_summary: [("fr".to_owned(), "Des notes.".to_owned())].into(),
            category: Some(PluginCategory::Widget),
        };
        let listed = [(plugins(false, false).remove(0), notes.clone())];
        let read = |bytes: &[u8]| {
            let signature = registry_key().sign(Signed::Index, bytes).encode();
            RegistryIndex::verify(bytes, &signature, &trust(), NOW, None)
        };
        let bytes = encode_listed_index(1, NOW + 60, &listed);
        let index = read(&bytes).unwrap();
        let said: Vec<_> = index.browsed().collect();
        assert_eq!(said, [(&listed[0].0, &listed[0].1)]);
        let silent = encode_index(1, NOW + 60, &plugins(false, false));
        let index = read(&silent).unwrap();
        assert_eq!(
            index.browsed().next().unwrap().1,
            &IndexListing::default(),
            "an index of before reads the same"
        );
        // An unknown category is none; texts are held to their limits.
        let text = String::from_utf8(bytes).unwrap();
        let odd = text.replace("\"widget\"", "\"hologram\"");
        assert_ne!(odd, text);
        let index = read(odd.as_bytes()).unwrap();
        assert_eq!(index.browsed().next().unwrap().1.category, None);
        for broken in ["a\\u0007b".to_owned(), "n".repeat(MAX_INDEX_NAME + 1)] {
            let odd = text.replace("\"Notes\"", &format!("\"{broken}\""));
            assert_eq!(read(odd.as_bytes()), Err(RegistryError::Malformed));
        }
    }

    /// What `server/registry.mjs` of the site signed, with a key of its test:
    /// the format the app reads is the one the site writes.
    #[test]
    fn the_list_the_site_signs_is_read_with_what_a_later_site_adds() {
        let files = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/site");
        let read = |name: &str| std::fs::read(files.join(name)).unwrap();
        let trust = TrustStore::new(
            Some(Registry {
                url: "https://plugins.example.org/".into(),
                keys: vec![SigningKey::from_seed(&[7; 32]).public_key()],
            }),
            Vec::new(),
        )
        .unwrap();
        let (bytes, signature) = (read("index.json"), read("index.sig"));
        let index = RegistryIndex::verify(&bytes, &signature, &trust, NOW, None).unwrap();
        let [notes, later] = index.plugins() else {
            panic!("two plugins")
        };
        let version = &notes.versions[0];
        assert!(index.offers(notes, version));
        let file = version.file.as_ref().unwrap();
        assert!(file.is(&files.join("notes.orplugin")));
        assert!(!file.is(&files.join("index.json")));
        let said = index.browsed().next().unwrap().1;
        assert_eq!(said.local_summary["fr"], "Garde des notes.");
        // No file: still vouched for where it is installed, not offered.
        assert_eq!(later.versions[0].asks, ["notify", "see-the-future"]);
        assert!(!index.offers(later, &later.versions[0]));
        let vouch = |version: &IndexVersion| {
            index.vouch(
                &later.id,
                version.version,
                &version.manifest_sha256,
                Some(later.publisher_key),
            )
        };
        assert_eq!(vouch(&later.versions[0]), Vouch::Listed);
        assert_eq!(vouch(&later.versions[1]), Vouch::Revoked);
        // A field of a later site is passed over.
        let text = String::from_utf8(bytes).unwrap();
        let more = text.replacen("\"plugins\"", "\"news\":[1],\"plugins\"", 1);
        let signature = SigningKey::from_seed(&[7; 32])
            .sign(Signed::Index, more.as_bytes())
            .encode();
        assert!(RegistryIndex::verify(more.as_bytes(), &signature, &trust, NOW, None).is_ok());
    }

    #[test]
    fn a_package_is_only_taken_from_a_plain_https_address() {
        let file = |url: &str, size| {
            WireFile {
                url: url.to_owned(),
                size,
                sha256: hex(&[1; 32]),
            }
            .read()
        };
        assert!(file("https://github.com/a/b/c.orplugin", 10).is_some());
        assert_eq!(file("http://github.com/a", 10), None);
        assert_eq!(file("https://github.com/a b", 10), None);
        assert_eq!(file("https://github.com/a", MAX_FILE_BYTES + 1), None);
    }

    #[test]
    fn revocation_wins_over_the_publisher_key() {
        let key = Some(publisher().public_key());
        let v1 = PluginVersion::new(1, 0, 0);
        let v11 = PluginVersion::new(1, 1, 0);
        let (bytes, signature) = signed(5, NOW + 60, &plugins(true, false));
        let index = RegistryIndex::verify(&bytes, &signature, &trust(), NOW, None).unwrap();
        assert_eq!(index.vouch(&id(), v1, &[0xaa; 32], key), Vouch::Revoked);
        assert_eq!(index.vouch(&id(), v11, &[0xbb; 32], key), Vouch::Listed);
        assert!(index.is_revoked(&id(), v1));
        assert!(!index.is_revoked(&id(), v11));
        let (bytes, signature) = signed(6, NOW + 60, &plugins(false, true));
        let index = RegistryIndex::verify(&bytes, &signature, &trust(), NOW, None).unwrap();
        assert_eq!(index.vouch(&id(), v11, &[0xbb; 32], key), Vouch::Revoked);
        assert!(index.is_revoked(&id(), v11));
    }

    #[test]
    fn a_revocation_covers_versions_and_manifests_the_index_does_not_list() {
        let key = Some(publisher().public_key());
        let v1 = PluginVersion::new(1, 0, 0);
        let unlisted = PluginVersion::new(1, 0, 1);
        // The whole plugin: any version, any manifest.
        let (bytes, signature) = signed(5, NOW + 60, &plugins(false, true));
        let index = RegistryIndex::verify(&bytes, &signature, &trust(), NOW, None).unwrap();
        assert_eq!(
            index.vouch(&id(), unlisted, &[0xcc; 32], key),
            Vouch::Revoked
        );
        assert_eq!(index.vouch(&id(), v1, &[0xcc; 32], key), Vouch::Revoked);
        // One version: that version, whatever its manifest.
        let (bytes, signature) = signed(6, NOW + 60, &plugins(true, false));
        let index = RegistryIndex::verify(&bytes, &signature, &trust(), NOW, None).unwrap();
        assert_eq!(index.vouch(&id(), v1, &[0xcc; 32], key), Vouch::Revoked);
        assert_eq!(
            index.vouch(&id(), unlisted, &[0xcc; 32], key),
            Vouch::Unlisted
        );
    }

    #[test]
    fn an_old_expired_or_foreign_index_is_refused() {
        let (bytes, signature) = signed(5, NOW + 60, &plugins(false, false));
        let accepted = RegistryIndex::verify(&bytes, &signature, &trust(), NOW, None)
            .unwrap()
            .accepted();
        // The same index again is fine; an older or a different one with
        // the same sequence is a replay.
        assert!(RegistryIndex::verify(&bytes, &signature, &trust(), NOW, Some(accepted)).is_ok());
        let (older, older_signature) = signed(4, NOW + 60, &plugins(false, false));
        assert_eq!(
            RegistryIndex::verify(&older, &older_signature, &trust(), NOW, Some(accepted)),
            Err(RegistryError::Replayed)
        );
        let (same, same_signature) = signed(5, NOW + 61, &plugins(false, false));
        assert_eq!(
            RegistryIndex::verify(&same, &same_signature, &trust(), NOW, Some(accepted)),
            Err(RegistryError::Replayed)
        );
        let (newer, newer_signature) = signed(6, NOW + 60, &plugins(false, false));
        assert!(
            RegistryIndex::verify(&newer, &newer_signature, &trust(), NOW, Some(accepted)).is_ok()
        );
        assert_eq!(
            RegistryIndex::verify(&bytes, &signature, &trust(), NOW + 60, None),
            Err(RegistryError::Expired)
        );
        // Signed by a key the store does not give the registry scope.
        let foreign = publisher().sign(Signed::Index, &bytes).encode();
        assert_eq!(
            RegistryIndex::verify(&bytes, &foreign, &trust(), NOW, None),
            Err(RegistryError::Untrusted)
        );
        // Signed as a manifest: another context.
        let manifest = registry_key().sign(Signed::Manifest, &bytes).encode();
        assert_eq!(
            RegistryIndex::verify(&bytes, &manifest, &trust(), NOW, None),
            Err(RegistryError::Untrusted)
        );
        let mut changed = bytes.clone();
        changed.push(b' ');
        assert_eq!(
            RegistryIndex::verify(&changed, &signature, &trust(), NOW, None),
            Err(RegistryError::Untrusted)
        );
        assert_eq!(
            RegistryIndex::verify(&bytes, &signature, &TrustStore::default(), NOW, None),
            Err(RegistryError::NoRegistry)
        );
    }

    #[test]
    fn a_malformed_index_is_refused_even_when_signed() {
        let k = publisher().public_key().to_hex();
        let h = hex(&[0xaa; 32]);
        let cases: Vec<(String, RegistryError)> = vec![
            (
                r#"{"format":"x","version":1,"sequence":1,"expires":9999999999,"plugins":[]}"#
                    .into(),
                RegistryError::Malformed,
            ),
            (
                r#"{"format":"openrecord.plugin-index","version":3,"sequence":1,"expires":9999999999,"plugins":[]}"#
                    .into(),
                RegistryError::Newer,
            ),
            (
                format!(
                    r#"{{"format":"openrecord.plugin-index","version":1,"sequence":1,"expires":9999999999,"plugins":[{{"id":"org.a.b","publisher_key":"{k}","versions":[]}},{{"id":"org.a.b","publisher_key":"{k}","versions":[]}}]}}"#
                ),
                RegistryError::Malformed,
            ),
            (
                format!(
                    r#"{{"format":"openrecord.plugin-index","version":1,"sequence":1,"expires":9999999999,"plugins":[{{"id":"org.a.b","publisher_key":"{k}","versions":[{{"version":"1.0.0","manifest_sha256":"{h}"}},{{"version":"1.0.0","manifest_sha256":"{h}"}}]}}]}}"#
                ),
                RegistryError::Malformed,
            ),
            (
                format!(
                    r#"{{"format":"openrecord.plugin-index","version":1,"sequence":1,"expires":9999999999,"plugins":[{{"id":"Bad","publisher_key":"{k}","versions":[]}}]}}"#
                ),
                RegistryError::Malformed,
            ),
        ];
        for (text, expected) in cases {
            let signature = registry_key().sign(Signed::Index, text.as_bytes()).encode();
            assert_eq!(
                RegistryIndex::verify(text.as_bytes(), &signature, &trust(), NOW, None),
                Err(expected),
                "{text}"
            );
        }
    }

    #[test]
    fn offline_sources_fail_as_offline() {
        let v1 = PluginVersion::new(1, 0, 0);
        let into = Path::new(env!("CARGO_MANIFEST_DIR")).join("never-created");
        assert_eq!(OfflineRegistry.index(), Err(RegistryError::Offline));
        assert_eq!(
            OfflineRegistry.package(&id(), v1, &into),
            Err(RegistryError::Offline)
        );
        let missing = FolderRegistry::new(into.clone());
        assert_eq!(missing.index(), Err(RegistryError::Offline));
        assert_eq!(
            missing.package(&id(), v1, &into),
            Err(RegistryError::Offline)
        );
        assert!(!into.exists());
    }
}
