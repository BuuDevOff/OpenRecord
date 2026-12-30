//! Plugin host stand-in (ADR-0064): reviews built from manifests the test
//! gives, the consent rule of `consent_covers`, update and rollback in
//! memory, and [`InMemoryPluginHost::fault`] to drive the lifecycle. It
//! reads no package and runs no plugin.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use openrecord_domain::plugin::{Capability, PluginId, PluginManifest};

use crate::ports::plugin_host::{
    InstalledPlugin, PackageInspection, PackageReview, PluginHostError, PluginHostPort,
    PluginStatus, PluginTrust, SignatureState, StagedPackage,
};

/// Faults within the window that quarantine a plugin (ADR-0064: the
/// fourth within 10 minutes). The stand-in has no clock: every fault
/// counts until the plugin is enabled again.
const QUARANTINE_AT: u32 = 4;

/// How many times each call reached the host, refused or not.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HostCalls {
    /// [`PluginHostPort::review`].
    pub reviews: usize,
    /// [`PluginHostPort::install`].
    pub installs: usize,
    /// [`PluginHostPort::set_enabled`] with `true`.
    pub enables: usize,
    /// [`PluginHostPort::set_enabled`] with `false`.
    pub disables: usize,
}

#[derive(Debug)]
struct Entry {
    plugin: InstalledPlugin,
    previous: Option<PluginManifest>,
    faults: u32,
}

#[derive(Debug, Default)]
struct HostState {
    packages: Vec<(PathBuf, PluginManifest, SignatureState)>,
    refused: Vec<(PathBuf, PluginHostError)>,
    trust: PluginTrust,
    /// The digest of every package.
    digest: [u8; 32],
    unreadable: Vec<PluginId>,
    staged: Vec<(StagedPackage, PluginManifest)>,
    next_staged: u64,
    entries: Vec<Entry>,
    calls: HostCalls,
    loads: usize,
    deleted_data: Vec<PluginId>,
}

impl HostState {
    fn entry(&mut self, id: &PluginId) -> Result<&mut Entry, PluginHostError> {
        self.entries
            .iter_mut()
            .find(|entry| entry.plugin.manifest.id == *id)
            .ok_or(PluginHostError::NotInstalled)
    }

    fn package(&self, package: &Path) -> Result<(PluginManifest, SignatureState), PluginHostError> {
        if let Some((_, error)) = self.refused.iter().rev().find(|(path, _)| path == package) {
            return Err(*error);
        }
        self.packages
            .iter()
            .find(|(path, _, _)| path == package)
            .map(|(_, manifest, signature)| (manifest.clone(), *signature))
            .ok_or(PluginHostError::Invalid)
    }
}

/// Plugins kept in memory.
#[derive(Debug, Default)]
pub struct InMemoryPluginHost {
    state: Mutex<HostState>,
}

impl InMemoryPluginHost {
    fn state(&self) -> std::sync::MutexGuard<'_, HostState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Make `package` a package whose review shows `manifest` and
    /// `signature`. The manifest is returned as given, valid or not.
    pub fn add_package(
        &self,
        package: impl Into<PathBuf>,
        manifest: PluginManifest,
        signature: SignatureState,
    ) {
        self.state()
            .packages
            .push((package.into(), manifest, signature));
    }

    /// Replace the manifest `package` shows from now on, as if its files
    /// were changed on disk.
    pub fn replace_package(&self, package: impl Into<PathBuf>, manifest: &PluginManifest) {
        let package = package.into();
        for (path, shown, _) in &mut self.state().packages {
            if *path == package {
                *shown = manifest.clone();
            }
        }
    }

    /// Change a file of every package from now on: their manifests show
    /// the same, and their digest is another.
    pub fn change_files(&self) {
        self.state().digest[0] += 1;
    }

    /// Refuse `package` with `error` from now on.
    pub fn refuse_package(&self, package: impl Into<PathBuf>, error: PluginHostError) {
        self.state().refused.push((package.into(), error));
    }

    /// Say `trust` is whom the user trusts.
    pub fn set_trust(&self, trust: PluginTrust) {
        self.state().trust = trust;
    }

    /// Say the files of the installed plugin `id`, which is not in the
    /// list, cannot be read.
    pub fn lose_files(&self, id: PluginId) {
        self.state().unreadable.push(id);
    }

    /// Packages staged and neither installed nor discarded.
    #[must_use]
    pub fn staged(&self) -> usize {
        self.state().staged.len()
    }

