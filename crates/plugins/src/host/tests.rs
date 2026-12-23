mod inspect;
<<<<<<< C:/Users/mafia/AppData/Local/Temp/claude/s/546594217376/scratchpad/wf/plugin-files/tree/crates/plugins/src/host/tests.rs
mod news;
=======
>>>>>>> C:\Users\mafia\AppData\Local\Temp\tmpouod07d2/n
mod one_file;

use std::sync::Arc;

use openrecord_application::ports::plugin_host::SignatureState;
use openrecord_application::services::plugin_catalog::PluginCatalog;
use openrecord_domain::plugin::{PluginKind, PluginLimits, VersionRange};

use super::*;
use crate::manifest::{encode, Entry as ManifestEntry, PackageFile, PackagePath};
use crate::package::{write_package, SIGNATURE_FILE_NAME};
use crate::registry::{encode_index, FolderRegistry, IndexPlugin, IndexVersion, OfflineRegistry};
use crate::scratch::Scratch;
use crate::signature::{sha256, Signed, SigningKey};
use crate::trust::{Publisher, Registry};

const NOW: u64 = 1_800_000_000;

fn now() -> u64 {
    NOW
}

/// Two hours on: the mirror's index has expired.
fn later() -> u64 {
    NOW + 7200
}

fn config(data: PathBuf, trust: TrustStore) -> HostConfig {
    HostConfig {
        clock: now,
        ..HostConfig::new(data, trust)
    }
}

fn publisher() -> SigningKey {
    SigningKey::from_seed(&[2; 32])
}

fn registry_key() -> SigningKey {
    SigningKey::from_seed(&[1; 32])
}

fn stranger() -> SigningKey {
    SigningKey::from_seed(&[6; 32])
}

fn id() -> PluginId {
    PluginId::parse("org.example.notes").unwrap()
}

fn v(minor: u32) -> PluginVersion {
    PluginVersion::new(1, minor, 0)
}

fn trust() -> TrustStore {
    TrustStore::new(
        Some(Registry {
            url: "https://plugins.example.org/".into(),
            keys: vec![registry_key().public_key()],
        }),
        vec![Publisher {
            name: "Example".into(),
            key: publisher().public_key(),
            id_prefix: Some("org.example.".into()),
        }],
    )
    .unwrap()
}

fn manifest(minor: u32, capabilities: Vec<Capability>) -> PluginManifest {
    PluginManifest {
        id: id(),
        name: "Notes".into(),
        version: v(minor),
        publisher: "Example".into(),
        license: "MIT".into(),
        kind: PluginKind::MediaProcess,
        host_api: VersionRange::compatible_with(HOST_API_VERSION),
        capabilities,
        limits: PluginLimits::DEFAULT,
    }
}

fn binary(minor: u32) -> Vec<u8> {
    format!("program version 1.{minor}").into_bytes()
}

fn manifest_bytes(minor: u32, capabilities: Vec<Capability>) -> Vec<u8> {
    let target = Target::current().unwrap();
    encode(
        &manifest(minor, capabilities),
        &ManifestEntry::PerTarget(vec![(target, PackagePath::parse("bin/notes").unwrap())]),
        &[PackageFile::of("bin/notes", &binary(minor)).unwrap()],
    )
}

struct Rig {
    scratch: Scratch,
    host: PackageHost,
}

impl Rig {
    fn new(name: &str) -> Self {
        let scratch = Scratch::new(name);
        let host = Self::open_on(&scratch, trust());
        Self { scratch, host }
    }

    fn open_on(scratch: &Scratch, trust: TrustStore) -> PackageHost {
        PackageHost::open(config(scratch.path().join("data"), trust)).unwrap()
    }

    fn reopen(&mut self, trust: TrustStore) {
        self.host = Self::open_on(&self.scratch, trust);
    }

    fn data(&self) -> PathBuf {
        self.scratch.path().join("data")
    }

    /// A package of version 1.`minor`, signed by `key`.
    fn package(&self, minor: u32, capabilities: Vec<Capability>, key: &SigningKey) -> PathBuf {
        write_package(
            &self
                .scratch
                .path()
                .join(format!("package-{minor}-{}", key.public_key().to_hex())),
            &manifest_bytes(minor, capabilities),
            &[("bin/notes", &binary(minor))],
            Some(key),
        )
        .unwrap()
    }

