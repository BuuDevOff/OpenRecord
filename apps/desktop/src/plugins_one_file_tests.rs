//! A plugin in one file, and the registry's news, through what the
//! composition root hands the interface (ADR-0346): the catalog and the
//! registry of [`with_plugins`] over a temporary config directory. No
//! plugin is started and no registry answers.

use std::path::{Path, PathBuf};

use openrecord_application::ports::plugin_host::{PluginHostError, PluginStatus};
use openrecord_application::ports::plugin_registry::PluginRegistryError;
use openrecord_application::services::plugin_catalog::{InstallChange, PlanError};
use openrecord_application::services::plugin_news::{news, PluginNews};
use openrecord_domain::plugin::{
    Capability, PluginId, PluginKind, PluginLimits, PluginManifest, PluginVersion, VersionRange,
};
use openrecord_plugins::manifest::{
    encode, Entry, PackageFile, PackagePath, Target, MANIFEST_FILE_NAME,
};
use openrecord_plugins::pack::one_file;
use openrecord_plugins::package::write_package;
use openrecord_plugins::registry::{
    encode_index, IndexPlugin, IndexVersion, INDEX_FILE_NAME, INDEX_SIGNATURE_FILE_NAME,
};
use openrecord_plugins::signature::{sha256, Signed, SigningKey};
use openrecord_plugins::trust::{Publisher, Registry};

use super::*;
use openrecord_plugins::host::layout::{INSTALLED_DIR, MARKETPLACE_DIR, PLUGINS_DIR};

const PROGRAM: &str = "bin/plugin";

fn publisher() -> SigningKey {
    SigningKey::from_seed(&[9; 32])
}

fn registry_key() -> SigningKey {
    SigningKey::from_seed(&[8; 32])
}

fn id(name: &str) -> PluginId {
    PluginId::parse(&format!("org.example.{name}")).unwrap()
}

fn v(minor: u32) -> PluginVersion {
    PluginVersion::new(1, minor, 0)
}

/// A fresh folder for one test, whose `config` trusts the test publisher
/// and names a registry that answers nobody.
fn root(name: &str) -> (PathBuf, PathBuf) {
    let root = std::env::temp_dir()
        .join("openrecord-desktop-plugins-one-file")
        .join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let config = root.join("config");
    std::fs::create_dir_all(&config).unwrap();
    let trust = TrustStore::new(
        Some(Registry {
            url: "https://127.0.0.1:9/registry/".into(),
            keys: vec![registry_key().public_key()],
        }),
        vec![Publisher {
            name: "Test key".into(),
            key: publisher().public_key(),
            id_prefix: Some("org.example.".into()),
        }],
    )
    .unwrap();
    crate::plugins::write_trust(&config, trust.encode());
    (root, config)
}

/// Version 1.`minor` of the plugin `name`, signed by the test publisher,
/// as the one file `<id>-<version>.orplugin`.
fn package(root: &Path, name: &str, minor: u32) -> PathBuf {
    let manifest = PluginManifest {
        id: id(name),
        name: name.into(),
        version: v(minor),
        publisher: "Example".into(),
        license: "MIT".into(),
        kind: PluginKind::MediaProcess,
        host_api: VersionRange::compatible_with(HOST_API_VERSION),
        capabilities: vec![Capability::Notify],
        limits: PluginLimits::DEFAULT,
    };
    let program = format!("not a program, version 1.{minor}").into_bytes();
    let bytes = encode(
        &manifest,
        &Entry::PerTarget(vec![(
            Target::current().unwrap(),
            PackagePath::parse(PROGRAM).unwrap(),
        )]),
        &[PackageFile::of(PROGRAM, &program).unwrap()],
    );
    let folder = root.join("folder");
    let _ = std::fs::remove_dir_all(&folder);
    write_package(&folder, &bytes, &[(PROGRAM, &program)], Some(&publisher())).unwrap();
    let file = root.join(format!("{}-{}.orplugin", id(name), v(minor)));
    one_file(&folder, &file).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    file
}

