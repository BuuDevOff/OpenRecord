//! What the registry's last list says of the plugins installed
//! (ADR-0346): which have a newer version, and which version it withdrew.
//! Read from memory: nothing is fetched, installed or turned off here. A
//! withdrawn plugin is turned off as the list is accepted
//! ([`PluginRegistryPort::refresh`]).

use openrecord_domain::plugin::{PluginId, PluginVersion};

use super::plugin_shelf::{standing, Standing};
use crate::ports::plugin_host::InstalledPlugin;
use crate::ports::plugin_registry::PluginRegistryPort;

/// What the list says of one installed plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginNews {
    /// The plugin.
    pub id: PluginId,
    /// Its name, as installed.
    pub name: String,
    /// The version installed.
    pub installed: PluginVersion,
    /// The registry withdrew the version installed.
    pub withdrawn: bool,
    /// The newer version offered, if any; never one withdrawn.
    pub update: Option<PluginVersion>,
}

/// What the last list accepted says of the plugins installed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RegistryNews {
    /// Each plugin it has news of: those withdrawn first, then by name.
    pub plugins: Vec<PluginNews>,
    /// The list is out of date: nothing is downloaded until it is read
    /// again.
    pub expired: bool,
}

/// What `registry` says of `installed`; `None` before its first list.
#[must_use]
pub fn news(
    registry: &dyn PluginRegistryPort,
    installed: &[InstalledPlugin],
) -> Option<RegistryNews> {
    let shelf = registry.shelf()?;
    let mut plugins: Vec<PluginNews> = installed
        .iter()
        .map(|plugin| {
            let manifest = &plugin.manifest;
            PluginNews {
                id: manifest.id.clone(),
                name: manifest.name.clone(),
                installed: manifest.version,
                withdrawn: registry.is_withdrawn(&manifest.id, manifest.version),
                update: shelf
                    .listings
                    .iter()
                    .find(|listing| listing.id == manifest.id)
                    .filter(|listing| {
                        matches!(standing(listing, installed), Standing::Update { .. })
                    })
                    .map(|listing| listing.version),
            }
        })
        .filter(|news| news.withdrawn || news.update.is_some())
        .collect();
    plugins.sort_by_key(|news| {
        (
            !news.withdrawn,
            news.name.to_lowercase(),
            news.id.to_string(),
        )
    });
    Some(RegistryNews {
        plugins,
        expired: shelf.expired,
    })
}

#[cfg(test)]
mod tests {
    use openrecord_domain::plugin::{PluginKind, PluginLimits, PluginManifest, VersionRange};

    use super::*;
    use crate::ports::plugin_host::PluginStatus;
    use crate::ports::plugin_registry::{RegistryListing, RegistryShelf};
    use crate::stand_ins::InMemoryPluginRegistry;

    fn id(name: &str) -> PluginId {
        PluginId::parse(&format!("org.example.{}", name.to_lowercase())).unwrap()
    }

    fn v(minor: u32) -> PluginVersion {
        PluginVersion::new(1, minor, 0)
    }

    fn installed(name: &str, minor: u32) -> InstalledPlugin {
        InstalledPlugin {
            manifest: PluginManifest {
                id: id(name),
                name: name.into(),
                version: v(minor),
                publisher: "Example".into(),
                license: "MIT".into(),
                kind: PluginKind::Component,
                host_api: VersionRange::compatible_with(v(0)),
                capabilities: Vec::new(),
                limits: PluginLimits::DEFAULT,
            },
            granted: Vec::new(),
            previous: None,
            status: PluginStatus::Disabled,
        }
    }

    fn listing(name: &str, minor: u32) -> RegistryListing {
        RegistryListing {
            id: id(name),
            name: format!("{name} in the list"),
            publisher: String::new(),
            summary: String::new(),
            category: None,
            version: v(minor),
            local_summary: std::collections::BTreeMap::new(),
            asks: Vec::new(),
        }
    }

    #[test]
    fn updates_and_withdrawals_are_told_and_nothing_else() {
        let registry = InMemoryPluginRegistry::default();
        let plugins = [
            installed("notes", 1),
            installed("Clock", 1),
            installed("Reverb", 1),
            installed("Gone", 1),
            installed("Current", 2),
            installed("Newer", 3),
            installed("Unlisted", 1),
        ];
        assert_eq!(news(&registry, &plugins), None, "no list read yet");
        registry.set_shelf(RegistryShelf {
            listings: vec![
                listing("notes", 2),
                listing("Clock", 2),
                listing("Reverb", 2),
                listing("Current", 2),
                listing("Newer", 2),
                listing("Elsewhere", 2),
            ],
            expired: true,
        });
        registry.withdraw(&id("Reverb"), v(1));
        registry.withdraw(&id("Gone"), v(1));
        // Not the version installed.
        registry.withdraw(&id("Current"), v(1));
        let said = news(&registry, &plugins).unwrap();
        assert!(said.expired);
        let told: Vec<_> = said
            .plugins
            .iter()
            .map(|news| {
                (
                    news.name.as_str(),
                    news.installed,
                    news.withdrawn,
                    news.update,
                )
            })
            .collect();
        assert_eq!(
            told,
            [
                ("Gone", v(1), true, None),
                ("Reverb", v(1), true, Some(v(2))),
                ("Clock", v(1), false, Some(v(2))),
                ("notes", v(1), false, Some(v(2))),
            ]
        );
        let calls = registry.calls();
        assert_eq!((calls.refreshes, calls.downloads.len()), (0, 0));
        assert_eq!(
            news(&registry, &[]),
            Some(RegistryNews {
                plugins: Vec::new(),
                expired: true
            })
        );
    }
}