    fn install(&self, minor: u32) -> InstalledPlugin {
        let review = self
            .host
            .review(&self.package(minor, vec![Capability::Notify], &publisher()))
            .unwrap();
        self.host.install(review, &[Capability::Notify]).unwrap()
    }

    fn state_bytes(&self) -> Vec<u8> {
        fs::read(self.data().join(STATE_FILE_NAME)).unwrap()
    }

    fn version_folder(&self, folder: &str) -> PathBuf {
        self.data().join("plugins").join(id().as_str()).join(folder)
    }

    fn staging_is_empty(&self) -> bool {
        fs::read_dir(self.data().join("plugin-staging"))
            .unwrap()
            .next()
            .is_none()
    }

    fn only(&self) -> InstalledPlugin {
        let installed = self.host.installed().unwrap();
        assert_eq!(installed.len(), 1);
        installed.into_iter().next().unwrap()
    }
}

#[test]
fn a_reviewed_package_installs_disabled_and_is_remembered() {
    let mut rig = Rig::new("host-install");
    assert_eq!(rig.host.installed().unwrap(), []);
    let review = rig
        .host
        .review(&rig.package(0, vec![Capability::Notify], &publisher()))
        .unwrap();
    assert_eq!(review.signature, SignatureState::TrustedKey);
    assert_eq!(review.manifest, manifest(0, vec![Capability::Notify]));
    // Reviewing installs nothing.
    assert_eq!(rig.host.installed().unwrap(), []);
    let installed = rig.host.install(review, &[Capability::Notify]).unwrap();
    assert_eq!(installed.status, PluginStatus::Disabled);
    assert_eq!(installed.previous, None);
    assert_eq!(installed.granted, vec![Capability::Notify]);
    assert_eq!(
        fs::read(rig.version_folder("1.0.0").join("bin/notes")).unwrap(),
        binary(0)
    );
    assert!(rig.staging_is_empty());
    rig.reopen(trust());
    assert_eq!(rig.only(), installed);
}

#[test]
fn install_needs_every_grant_and_the_review_it_staged() {
    let rig = Rig::new("host-grants");
    let review = rig
        .host
        .review(&rig.package(0, vec![Capability::Notify], &publisher()))
        .unwrap();
    assert_eq!(
        rig.host.install(review.clone(), &[]),
        Err(PluginHostError::NotGranted)
    );
    assert_eq!(rig.host.installed().unwrap(), []);
    // Still staged: granting now installs it.
    assert!(rig
        .host
        .install(review.clone(), &[Capability::Notify])
        .is_ok());
    // Used once.
    assert_eq!(
        rig.host.install(review, &[Capability::Notify]),
        Err(PluginHostError::Invalid)
    );
    let mut forged = rig
        .host
        .review(&rig.package(1, vec![Capability::Notify], &publisher()))
        .unwrap();
    forged.manifest.capabilities.clear();
    assert_eq!(rig.host.install(forged, &[]), Err(PluginHostError::Invalid));
    assert_eq!(rig.only().manifest.version, v(0));
    assert!(rig.staging_is_empty());
}

#[test]
fn an_update_keeps_one_version_to_roll_back_to() {
    let rig = Rig::new("host-update");
    rig.install(0);
    let updated = rig.install(1);
    assert_eq!(updated.manifest.version, v(1));
    assert_eq!(updated.previous, Some(v(0)));
    assert!(rig.version_folder("1.0.0").exists());
    let updated = rig.install(2);
    assert_eq!(updated.previous, Some(v(1)));
    // The version kept before is removed once the switch is written.
    assert!(!rig.version_folder("1.0.0").exists());
    assert!(rig.version_folder("1.1.0").exists());
    let back = rig.host.roll_back(&id()).unwrap();
    assert_eq!(back.manifest.version, v(1));
    assert_eq!(back.previous, None);
    assert!(!rig.version_folder("1.2.0").exists());
    assert_eq!(
        rig.host.roll_back(&id()),
        Err(PluginHostError::NotInstalled)
    );
    // The same version again repairs it, in a new folder.
    let repaired = rig.install(1);
    assert_eq!(repaired.manifest.version, v(1));
    assert_eq!(repaired.previous, None);
    assert!(rig.version_folder("1.1.0~2").exists());
    assert!(!rig.version_folder("1.1.0").exists());
}

