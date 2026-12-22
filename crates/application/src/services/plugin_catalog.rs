//! Plugin catalog (ADR-0064): the use case behind the installed plugins
//! list and the install, update and enable flows.
//!
//! The catalog checks a manifest itself before the host acts on it, even
//! though the host checks it too: [`PluginManifest::validate`], then the
//! manifest's host API range against this host's version. It installs
//! only with grants that cover every capability the plugin asks for, and
//! enables only a plugin whose grants still cover them. Nothing is loaded
//! implicitly: listing, reviewing and installing never enable a plugin; a
//! new plugin is installed disabled and runs only after
//! [`PluginCatalog::enable`], which follows a user action.
//!
//! Every call reaches the host synchronously: call the catalog from a
//! background executor. What running plugins do that the user is told
//! ([`PluginEvents`]) comes through the catalog too, from the host's
//! adapter.

mod events;
mod install;

pub use events::{PluginEvent, PluginEventKind, PluginEvents, EVENTS_KEPT};
pub use install::{is_on, InstallChange, PlanError, PlannedInstall};

use std::fmt;
use std::path::Path;
use std::sync::Arc;

use openrecord_domain::plugin::{Capability, PluginId, PluginManifest, PluginVersion};

use crate::ports::plugin_host::{
    InstalledPlugin, PackageReview, PluginHostError, PluginHostPort, PluginStatus,
};

/// Lists, installs and enables plugins through the host.
pub struct PluginCatalog {
    host: Arc<dyn PluginHostPort>,
    host_api: PluginVersion,
    events: Arc<PluginEvents>,
}

impl fmt::Debug for PluginCatalog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PluginCatalog")
            .field("host_api", &self.host_api)
            .finish_non_exhaustive()
    }
}

impl PluginCatalog {
    /// A catalog over `host`, for a host that provides plugin API version
    /// `host_api`.
    #[must_use]
    pub fn new(host: Arc<dyn PluginHostPort>, host_api: PluginVersion) -> Self {
        Self {
            host,
            host_api,
            events: Arc::new(PluginEvents::default()),
        }
    }

    /// The same catalog, whose running plugins' events the host's adapter
    /// pushes to `events`.
    #[must_use]
    pub fn with_events(self, events: Arc<PluginEvents>) -> Self {
        Self { events, ..self }
    }

    /// What running plugins did that the user is told, and the count of
    /// their state changes.
    #[must_use]
    pub fn events(&self) -> &Arc<PluginEvents> {
        &self.events
    }

    /// The plugin API version this host provides.
    #[must_use]
    pub fn host_api(&self) -> PluginVersion {
        self.host_api
    }

    /// Every installed plugin with its status, faults included, but for
    /// those of [`PluginCatalog::unreadable`]. Loads nothing.
    pub fn installed(&self) -> Result<Vec<InstalledPlugin>, PluginHostError> {
        self.host.installed()
    }

    /// The installed plugins whose files can no longer be read, by their
    /// identifiers: each can be installed again or uninstalled.
    #[must_use]
    pub fn unreadable(&self) -> Vec<PluginId> {
        self.host.unreadable()
    }

    /// Whether `manifest` may run on this host: [`PluginHostError::Invalid`]
    /// when it breaks a rule, [`PluginHostError::Incompatible`] when its
    /// host API range does not contain this host's version.
    pub fn check(&self, manifest: &PluginManifest) -> Result<(), PluginHostError> {
        manifest.validate().map_err(|_| PluginHostError::Invalid)?;
        if !manifest.host_api.contains(self.host_api) {
            return Err(PluginHostError::Incompatible);
        }
        Ok(())
    }

    /// Have the host verify and stage `package`, then check its manifest.
    /// Installs nothing.
    pub fn review(&self, package: &Path) -> Result<PackageReview, PluginHostError> {
        let review = self.host.review(package)?;
        if let Err(error) = self.check(&review.manifest) {
            self.host.discard(review.staged);
            return Err(error);
        }
        Ok(review)
    }