#[test]
fn the_interface_installs_updates_and_goes_back_from_one_file() {
    let (root, config) = root("whole");
    let (services, running) = with_plugins(UiServices::in_memory(), Some(&config), false);
    let catalog = services.plugins.expect("the Plugins page gets a catalog");
    let first = package(&root, "notes", 0);
    let plugins = config.join(PLUGINS_DIR).join(INSTALLED_DIR);
    let plan = catalog.plan_install(&first, None).unwrap();
    assert_eq!(plan.change, InstallChange::New);
    assert_eq!(plan.shown.signer.as_deref(), Some("Test key"));
    assert_eq!(plan.shown.manifest.capabilities, [Capability::Notify]);
    assert_eq!(std::fs::read_dir(&plugins).unwrap().count(), 0);

    let installed = catalog.install_planned(&plan).unwrap();
    assert_eq!(installed.status, PluginStatus::Disabled);
    let folder = |minor| {
        plugins
            .join(id("notes").as_str())
            .join(v(minor).to_string())
    };
    assert_eq!(
        std::fs::read(folder(0).join(PROGRAM)).unwrap(),
        b"not a program, version 1.0"
    );
    assert!(folder(0).join(MANIFEST_FILE_NAME).exists());

    let second = package(&root, "notes", 1);
    let update = catalog.plan_install(&second, Some(&id("notes"))).unwrap();
    assert_eq!(update.change, InstallChange::Update { from: v(0) });
    let updated = catalog.install_planned(&update).unwrap();
    assert_eq!(updated.previous, Some(v(0)));
    let back = catalog.roll_back(&id("notes")).unwrap();
    assert_eq!(back.manifest.version, v(0));

    // Changed after it was shown: refused, and what is installed stays.
    let update = catalog.plan_install(&second, Some(&id("notes"))).unwrap();
    let mut bytes = std::fs::read(&second).unwrap();
    let half = bytes.len() / 2;
    bytes[half] ^= 1;
    std::fs::write(&second, &bytes).unwrap();
    assert_eq!(
        catalog.install_planned(&update),
        Err(PluginHostError::Damaged)
    );
    assert!(matches!(
        catalog.plan_install(&second, None),
        Err(PlanError::Host(_))
    ));
    assert_eq!(catalog.installed().unwrap()[0].manifest.version, v(0));
    drop(running);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_interface_is_told_of_an_update_and_a_withdrawal_by_the_last_list_read() {
    let (root, config) = root("news");
    let open = || with_plugins(UiServices::in_memory(), Some(&config), false);
    let (services, running) = open();
    let catalog = services.plugins.expect("a catalog");
    for name in ["notes", "clock"] {
        let plan = catalog
            .plan_install(&package(&root, name, 0), None)
            .unwrap();
        catalog.install_planned(&plan).unwrap();
    }
    let registry = services.plugin_registry.expect("the registry named");
    let installed = catalog.installed().unwrap();
    assert_eq!(news(&*registry, &installed), None, "no list was read");
    drop((catalog, registry, running));

    // The list an earlier run accepted, as the host keeps it.
    let version = |minor, revoked| IndexVersion {
        version: v(minor),
        manifest_sha256: sha256(b"not looked at here"),
        revoked,
        asks: Vec::new(),
        file: None,
    };
    let listed = |name, versions| IndexPlugin {
        id: id(name),
        publisher_key: publisher().public_key(),
        revoked: false,
        versions,
    };
    let index = encode_index(
        1,
        u64::from(u32::MAX),
        &[
            listed("clock", vec![version(0, true)]),
            listed("notes", vec![version(0, false), version(1, false)]),
        ],
    );
    let kept = config.join(PLUGINS_DIR).join(MARKETPLACE_DIR);
    std::fs::write(kept.join(INDEX_FILE_NAME), &index).unwrap();
    std::fs::write(
        kept.join(INDEX_SIGNATURE_FILE_NAME),
        registry_key().sign(Signed::Index, &index).encode(),
    )
    .unwrap();

    let (services, running) = open();
    let catalog = services.plugins.expect("a catalog");
    let registry = services.plugin_registry.expect("the registry named");
    let expected =
        [("clock", true, None), ("notes", false, Some(v(1)))].map(|(name, withdrawn, update)| {
            PluginNews {
                id: id(name),
                name: name.into(),
                installed: v(0),
                withdrawn,
                update,
            }
        });
    let told = || {
        let said = news(&*registry, &catalog.installed().unwrap()).expect("a list");
        assert!(!said.expired);
        said.plugins
    };
    assert_eq!(told(), expected);
    // The user asks: nobody answers, and the last list still stands.
    assert_eq!(registry.refresh(), Err(PluginRegistryError::Offline));
    assert_eq!(told(), expected);
    assert_eq!(catalog.enable(&id("clock")), Err(PluginHostError::Revoked));
    drop(running);
    let _ = std::fs::remove_dir_all(&root);
}