#[test]
fn a_failed_update_or_rollback_changes_nothing() {
    let rig = Rig::new("host-failed-update");
    rig.install(0);
    rig.install(1);
    let before = rig.state_bytes();
    // A damaged package for 1.2.0.
    let package = rig.package(2, vec![Capability::Notify], &publisher());
    fs::write(package.join("bin/notes"), b"changed after signing").unwrap();
    assert_eq!(rig.host.review(&package), Err(PluginHostError::Damaged));
    // Signed by a key the store does not trust.
    let package = rig.package(2, vec![Capability::Notify], &stranger());
    assert_eq!(rig.host.review(&package), Err(PluginHostError::Untrusted));
    assert_eq!(rig.state_bytes(), before);
    assert_eq!(rig.only().manifest.version, v(1));
    assert!(rig.staging_is_empty());
    // The version to roll back to was changed on disk: refused, kept.
    fs::write(rig.version_folder("1.0.0").join("bin/notes"), b"x").unwrap();
    assert_eq!(rig.host.roll_back(&id()), Err(PluginHostError::Damaged));
    assert_eq!(rig.state_bytes(), before);
    assert_eq!(rig.only().previous, Some(v(0)));
}

#[test]
fn enabling_checks_the_installed_files_and_the_trust_again() {
    let mut rig = Rig::new("host-enable");
    rig.install(0);
    let notes = rig.version_folder("1.0.0").join("bin/notes");
    fs::write(&notes, b"changed after install").unwrap();
    assert_eq!(
        rig.host.set_enabled(&id(), true),
        Err(PluginHostError::Damaged)
    );
    assert_eq!(rig.only().status, PluginStatus::Disabled);
    fs::write(&notes, binary(0)).unwrap();
    fs::write(rig.version_folder("1.0.0").join("extra.dll"), b"x").unwrap();
    assert_eq!(
        rig.host.set_enabled(&id(), true),
        Err(PluginHostError::Damaged)
    );
    fs::remove_file(rig.version_folder("1.0.0").join("extra.dll")).unwrap();
    // The user stopped trusting the publisher.
    rig.reopen(TrustStore::default());
    assert_eq!(
        rig.host.set_enabled(&id(), true),
        Err(PluginHostError::Untrusted)
    );
    rig.reopen(trust());
    assert_eq!(rig.host.set_enabled(&id(), true), Ok(()));
    // Enabled and waiting for its first poll.
    assert_eq!(rig.only().status, PluginStatus::Starting);
    assert_eq!(rig.host.set_enabled(&id(), false), Ok(()));
    assert_eq!(rig.only().status, PluginStatus::Disabled);
    assert_eq!(
        rig.host
            .set_enabled(&PluginId::parse("org.example.none").unwrap(), true),
        Err(PluginHostError::NotInstalled)
    );
}

#[test]
fn at_start_a_changed_plugin_is_disabled_and_reported() {
    let mut rig = Rig::new("host-start");
    rig.install(0);
    rig.host.set_enabled(&id(), true).unwrap();
    rig.reopen(trust());
    // Still on, but nothing starts it until `start_enabled`, which a safe
    // start never calls.
    assert_eq!(rig.only().status, PluginStatus::NotStarted);
    fs::write(rig.version_folder("1.0.0").join("bin/notes"), b"x").unwrap();
    assert_eq!(
        rig.host.start_enabled(),
        vec![(id(), PluginHostError::Damaged)]
    );
    assert_eq!(rig.only().status, PluginStatus::Disabled);
    rig.reopen(trust());
    assert_eq!(rig.only().status, PluginStatus::Disabled);
    assert_eq!(rig.host.start_enabled(), []);
}