    /// What the user must consent to before `review` is installed: the
    /// capabilities an update adds to the installed version, when the
    /// installed version's grants still cover it; otherwise every
    /// capability, since consent is all or nothing (a new plugin, or one
    /// whose grant was revoked).
    pub fn consent_needed(
        &self,
        review: &PackageReview,
    ) -> Result<Vec<Capability>, PluginHostError> {
        let installed = self.host.installed()?;
        Ok(
            match installed
                .iter()
                .find(|plugin| plugin.manifest.id == review.manifest.id)
            {
                Some(current) if current.manifest.consent_covers(&current.granted) => {
                    review.manifest.added_since(&current.manifest)
                }
                _ => review.manifest.capabilities.clone(),
            },
        )
    }

    /// Install or update from `review` with the capabilities the user
    /// `granted`. Refused before the host is called when the manifest is
    /// invalid or incompatible, or when `granted` does not cover every
    /// capability it asks for. Never enables: a new plugin stays disabled.
    pub fn install(
        &self,
        review: PackageReview,
        granted: &[Capability],
    ) -> Result<InstalledPlugin, PluginHostError> {
        self.check(&review.manifest)?;
        if !review.manifest.consent_covers(granted) {
            return Err(PluginHostError::NotGranted);
        }
        self.host.install(review, granted)
    }

    /// Enable the installed plugin `id`, after a user action. Refused
    /// before the host is called unless its manifest is still valid and
    /// compatible with this host and its grants cover every capability it
    /// asks for.
    pub fn enable(&self, id: &PluginId) -> Result<(), PluginHostError> {
        let plugin = self.find(id)?;
        self.check(&plugin.manifest)?;
        if !plugin.manifest.consent_covers(&plugin.granted) {
            return Err(PluginHostError::NotGranted);
        }
        self.host.set_enabled(id, true)
    }

    /// Disable the plugin `id`: the host unloads it.
    pub fn disable(&self, id: &PluginId) -> Result<(), PluginHostError> {
        self.host.set_enabled(id, false)
    }

    /// Switch the plugin `id` back to its previous version. The previous
    /// version is checked like any other: when its manifest is invalid or
    /// incompatible with this host, or when the grants do not cover it,
    /// the rollback stays, the plugin is disabled and the error says why.
    pub fn roll_back(&self, id: &PluginId) -> Result<InstalledPlugin, PluginHostError> {
        let plugin = self.host.roll_back(id)?;
        let checked = self.check(&plugin.manifest).and_then(|()| {
            if plugin.manifest.consent_covers(&plugin.granted) {
                Ok(())
            } else {
                Err(PluginHostError::NotGranted)
            }
        });
        if let Err(error) = checked {
            if plugin.status != PluginStatus::Disabled {
                self.host.set_enabled(id, false)?;
            }
            return Err(error);
        }
        Ok(plugin)
    }

    /// Remove the plugin `id`; its data folder too if `delete_data`.
    pub fn uninstall(&self, id: &PluginId, delete_data: bool) -> Result<(), PluginHostError> {
        self.host.uninstall(id, delete_data)
    }