    /// Put `plugin` in the installed list as it is, as if an earlier run
    /// had installed it.
    pub fn seed(&self, plugin: InstalledPlugin) {
        self.state().entries.push(Entry {
            plugin,
            previous: None,
            faults: 0,
        });
    }

    /// Calls made so far.
    #[must_use]
    pub fn calls(&self) -> HostCalls {
        self.state().calls
    }

    /// Plugins started so far: an enable of a plugin that was not running.
    #[must_use]
    pub fn loads(&self) -> usize {
        self.state().loads
    }

    /// Plugins whose data folder an uninstall deleted, oldest first.
    #[must_use]
    pub fn deleted_data(&self) -> Vec<PluginId> {
        self.state().deleted_data.clone()
    }

    /// A running plugin faults: [`PluginStatus::Faulted`] with the count,
    /// and [`PluginStatus::Quarantined`] at the fourth. A plugin that is
    /// not running or faulted keeps its status.
    pub fn fault(&self, id: &PluginId) -> Result<PluginStatus, PluginHostError> {
        let mut state = self.state();
        let entry = state.entry(id)?;
        if matches!(
            entry.plugin.status,
            PluginStatus::Starting | PluginStatus::Running | PluginStatus::Faulted { .. }
        ) {
            entry.faults += 1;
            entry.plugin.status = if entry.faults >= QUARANTINE_AT {
                PluginStatus::Quarantined
            } else {
                PluginStatus::Faulted {
                    faults: entry.faults,
                }
            };
        }
        Ok(entry.plugin.status)
    }
}

impl PluginHostPort for InMemoryPluginHost {
    fn installed(&self) -> Result<Vec<InstalledPlugin>, PluginHostError> {
        Ok(self
            .state()
            .entries
            .iter()
            .map(|entry| entry.plugin.clone())
            .collect())
    }

    fn unreadable(&self) -> Vec<PluginId> {
        self.state().unreadable.clone()
    }

    fn trust(&self) -> PluginTrust {
        self.state().trust
    }

    fn inspect(&self, package: &Path) -> Result<PackageInspection, PluginHostError> {
        let state = self.state();
        let (manifest, signature) = state.package(package)?;
        let signer = (signature == SignatureState::TrustedKey).then(|| manifest.publisher.clone());
        Ok(PackageInspection {
            manifest,
            signature,
            digest: state.digest,
            signer,
        })
    }

    fn discard(&self, staged: StagedPackage) {
        self.state().staged.retain(|(kept, _)| *kept != staged);
    }

    fn review(&self, package: &Path) -> Result<PackageReview, PluginHostError> {
        let mut state = self.state();
        state.calls.reviews += 1;
        let (manifest, signature) = state.package(package)?;
        state.next_staged += 1;
        let staged = StagedPackage::from_raw(state.next_staged);
        state.staged.push((staged, manifest.clone()));
        Ok(PackageReview {
            manifest,
            signature,
            digest: state.digest,
            staged,
            accepted: false,
        })
    }

    fn install(
        &self,
        review: PackageReview,
        granted: &[Capability],
    ) -> Result<InstalledPlugin, PluginHostError> {
        let mut state = self.state();
        state.calls.installs += 1;
        let staged_at = state
            .staged
            .iter()
            .position(|(staged, manifest)| *staged == review.staged && *manifest == review.manifest)
            .ok_or(PluginHostError::Invalid)?;
        if !review.manifest.consent_covers(granted) {
            return Err(PluginHostError::NotGranted);
        }
        if !review.signature.is_vouched() && !review.accepted {
            return Err(PluginHostError::Untrusted);
        }
        state.staged.remove(staged_at);
        let manifest = review.manifest;
        let granted = granted.to_vec();
        if let Ok(entry) = state.entry(&manifest.id) {
            if entry.plugin.manifest.version != manifest.version {
                entry.plugin.previous = Some(entry.plugin.manifest.version);
                entry.previous = Some(entry.plugin.manifest.clone());
            }
            entry.plugin.manifest = manifest;
            entry.plugin.granted = granted;
            return Ok(entry.plugin.clone());
        }
        let plugin = InstalledPlugin {
            manifest,
            granted,
            previous: None,
            status: PluginStatus::Disabled,
        };
        state.entries.push(Entry {
            plugin: plugin.clone(),
            previous: None,
            faults: 0,
        });
        Ok(plugin)
    }