#[test]
fn uninstall_keeps_the_data_unless_asked() {
    let rig = Rig::new("host-uninstall");
    rig.install(0);
    rig.host.set_enabled(&id(), true).unwrap();
    let data = rig.data().join("plugin-data").join(id().as_str());
    fs::write(data.join("notes.txt"), b"mine").unwrap();
    rig.host.uninstall(&id(), false).unwrap();
    assert_eq!(rig.host.installed().unwrap(), []);
    assert!(!rig.data().join("plugins").join(id().as_str()).exists());
    assert_eq!(fs::read(data.join("notes.txt")).unwrap(), b"mine");
    assert_eq!(
        rig.host.uninstall(&id(), false),
        Err(PluginHostError::NotInstalled)
    );
    rig.install(0);
    rig.host.uninstall(&id(), true).unwrap();
    assert!(!data.exists());
}

#[test]
fn packages_left_in_staging_are_removed_at_open() {
    let mut rig = Rig::new("host-staging");
    rig.host
        .review(&rig.package(0, vec![Capability::Notify], &publisher()))
        .unwrap();
    assert!(!rig.staging_is_empty());
    rig.reopen(trust());
    assert!(rig.staging_is_empty());
}

#[test]
fn an_unreadable_state_stops_the_host_instead_of_forgetting_plugins() {
    let rig = Rig::new("host-state");
    rig.install(0);
    fs::write(rig.data().join(STATE_FILE_NAME), b"{").unwrap();
    assert_eq!(
        PackageHost::open(config(rig.data(), trust())).err(),
        Some(PluginHostError::Storage)
    );
}

#[test]
fn the_catalog_installs_and_enables_through_the_host() {
    let rig = Rig::new("host-catalog");
    let host = Arc::new(PackageHost::open(config(rig.data(), trust())).unwrap());
    let catalog = PluginCatalog::new(host.clone(), HOST_API_VERSION);
    let review = catalog
        .review(&rig.package(0, vec![Capability::Notify], &publisher()))
        .unwrap();
    assert_eq!(
        catalog.consent_needed(&review).unwrap(),
        vec![Capability::Notify]
    );
    let installed = catalog.install(review, &[Capability::Notify]).unwrap();
    assert_eq!(installed.status, PluginStatus::Disabled);
    catalog.enable(&id()).unwrap();
    assert_eq!(
        catalog.installed().unwrap()[0].status,
        PluginStatus::Starting
    );
    // An update that adds a capability asks only for that one.
    let review = catalog
        .review(&rig.package(
            1,
            vec![Capability::Notify, Capability::ReadScenes],
            &publisher(),
        ))
        .unwrap();
    assert_eq!(
        catalog.consent_needed(&review).unwrap(),
        vec![Capability::ReadScenes]
    );
    catalog
        .install(review, &[Capability::Notify, Capability::ReadScenes])
        .unwrap();
    catalog.disable(&id()).unwrap();
    catalog.uninstall(&id(), true).unwrap();
    assert_eq!(catalog.installed().unwrap(), []);
}

/// A registry mirror in `rig`'s scratch folder listing 1.0 and 1.1 of
/// the plugin, signed by `publisher_key`, with version 1.0 revoked when
/// `revoke`.
fn mirror(rig: &Rig, sequence: u64, publisher_key: &SigningKey, revoke: bool) -> FolderRegistry {
    let root = rig.scratch.path().join("mirror");
    let _ = fs::remove_dir_all(&root);
    let versions = [0, 1]
        .into_iter()
        .map(|minor| IndexVersion {
            version: v(minor),
            manifest_sha256: sha256(&manifest_bytes(minor, vec![Capability::Notify])),
            revoked: revoke && minor == 0,
        })
        .collect();
    let index = encode_index(
        sequence,
        NOW + 3600,
        &[IndexPlugin {
            id: id(),
            publisher_key: publisher_key.public_key(),
            revoked: false,
            versions,
        }],
    );
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join(INDEX_FILE_NAME), &index).unwrap();
    fs::write(
        root.join(INDEX_SIGNATURE_FILE_NAME),
        registry_key().sign(Signed::Index, &index).encode(),
    )
    .unwrap();
    for minor in [0, 1] {
        write_package(
            &root
                .join("packages")
                .join(id().as_str())
                .join(v(minor).to_string()),
            &manifest_bytes(minor, vec![Capability::Notify]),
            &[("bin/notes", &binary(minor))],
            Some(publisher_key),
        )
        .unwrap();
    }
    FolderRegistry::new(root)
}