    fn find(&self, id: &PluginId) -> Result<InstalledPlugin, PluginHostError> {
        self.host
            .installed()?
            .into_iter()
            .find(|plugin| plugin.manifest.id == *id)
            .ok_or(PluginHostError::NotInstalled)
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::plugin::{PluginKind, PluginLimits, VersionRange};

    use super::*;
    use crate::ports::plugin_host::SignatureState;
    use crate::stand_ins::{HostCalls, InMemoryPluginHost};

    const HOST_API: PluginVersion = PluginVersion::new(0, 1, 3);
    const PACKAGE: &str = "chat-filter-1.2.0.orplugin";

    fn id() -> PluginId {
        PluginId::parse("org.example.chat-filter").unwrap()
    }

    fn manifest(version: PluginVersion, capabilities: Vec<Capability>) -> PluginManifest {
        PluginManifest {
            id: id(),
            name: "Chat filter".into(),
            version,
            publisher: "Example".into(),
            license: "MIT".into(),
            kind: PluginKind::Component,
            host_api: VersionRange::compatible_with(PluginVersion::new(0, 1, 0)),
            capabilities,
            limits: PluginLimits::DEFAULT,
        }
    }

    fn storage() -> Capability {
        Capability::Storage {
            quota_bytes: 1_048_576,
        }
    }

    fn chat_filter() -> PluginManifest {
        manifest(
            PluginVersion::new(1, 2, 0),
            vec![Capability::ReadChat, storage()],
        )
    }

    fn rig(packages: Vec<(&str, PluginManifest)>) -> (Arc<InMemoryPluginHost>, PluginCatalog) {
        let host = Arc::new(InMemoryPluginHost::default());
        for (path, manifest) in packages {
            host.add_package(path, manifest, SignatureState::TrustedKey);
        }
        let catalog = PluginCatalog::new(host.clone(), HOST_API);
        (host, catalog)
    }

    fn untouched(host: &InMemoryPluginHost) {
        let calls = host.calls();
        assert_eq!(calls.installs, 0, "the host was asked to install");
        assert_eq!(calls.enables, 0, "the host was asked to enable");
        assert_eq!(host.loads(), 0);
    }

    #[test]
    fn an_invalid_manifest_is_refused_at_review_and_at_install() {
        let mut media_in_component = chat_filter();
        media_in_component
            .capabilities
            .push(Capability::VideoFilter);
        let mut unnamed = chat_filter();
        unnamed.name = String::new();
        let mut greedy = chat_filter();
        greedy.limits.memory_bytes = 4 * 1024 * 1024 * 1024;
        for invalid in [media_in_component, unnamed, greedy] {
            let (host, catalog) = rig(vec![(PACKAGE, invalid)]);
            assert_eq!(
                catalog.review(Path::new(PACKAGE)),
                Err(PluginHostError::Invalid)
            );
            // A review obtained from the host directly is refused too.
            let review = host.review(Path::new(PACKAGE)).unwrap();
            let all = review.manifest.capabilities.clone();
            assert_eq!(catalog.install(review, &all), Err(PluginHostError::Invalid));
            untouched(&host);
            assert_eq!(catalog.installed(), Ok(vec![]));
        }
    }

    #[test]
    fn an_incompatible_manifest_is_refused() {
        for built_for in [
            PluginVersion::new(0, 2, 0),
            PluginVersion::new(0, 1, 4),
            PluginVersion::new(1, 0, 0),
            PluginVersion::new(0, 0, 9),
        ] {
            let mut plugin = chat_filter();
            plugin.host_api = VersionRange::compatible_with(built_for);
            let (host, catalog) = rig(vec![(PACKAGE, plugin)]);
            assert_eq!(
                catalog.review(Path::new(PACKAGE)),
                Err(PluginHostError::Incompatible),
                "{built_for}"
            );
            let review = host.review(Path::new(PACKAGE)).unwrap();
            assert_eq!(
                catalog.install(review, &[Capability::ReadChat, storage()]),
                Err(PluginHostError::Incompatible)
            );
            untouched(&host);
        }
        // Built for 0.1.0 runs on 0.1.3.
        let (_host, catalog) = rig(vec![(PACKAGE, chat_filter())]);
        assert!(catalog.review(Path::new(PACKAGE)).is_ok());
    }

    #[test]
    fn install_needs_every_grant_and_never_enables() {
        let (host, catalog) = rig(vec![(PACKAGE, chat_filter())]);
        let review = catalog.review(Path::new(PACKAGE)).unwrap();
        assert_eq!(review.signature, SignatureState::TrustedKey);
        assert_eq!(
            catalog.consent_needed(&review),
            Ok(vec![Capability::ReadChat, storage()])
        );
        for partial in [
            vec![],
            vec![Capability::ReadChat],
            vec![
                Capability::ReadChat,
                Capability::Storage { quota_bytes: 1024 },
            ],
        ] {
            assert_eq!(
                catalog.install(review.clone(), &partial),
                Err(PluginHostError::NotGranted)
            );
        }
        untouched(&host);

        let installed = catalog
            .install(review, &[storage(), Capability::ReadChat])
            .unwrap();
        assert_eq!(installed.status, PluginStatus::Disabled);
        assert_eq!(installed.previous, None);
        assert_eq!(catalog.installed().unwrap(), vec![installed]);
        assert_eq!(
            host.calls(),
            HostCalls {
                reviews: 1,
                installs: 1,
                enables: 0,
                disables: 0
            }
        );
        assert_eq!(host.loads(), 0);
    }

    #[test]
    fn enabling_is_refused_without_a_grant_then_allowed_after_one() {
        let (host, catalog) = rig(vec![(PACKAGE, chat_filter())]);
        // Installed earlier without the storage grant, for example after
        // the user revoked it.
        host.seed(InstalledPlugin {
            manifest: chat_filter(),
            granted: vec![Capability::ReadChat],
            previous: None,
            status: PluginStatus::Disabled,
        });
        assert_eq!(catalog.enable(&id()), Err(PluginHostError::NotGranted));
        untouched(&host);
        assert_eq!(
            catalog.installed().unwrap()[0].status,
            PluginStatus::Disabled
        );

        // The user grants every capability again: consent is all or
        // nothing, so every capability is asked for.
        let review = catalog.review(Path::new(PACKAGE)).unwrap();
        assert_eq!(
            catalog.consent_needed(&review),
            Ok(vec![Capability::ReadChat, storage()])
        );
        catalog
            .install(review, &[Capability::ReadChat, storage()])
            .unwrap();
        assert_eq!(
            catalog.installed().unwrap()[0].status,
            PluginStatus::Disabled,
            "granting does not enable"
        );
        assert_eq!(host.calls().enables, 0);

        catalog.enable(&id()).unwrap();
        assert_eq!(
            catalog.installed().unwrap()[0].status,
            PluginStatus::Running
        );
        assert_eq!(host.calls().enables, 1);
        assert_eq!(host.loads(), 1);

        catalog.disable(&id()).unwrap();
        assert_eq!(
            catalog.installed().unwrap()[0].status,
            PluginStatus::Disabled
        );
    }

    #[test]
    fn an_update_that_adds_a_capability_needs_consent_for_it() {
        let next = manifest(
            PluginVersion::new(1, 3, 0),
            vec![Capability::ReadChat, storage(), Capability::SendChat],
        );
        let (host, catalog) = rig(vec![(PACKAGE, chat_filter()), ("next.orplugin", next)]);
        let first = catalog.review(Path::new(PACKAGE)).unwrap();
        catalog
            .install(first, &[Capability::ReadChat, storage()])
            .unwrap();
        catalog.enable(&id()).unwrap();

        let update = catalog.review(Path::new("next.orplugin")).unwrap();
        assert_eq!(
            catalog.consent_needed(&update),
            Ok(vec![Capability::SendChat])
        );
        assert_eq!(
            catalog.install(update.clone(), &[Capability::ReadChat, storage()]),
            Err(PluginHostError::NotGranted)
        );
        assert_eq!(host.calls().installs, 1);
        let updated = catalog
            .install(
                update,
                &[Capability::ReadChat, storage(), Capability::SendChat],
            )
            .unwrap();
        assert_eq!(updated.manifest.version, PluginVersion::new(1, 3, 0));
        assert_eq!(updated.previous, Some(PluginVersion::new(1, 2, 0)));
        assert_eq!(updated.status, PluginStatus::Running);

        let back = catalog.roll_back(&id()).unwrap();
        assert_eq!(back.manifest.version, PluginVersion::new(1, 2, 0));
        assert_eq!(back.previous, None);
        assert_eq!(catalog.roll_back(&id()), Err(PluginHostError::NotInstalled));
    }

    #[test]
    fn a_rollback_to_a_version_the_grants_do_not_cover_disables_the_plugin() {
        // 1.3.0 drops the storage capability, and the user granted it
        // chat only.
        let next = manifest(PluginVersion::new(1, 3, 0), vec![Capability::ReadChat]);
        let (host, catalog) = rig(vec![(PACKAGE, chat_filter()), ("next.orplugin", next)]);
        let first = catalog.review(Path::new(PACKAGE)).unwrap();
        catalog
            .install(first, &[Capability::ReadChat, storage()])
            .unwrap();
        let update = catalog.review(Path::new("next.orplugin")).unwrap();
        catalog.install(update, &[Capability::ReadChat]).unwrap();
        catalog.enable(&id()).unwrap();
        assert_eq!(
            catalog.installed().unwrap()[0].status,
            PluginStatus::Running
        );

        assert_eq!(catalog.roll_back(&id()), Err(PluginHostError::NotGranted));
        let plugin = &catalog.installed().unwrap()[0];
        assert_eq!(plugin.manifest.version, PluginVersion::new(1, 2, 0));
        assert_eq!(plugin.status, PluginStatus::Disabled);
        assert_eq!(host.calls().disables, 1);
        assert_eq!(catalog.enable(&id()), Err(PluginHostError::NotGranted));
        // Granting storage again through a review makes it enabled-able.
        let review = catalog.review(Path::new(PACKAGE)).unwrap();
        assert_eq!(
            catalog.consent_needed(&review),
            Ok(vec![Capability::ReadChat, storage()])
        );
        catalog
            .install(review, &[Capability::ReadChat, storage()])
            .unwrap();
        catalog.enable(&id()).unwrap();
    }

    #[test]
    fn enable_checks_the_manifest_and_the_host_version_again() {
        let (host, catalog) = rig(vec![]);
        let mut old = chat_filter();
        old.id = PluginId::parse("org.example.old").unwrap();
        old.host_api = VersionRange::compatible_with(PluginVersion::new(0, 0, 4));
        let mut broken = chat_filter();
        broken.id = PluginId::parse("org.example.broken").unwrap();
        broken.publisher = " Example".into();
        for (plugin, error) in [
            (old, PluginHostError::Incompatible),
            (broken, PluginHostError::Invalid),
        ] {
            let plugin_id = plugin.id.clone();
            host.seed(InstalledPlugin {
                granted: plugin.capabilities.clone(),
                manifest: plugin,
                previous: None,
                status: PluginStatus::Disabled,
            });
            assert_eq!(catalog.enable(&plugin_id), Err(error));
        }
        assert_eq!(
            catalog.enable(&PluginId::parse("org.example.missing").unwrap()),
            Err(PluginHostError::NotInstalled)
        );
        untouched(&host);
    }

    #[test]
    fn faults_and_quarantine_show_in_the_list() {
        let (host, catalog) = rig(vec![(PACKAGE, chat_filter())]);
        let review = catalog.review(Path::new(PACKAGE)).unwrap();
        catalog
            .install(review, &[Capability::ReadChat, storage()])
            .unwrap();
        // A disabled plugin cannot fault.
        assert_eq!(host.fault(&id()), Ok(PluginStatus::Disabled));
        catalog.enable(&id()).unwrap();
        for faults in 1..=3 {
            assert_eq!(host.fault(&id()), Ok(PluginStatus::Faulted { faults }));
            assert_eq!(
                catalog.installed().unwrap()[0].status,
                PluginStatus::Faulted { faults }
            );
        }
        assert_eq!(host.fault(&id()), Ok(PluginStatus::Quarantined));
        assert_eq!(
            catalog.installed().unwrap()[0].status,
            PluginStatus::Quarantined
        );
        // Only the user enables it again.
        catalog.enable(&id()).unwrap();
        assert_eq!(
            catalog.installed().unwrap()[0].status,
            PluginStatus::Running
        );
        assert_eq!(host.loads(), 2);
    }

    #[test]
    fn uninstall_keeps_the_data_unless_asked() {
        let (host, catalog) = rig(vec![(PACKAGE, chat_filter())]);
        for delete_data in [false, true] {
            let review = catalog.review(Path::new(PACKAGE)).unwrap();
            catalog
                .install(review, &[Capability::ReadChat, storage()])
                .unwrap();
            catalog.uninstall(&id(), delete_data).unwrap();
            assert_eq!(catalog.installed(), Ok(vec![]));
        }
        assert_eq!(host.deleted_data(), vec![id()]);
        assert_eq!(
            catalog.uninstall(&id(), false),
            Err(PluginHostError::NotInstalled)
        );
        assert_eq!(
            catalog.review(Path::new("unknown.orplugin")),
            Err(PluginHostError::Invalid)
        );
        assert_eq!(catalog.host_api(), HOST_API);
    }
}