    fn set_enabled(&self, id: &PluginId, enabled: bool) -> Result<(), PluginHostError> {
        let mut state = self.state();
        if enabled {
            state.calls.enables += 1;
        } else {
            state.calls.disables += 1;
        }
        let entry = state.entry(id)?;
        if !enabled {
            entry.plugin.status = PluginStatus::Disabled;
            entry.faults = 0;
            return Ok(());
        }
        if !entry.plugin.manifest.consent_covers(&entry.plugin.granted) {
            return Err(PluginHostError::NotGranted);
        }
        let started = entry.plugin.status != PluginStatus::Running;
        entry.plugin.status = PluginStatus::Running;
        entry.faults = 0;
        if started {
            state.loads += 1;
        }
        Ok(())
    }

    fn roll_back(&self, id: &PluginId) -> Result<InstalledPlugin, PluginHostError> {
        let mut state = self.state();
        let entry = state.entry(id)?;
        let previous = entry.previous.take().ok_or(PluginHostError::NotInstalled)?;
        entry.plugin.manifest = previous;
        entry.plugin.previous = None;
        Ok(entry.plugin.clone())
    }

    fn uninstall(&self, id: &PluginId, delete_data: bool) -> Result<(), PluginHostError> {
        let mut state = self.state();
        if let Some(at) = state.unreadable.iter().position(|lost| lost == id) {
            state.unreadable.remove(at);
        } else {
            let at = state
                .entries
                .iter()
                .position(|entry| entry.plugin.manifest.id == *id)
                .ok_or(PluginHostError::NotInstalled)?;
            state.entries.remove(at);
        }
        if delete_data {
            state.deleted_data.push(id.clone());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::plugin::{
        PluginKind, PluginLimits, PluginManifest, PluginVersion, VersionRange,
    };

    use super::*;

    fn manifest() -> PluginManifest {
        PluginManifest {
            id: PluginId::parse("org.example.widget").unwrap(),
            name: "Widget".into(),
            version: PluginVersion::new(0, 3, 0),
            publisher: "Example".into(),
            license: "Apache-2.0".into(),
            kind: PluginKind::Component,
            host_api: VersionRange::compatible_with(PluginVersion::new(0, 1, 0)),
            capabilities: vec![Capability::ReadScenes],
            limits: PluginLimits::DEFAULT,
        }
    }

    #[test]
    fn the_host_applies_the_consent_rule_itself() {
        let host = InMemoryPluginHost::default();
        host.add_package("widget.orplugin", manifest(), SignatureState::Registry);
        assert_eq!(
            host.review(Path::new("other.orplugin")),
            Err(PluginHostError::Invalid)
        );
        let review = host.review(Path::new("widget.orplugin")).unwrap();
        assert_eq!(review.signature, SignatureState::Registry);
        assert_eq!(
            host.install(review.clone(), &[]),
            Err(PluginHostError::NotGranted)
        );
        // A review the host did not stage is refused.
        let forged = PackageReview {
            staged: StagedPackage::from_raw(review.staged.get() + 1),
            ..review.clone()
        };
        assert_eq!(
            host.install(forged, &[Capability::ReadScenes]),
            Err(PluginHostError::Invalid)
        );
        let installed = host
            .install(review.clone(), &[Capability::ReadScenes])
            .unwrap();
        assert_eq!(installed.status, PluginStatus::Disabled);
        // A staged package installs once.
        assert_eq!(
            host.install(review, &[Capability::ReadScenes]),
            Err(PluginHostError::Invalid)
        );

        let id = manifest().id;
        host.seed(InstalledPlugin {
            manifest: PluginManifest {
                id: PluginId::parse("org.example.other").unwrap(),
                ..manifest()
            },
            granted: vec![],
            previous: None,
            status: PluginStatus::Disabled,
        });
        assert_eq!(
            host.set_enabled(&PluginId::parse("org.example.other").unwrap(), true),
            Err(PluginHostError::NotGranted)
        );
        host.set_enabled(&id, true).unwrap();
        host.set_enabled(&id, true).unwrap();
        assert_eq!(host.loads(), 1, "enabling a running plugin loads nothing");
        assert_eq!(
            host.calls(),
            HostCalls {
                reviews: 2,
                installs: 4,
                enables: 3,
                disables: 0
            }
        );
        assert_eq!(
            host.set_enabled(&PluginId::parse("org.example.none").unwrap(), false),
            Err(PluginHostError::NotInstalled)
        );
    }
}