#[test]
fn offline_registry_actions_fail_and_change_nothing() {
    let rig = Rig::new("host-offline");
    rig.install(0);
    let before = rig.state_bytes();
    assert_eq!(
        rig.host.refresh_registry(&OfflineRegistry),
        Err(RegistryError::Offline)
    );
    assert_eq!(
        rig.host.fetch(&OfflineRegistry, &id(), v(1)),
        Err(FetchError::Registry(RegistryError::NoRegistry))
    );
    // With an index accepted, the package itself cannot be fetched.
    let source = mirror(&rig, 1, &stranger(), false);
    rig.host.refresh_registry(&source).unwrap();
    let after_refresh = rig.state_bytes();
    assert_eq!(
        rig.host.fetch(&OfflineRegistry, &id(), v(1)),
        Err(FetchError::Registry(RegistryError::Offline))
    );
    assert_eq!(rig.state_bytes(), after_refresh);
    assert_ne!(before, after_refresh);
    assert!(rig.staging_is_empty());
    // Installed plugins keep working offline: enabling needs no registry.
    assert_eq!(rig.host.set_enabled(&id(), true), Ok(()));
}

#[test]
fn the_registry_vouches_for_fetched_packages_and_is_kept_across_starts() {
    let mut rig = Rig::new("host-registry");
    let source = mirror(&rig, 1, &stranger(), false);
    assert_eq!(rig.host.refresh_registry(&source), Ok(Vec::new()));
    let review = rig.host.fetch(&source, &id(), v(0)).unwrap();
    assert_eq!(review.signature, SignatureState::Registry);
    rig.host.install(review, &[Capability::Notify]).unwrap();
    assert!(rig.staging_is_empty());
    assert_eq!(
        rig.host.fetch(&source, &id(), v(7)),
        Err(FetchError::Registry(RegistryError::NotListed))
    );
    // The accepted index is used again after a restart, offline.
    rig.reopen(trust());
    assert_eq!(rig.host.set_enabled(&id(), true), Ok(()));
    // The cached index has expired: the installed plugin still runs, but
    // nothing new comes from the registry until a refresh, and a package
    // only the index vouched for is no longer accepted.
    let late = PackageHost::open(HostConfig {
        clock: later,
        ..config(rig.data(), trust())
    })
    .unwrap();
    assert_eq!(late.set_enabled(&id(), true), Ok(()));
    assert_eq!(
        late.fetch(&source, &id(), v(1)),
        Err(FetchError::Registry(RegistryError::Expired))
    );
    assert_eq!(
        late.review(&rig.package(1, vec![Capability::Notify], &stranger())),
        Err(PluginHostError::Untrusted)
    );
    assert_eq!(late.refresh_registry(&source), Err(RegistryError::Expired));
}

#[test]
fn a_refresh_that_revokes_disables_the_plugin_and_an_old_index_is_refused() {
    let rig = Rig::new("host-revoke");
    let source = mirror(&rig, 1, &publisher(), false);
    rig.host.refresh_registry(&source).unwrap();
    rig.install(0);
    rig.host.set_enabled(&id(), true).unwrap();
    let revoking = mirror(&rig, 2, &publisher(), true);
    assert_eq!(rig.host.refresh_registry(&revoking), Ok(vec![id()]));
    assert_eq!(rig.only().status, PluginStatus::Disabled);
    // Revoked: it cannot be enabled again, even signed by a trusted key.
    assert_eq!(
        rig.host.set_enabled(&id(), true),
        Err(PluginHostError::Revoked)
    );
    let before = rig.state_bytes();
    let old = mirror(&rig, 1, &publisher(), false);
    assert_eq!(
        rig.host.refresh_registry(&old),
        Err(RegistryError::Replayed)
    );
    assert_eq!(rig.state_bytes(), before);
    // The update the registry still offers installs and runs.
    let review = rig.host.fetch(&old, &id(), v(1));
    assert_eq!(
        review.map(|review| review.signature),
        Ok(SignatureState::Registry)
    );
}

#[test]
fn an_unsigned_package_never_installs_a_process_plugin() {
    let rig = Rig::new("host-unsigned");
    let package = rig.package(0, vec![Capability::Notify], &publisher());
    fs::remove_file(package.join(SIGNATURE_FILE_NAME)).unwrap();
    assert_eq!(rig.host.review(&package), Err(PluginHostError::Unsigned));
    let developer = PackageHost::open(HostConfig {
        developer_mode: true,
        ..config(rig.data(), trust())
    })
    .unwrap();
    assert_eq!(developer.review(&package), Err(PluginHostError::Unsigned));
}

