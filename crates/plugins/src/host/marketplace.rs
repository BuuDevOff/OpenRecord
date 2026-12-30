//! The registry as the Marketplace browses it (ADR-0320): what the last
//! index accepted offers, and a package downloaded for the user to be
//! shown, as [`PluginRegistryPort`] over a [`PackageHost`].

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use openrecord_application::ports::plugin_host::PluginHostError;
use openrecord_application::ports::plugin_registry::{
    AskedPermission, PluginRegistryError, PluginRegistryPort, RegistryListing, RegistryShelf,
};
use openrecord_domain::plugin::{PluginId, PluginVersion};

use super::PackageHost;
use crate::manifest::wire::{capability_from_text, STORAGE};
use crate::package;
use crate::package::archive::EXTENSION;
use crate::registry::{IndexVersion, RegistryError, RegistryIndex, RegistrySource, ReleaseFile};

/// The folder of staging that holds the package downloaded last.
const DOWNLOAD: &str = "download";

impl PackageHost {
    /// What the last index accepted offers; `None` before the first.
    #[must_use]
    pub fn shelf(&self) -> Option<RegistryShelf> {
        let now = (self.config.clock)();
        self.lock().index.as_ref().map(|index| shelf_of(index, now))
    }

    /// Whether the last index accepted withdraws version `version` of `id`.
    #[must_use]
    pub fn is_withdrawn(&self, id: &PluginId, version: PluginVersion) -> bool {
        self.lock()
            .index
            .as_ref()
            .is_some_and(|index| index.is_revoked(id, version))
    }

    /// Download version `version` of `id` from `source` into a folder of
    /// staging, in place of the one before it, and give that folder, or the
    /// package in one file when the index says where it is. The
    /// last index accepted must not have expired and must list it, not
    /// revoked, and must vouch for what was downloaded. The rest is not
    /// checked here:
    /// [`inspect`](openrecord_application::ports::plugin_host::PluginHostPort::inspect)
    /// checks the package. On an error nothing is left behind.
    pub fn download(
        &self,
        source: &dyn RegistrySource,
        id: &PluginId,
        version: PluginVersion,
    ) -> Result<PathBuf, RegistryError> {
        let file = self.offered(id, version)?;
        let folder = self.free_download()?;
        let given = match file {
            None => source
                .package(id, version, &folder)
                .map(|()| folder.clone()),
            Some(file) => take(source, &file, &folder),
        }
        .and_then(|package| self.vouched(&package, id, version).map(|()| package));
        if given.is_err() {
            let _ = fs::remove_dir_all(&folder);
        }
        given
    }

    /// Download `file`, which the user added themself, as [`Self::download`]
    /// does one of the registry. Nobody need vouch for it.
    pub fn download_file(
        &self,
        source: &dyn RegistrySource,
        file: &ReleaseFile,
    ) -> Result<PathBuf, RegistryError> {
        let folder = self.free_download()?;
        let given = take(source, file, &folder);
        if given.is_err() {
            let _ = fs::remove_dir_all(&folder);
        }
        given
    }

    /// The folder of the package downloaded last, which goes.
    fn free_download(&self) -> Result<PathBuf, RegistryError> {
        let folder = self
            .config
            .data_dir
            .join(super::layout::STAGING_DIR)
            .join(DOWNLOAD);
        if folder.exists() {
            fs::remove_dir_all(&folder).map_err(|_| RegistryError::Storage)?;
        }
        Ok(folder)
    }

    /// Whether the package at `package`, downloaded from the registry, is
    /// version `version` of `id`, and vouched for. One this build cannot run
    /// passes: [`inspect`](openrecord_application::ports::plugin_host::PluginHostPort::inspect)
    /// says why to the user.
    fn vouched(
        &self,
        package: &Path,
        id: &PluginId,
        version: PluginVersion,
    ) -> Result<(), RegistryError> {
        let index = self.index_for_new();
        match package::glance(package, &self.checks_with(index.as_ref())) {
            Ok(checked) => {
                let manifest = checked.file.manifest();
                (manifest.id == *id && manifest.version == version)
                    .then_some(())
                    .ok_or(RegistryError::Malformed)
            }
            Err(error) => match error.host_error() {
                PluginHostError::Untrusted
                | PluginHostError::Unsigned
                | PluginHostError::Invalid => Err(RegistryError::Malformed),
                _ => Ok(()),
            },
        }
    }

