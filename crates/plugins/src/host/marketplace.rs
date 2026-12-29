//! The registry as the Marketplace browses it (ADR-0320): what the last
//! index accepted offers, and a package downloaded for the user to be
//! shown, as [`PluginRegistryPort`] over a [`PackageHost`].

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use openrecord_application::ports::plugin_registry::{
    PluginRegistryError, PluginRegistryPort, RegistryListing, RegistryShelf,
};
use openrecord_domain::plugin::{PluginId, PluginVersion};

use super::PackageHost;
use crate::registry::{RegistryError, RegistryIndex, RegistrySource};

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
    /// staging, in place of the one before it, and give that folder. The
    /// last index accepted must not have expired and must list it, not
    /// revoked. Nothing is checked beyond the format here:
    /// [`inspect`](openrecord_application::ports::plugin_host::PluginHostPort::inspect)
    /// checks the folder. On an error nothing is left behind.
    pub fn download(
        &self,
        source: &dyn RegistrySource,
        id: &PluginId,
        version: PluginVersion,
    ) -> Result<PathBuf, RegistryError> {
        self.offered(id, version)?;
        let folder = self
            .config
            .data_dir
            .join(super::layout::STAGING_DIR)
            .join(DOWNLOAD);
        if folder.exists() {
            fs::remove_dir_all(&folder).map_err(|_| RegistryError::Storage)?;
        }
        if let Err(error) = source.package(id, version, &folder) {
            let _ = fs::remove_dir_all(&folder);
            return Err(error);
        }
        Ok(folder)
    }

    /// Whether the last index accepted offers version `version` of `id`
    /// now.
    pub(super) fn offered(
        &self,
        id: &PluginId,
        version: PluginVersion,
    ) -> Result<(), RegistryError> {
        let inner = self.lock();
        let index = inner.index.as_ref().ok_or(RegistryError::NoRegistry)?;
        if index.expires() <= (self.config.clock)() {
            return Err(RegistryError::Expired);
        }
        let listed = index.plugins().iter().any(|plugin| {
            plugin.id == *id
                && !plugin.revoked
                && plugin
                    .versions
                    .iter()
                    .any(|listed| listed.version == version && !listed.revoked)
        });
        if listed {
            Ok(())
        } else {
            Err(RegistryError::NotListed)
        }
    }
}

/// What `index` offers at `now`: the newest version of each plugin that is
/// not withdrawn.
fn shelf_of(index: &RegistryIndex, now: u64) -> RegistryShelf {
    let listings = index
        .browsed()
        .filter(|(plugin, _)| !plugin.revoked)
        .filter_map(|(plugin, said)| {
            let version = plugin
                .versions
                .iter()
                .filter(|version| !version.revoked)
                .map(|version| version.version)
                .max()?;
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
                category: said.category,
                version,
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

const fn port_error(error: RegistryError) -> PluginRegistryError {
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