#[test]
fn the_registry_is_browsed_downloaded_and_installed_through_its_port() {
    use openrecord_application::ports::plugin_registry::{
        PluginRegistryError, PluginRegistryPort, RegistryListing, RegistryShelf,
    };

    let rig = Rig::new("host-marketplace");
    let source = mirror(&rig, 1, &stranger(), true);
    let host = std::sync::Arc::new(Rig::open_on(&rig.scratch, trust()));
    let registry = HostRegistry::new(std::sync::Arc::clone(&host), source);
    assert_eq!(registry.shelf(), None, "nothing read before a refresh");
    assert_eq!(
        registry.download(&id(), v(1)),
        Err(PluginRegistryError::NotSetUp)
    );
    assert_eq!(registry.refresh(), Ok(Vec::new()));
    // Version 1.0 is withdrawn: 1.1 is offered. The index says nothing of
    // the plugin, so its identifier names it.
    let shelf = RegistryShelf {
        listings: vec![RegistryListing {
            id: id(),
            name: id().as_str().to_owned(),
            publisher: String::new(),
            summary: String::new(),
            category: None,
            version: v(1),
        }],
        expired: false,
    };
    assert_eq!(registry.shelf(), Some(shelf));
    assert_eq!(
        registry.download(&id(), v(0)),
        Err(PluginRegistryError::NotOffered)
    );
    // Downloaded twice, one folder: the user is shown what is in it, and
    // it installs as a package picked from the disk does.
    registry.download(&id(), v(1)).unwrap();
    let folder = registry.download(&id(), v(1)).unwrap();
    let shown = host.inspect(&folder).unwrap();
    assert_eq!(shown.signature, SignatureState::Registry);
    assert_eq!(shown.manifest.version, v(1));
    let review = host.review(&folder).unwrap();
    let installed = host.install(review, &[Capability::Notify]).unwrap();
    assert_eq!(installed.manifest.version, v(1));
    // A mirror gone since leaves no folder behind.
    fs::remove_dir_all(rig.scratch.path().join("mirror")).unwrap();
    assert_eq!(
        registry.download(&id(), v(1)),
        Err(PluginRegistryError::Offline)
    );
    assert!(!folder.exists());
    assert_eq!(registry.refresh(), Err(PluginRegistryError::Offline));
    assert!(registry.shelf().is_some(), "the last index is kept");
}

#[test]
fn a_registry_read_file_by_file_gives_the_package_of_the_mirror() {
    use crate::registry::{RegistryFiles, WebRegistry};

    /// The mirror's files, as a server over that folder gives them.
    struct Files(PathBuf);
    impl RegistryFiles for Files {
        fn read(&self, path: &str, most: u64) -> Result<Vec<u8>, RegistryError> {
            let bytes = fs::read(self.0.join(path)).map_err(|_| RegistryError::Offline)?;
            if bytes.len() as u64 > most {
                return Err(RegistryError::Malformed);
            }
            Ok(bytes)
        }
    }

    let rig = Rig::new("host-web-registry");
    let _ = mirror(&rig, 1, &stranger(), false);
    let source = WebRegistry::new(Files(rig.scratch.path().join("mirror")));
    assert_eq!(rig.host.refresh_registry(&source), Ok(Vec::new()));
    let folder = rig.host.download(&source, &id(), v(1)).unwrap();
    let shown = rig.host.inspect(&folder).unwrap();
    assert_eq!(shown.manifest.version, v(1));
    assert_eq!(shown.signature, SignatureState::Registry);
    // A file longer on the server than its manifest says is refused, and
    // nothing of the package is left.
    let served = rig
        .scratch
        .path()
        .join("mirror/packages")
        .join(id().as_str())
        .join("1.1.0/bin/notes");
    let mut longer = fs::read(&served).unwrap();
    longer.push(0);
    fs::write(&served, longer).unwrap();
    assert_eq!(
        rig.host.download(&source, &id(), v(1)),
        Err(RegistryError::Malformed)
    );
    assert!(!folder.exists());
}