    /// The file of version `version` of `id`, if the last index accepted
    /// offers it now; `None` when it is in a folder of the registry.
    pub(super) fn offered(
        &self,
        id: &PluginId,
        version: PluginVersion,
    ) -> Result<Option<ReleaseFile>, RegistryError> {
        let inner = self.lock();
        let index = inner.index.as_ref().ok_or(RegistryError::NoRegistry)?;
        if index.expires() <= (self.config.clock)() {
            return Err(RegistryError::Expired);
        }
        index
            .plugins()
            .iter()
            .filter(|plugin| plugin.id == *id)
            .find_map(|plugin| {
                let listed = |listed: &&IndexVersion| {
                    listed.version == version && index.offers(plugin, listed)
                };
                plugin.versions.iter().find(listed)
            })
            .map(|listed| listed.file.clone())
            .ok_or(RegistryError::NotListed)
    }
}

/// Download `file` from `source` into the new folder `folder`, and check
/// that it is the one meant.
fn take(
    source: &dyn RegistrySource,
    file: &ReleaseFile,
    folder: &Path,
) -> Result<PathBuf, RegistryError> {
    fs::create_dir_all(folder).map_err(|_| RegistryError::Storage)?;
    let path = folder.join(format!("package.{EXTENSION}"));
    source.file(file, &path)?;
    if file.is(&path) {
        Ok(path)
    } else {
        Err(RegistryError::Malformed)
    }
}

/// The permission a list writes `word`: a name this build knows, the bare
/// word for storage, whose size the package says, or a word of later.
pub(crate) fn asked(word: &str) -> AskedPermission {
    match capability_from_text(word) {
        Some(capability) => AskedPermission::Known(capability),
        None if word == STORAGE => AskedPermission::Storage,
        None => AskedPermission::Unknown(word.to_owned()),
    }
}

/// What `index` offers at `now`: the newest version of each plugin that is
/// not withdrawn.
fn shelf_of(index: &RegistryIndex, now: u64) -> RegistryShelf {
    let listings = index
        .browsed()
        .filter_map(|(plugin, said)| {
            let version = plugin
                .versions
                .iter()
                .filter(|version| index.offers(plugin, version))
                .max_by_key(|version| version.version)?;
            let name = if said.name.is_empty() {
                plugin.id.as_str()
            } else {
                &said.name
            };
            Some(RegistryListing {
                id: plugin.id.clone(),
                name: name.to_owned(),
                publisher: said.publisher.clone(),
                summary: said.summary.clone(),
                local_summary: said.local_summary.clone(),
                category: said.category,
                version: version.version,
                asks: version.asks.iter().map(|ask| asked(ask)).collect(),
            })
        })
        .collect();
    RegistryShelf {
        listings,
        expired: index.expires() <= now,
    }
}

/// [`PluginRegistryPort`] over a host, its registry read from `S`.
#[derive(Debug)]
pub struct HostRegistry<S> {
    host: Arc<PackageHost>,
    source: S,
}

impl<S: RegistrySource> HostRegistry<S> {
    /// The registry `source` for `host`. Reads nothing.
    #[must_use]
    pub const fn new(host: Arc<PackageHost>, source: S) -> Self {
        Self { host, source }
    }
}

impl<S: RegistrySource + Send + Sync> PluginRegistryPort for HostRegistry<S> {
    fn shelf(&self) -> Option<RegistryShelf> {
        self.host.shelf()
    }

    fn is_withdrawn(&self, id: &PluginId, version: PluginVersion) -> bool {
        self.host.is_withdrawn(id, version)
    }

    fn refresh(&self) -> Result<Vec<PluginId>, PluginRegistryError> {
        self.host.refresh_registry(&self.source).map_err(port_error)
    }

    fn download(
        &self,
        id: &PluginId,
        version: PluginVersion,
    ) -> Result<PathBuf, PluginRegistryError> {
        self.host
            .download(&self.source, id, version)
            .map_err(port_error)
    }
}

pub(crate) const fn port_error(error: RegistryError) -> PluginRegistryError {
    match error {
        RegistryError::Offline => PluginRegistryError::Offline,
        RegistryError::NoRegistry => PluginRegistryError::NotSetUp,
        RegistryError::Untrusted => PluginRegistryError::Untrusted,
        RegistryError::Malformed => PluginRegistryError::Unreadable,
        RegistryError::Newer => PluginRegistryError::NewerFormat,
        RegistryError::Expired | RegistryError::Replayed => PluginRegistryError::OutOfDate,
        RegistryError::NotListed => PluginRegistryError::NotOffered,
        RegistryError::Storage => PluginRegistryError::Storage,
    }
}
