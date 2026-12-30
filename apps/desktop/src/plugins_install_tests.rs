//! Installing a plugin through what the composition root hands the
//! interface (ADR-0290): the catalog of [`with_plugins`] over a
//! temporary config directory, a trust file with a test key, and a
//! package signed with it. The program in the package is never started:
//! no plugin is turned on.

use std::path::{Path, PathBuf};

use openrecord_application::ports::plugin_host::{
    PluginHostError, PluginStatus, PluginTrust, SignatureState,
};
use openrecord_application::services::plugin_catalog::InstallChange;
use openrecord_domain::plugin::{
    Capability, PluginId, PluginKind, PluginLimits, PluginManifest, PluginVersion, VersionRange,
};
use openrecord_plugins::manifest::{
    encode, Entry, PackageFile, PackagePath, Target, MANIFEST_FILE_NAME,
};
use openrecord_plugins::package::{write_package, SIGNATURE_FILE_NAME};
use openrecord_plugins::signature::SigningKey;
use openrecord_plugins::trust::Publisher;

use super::*;
use openrecord_plugins::host::layout::{INSTALLED_DIR, PLUGINS_DIR};

const PROGRAM: &str = "bin/notes";

fn publisher() -> SigningKey {
    SigningKey::from_seed(&[9; 32])
}

fn id() -> PluginId {
    PluginId::parse("org.example.notes").unwrap()
}

fn v(minor: u32) -> PluginVersion {
    PluginVersion::new(1, minor, 0)
}

/// A fresh folder for one test: `config`, the config directory, and the
/// packages beside it.
fn root(name: &str) -> PathBuf {
    let root = std::env::temp_dir()
        .join("openrecord-desktop-plugins-install")
        .join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("config")).unwrap();
    root
}

/// Write a package of version 1.`minor` signed by the test publisher and
/// give the manifest file the user would pick.
fn package(root: &Path, minor: u32) -> PathBuf {
    let manifest = PluginManifest {
        id: id(),
        name: "Notes".into(),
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
    write_package(
        &root.join(format!("package-{minor}")),
        &bytes,
        &[(PROGRAM, &program)],
        Some(&publisher()),
    )
    .unwrap()
    .join(MANIFEST_FILE_NAME)
}

/// Every file under `folder`, by its path from it.
fn files(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(at) = folders.pop() {
        for entry in std::fs::read_dir(at).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                found.push(path.strip_prefix(folder).unwrap().to_path_buf());
            }
        }
    }
    found.sort();
    found
}

#[test]
fn the_interface_installs_updates_goes_back_and_uninstalls_from_files() {
    let root = root("whole");
    let config = root.join("config");
    let trust = TrustStore::new(
        None,
        vec![Publisher {
            name: "Test key".into(),
            key: publisher().public_key(),
            id_prefix: Some("org.example.".into()),
        }],
    )
    .unwrap();
    crate::plugins::write_trust(&config, trust.encode());
    let (services, running) = with_plugins(UiServices::in_memory(), Some(&config), false);
    let catalog = services.plugins.expect("the Plugins page gets a catalog");
    assert_eq!(
        catalog.trust(),
        PluginTrust {
            publishers: 1,
            registry: true,
            ..PluginTrust::default()
        }
    );

    // Shown first: the config directory holds what it held.
    let before = files(&config);
    let plan = catalog.plan_install(&package(&root, 0), None).unwrap();
    assert_eq!(plan.change, InstallChange::New);
    assert_eq!(plan.shown.signature, SignatureState::TrustedKey);
    assert_eq!(plan.shown.signer.as_deref(), Some("Test key"));
    assert_eq!(plan.shown.manifest.capabilities, [Capability::Notify]);
    assert_eq!(files(&config), before, "nothing written before the answer");

    let installed = catalog.install_planned(&plan).unwrap();
    assert_eq!(installed.status, PluginStatus::Disabled);
    let program = |version: &str| {
        config
            .join(PLUGINS_DIR)
            .join(INSTALLED_DIR)
            .join(id().as_str())
            .join(version)
            .join(PROGRAM)
    };
    assert!(program("1.0.0").exists());

    let update = catalog
        .plan_install(&package(&root, 1), Some(&id()))
        .unwrap();
    assert_eq!(update.change, InstallChange::Update { from: v(0) });
    let updated = catalog.install_planned(&update).unwrap();
    assert_eq!(
        (updated.manifest.version, updated.previous),
        (v(1), Some(v(0)))
    );
    let back = catalog.roll_back(&id()).unwrap();
    assert_eq!((back.manifest.version, back.previous), (v(0), None));
    assert!(!program("1.1.0").exists());
    catalog.uninstall(&id(), true).unwrap();
    assert_eq!(catalog.installed(), Ok(Vec::new()));
    assert!(!program("1.0.0").exists());

    // Nothing was turned on: no plugin process was started.
    let runtime = running.runtime().unwrap();
    assert!(runtime.host().is_idle() && !runtime.is_polling());
    drop(running);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn without_a_trusted_publisher_a_package_is_shown_as_one_nobody_vouches_for() {
    let root = root("no-trust");
    let config = root.join("config");
    let (services, running) = with_plugins(UiServices::in_memory(), Some(&config), false);
    let catalog = services.plugins.unwrap();
    // No key, and Open Record's registry.
    let own = PluginTrust {
        registry: true,
        ..PluginTrust::default()
    };
    assert_eq!(catalog.trust(), own);
    let before = files(&config);
    let signed = package(&root, 0);
    let shown = |package| catalog.plan_install(package, None).unwrap().shown.signature;
    assert_eq!(shown(&signed), SignatureState::UnknownKey);
    // Refused as long as the user has not accepted it.
    let plan = catalog.plan_install(&signed, None).unwrap();
    assert_eq!(
        catalog.install_planned(&plan),
        Err(PluginHostError::Untrusted)
    );
    std::fs::remove_file(signed.with_file_name(SIGNATURE_FILE_NAME)).unwrap();
    assert_eq!(shown(&signed), SignatureState::Unsigned);
    assert_eq!(files(&config), before);
    drop(running);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_trust_file_with_a_mistake_is_told_and_trusts_nobody() {
    let root = root("bad-trust");
    let config = root.join("config");
    let open = |text: &str| {
        crate::plugins::write_trust(&config, text);
        with_plugins(UiServices::in_memory(), Some(&config), false)
    };
    // A comma too many, as an edit by hand leaves.
    let (services, running) =
        open(r#"{"format": "openrecord.plugin-trust", "version": 1, "publishers": [],}"#);
    let catalog = services.plugins.expect("the page is there to say it");
    assert_eq!(
        catalog.trust(),
        PluginTrust {
            unreadable: true,
            ..PluginTrust::default()
        }
    );
    let plan = catalog.plan_install(&package(&root, 0), None).unwrap();
    assert_eq!(plan.shown.signature, SignatureState::UnknownKey);
    drop(running);
    let (services, running) =
        open(r#"{"format": "openrecord.plugin-trust", "version": 1, "publishers": []}"#);
    let trust = services.plugins.unwrap().trust();
    assert!(trust.registry && !trust.unreadable);
    drop(running);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_marketplace_browses_the_registry_the_trust_file_names_or_ours_and_nothing_connects() {
    let root = root("registry");
    let config = root.join("config");
    let open = |registry| {
        let trust = TrustStore::new(registry, Vec::new()).unwrap();
        crate::plugins::write_trust(&config, trust.encode());
        with_plugins(UiServices::in_memory(), Some(&config), false)
    };
    let (services, running) = open(None);
    let ours = services.plugin_registry.as_ref().expect("Open Record's");
    assert_eq!(ours.shelf(), None, "nothing was read");
    let window = services.plugin_showcase.as_ref().expect("the site's");
    assert_eq!(window.showcase(), None, "nor what the site shows");
    let folder = services.plugins_folder.clone().unwrap();
    let kept = folder.join("marketplace-showcase");
    assert!(!kept.exists());
    drop((services, running));
    // What an earlier run kept is found at the next one.
    std::fs::create_dir_all(&kept).unwrap();
    let text = r#"{"format": "openrecord.plugin-showcase", "version": 1,
        "plugins": [{"id": "org.example.notes", "downloads": 3}]}"#;
    std::fs::write(kept.join("showcase.json"), text).unwrap();
    let (services, running) = open(None);
    let window = services.plugin_showcase.as_ref().expect("the site's");
    assert_eq!(window.showcase().map(|shown| shown.entries.len()), Some(1));
    drop((services, running));
    // An address that answers nobody: opening the app asks it nothing.
    let (services, running) = open(Some(openrecord_plugins::trust::Registry {
        url: "https://127.0.0.1:9/registry/".into(),
        keys: vec![publisher().public_key()],
    }));
    assert!(
        services.plugin_showcase.is_none(),
        "the site knows no other"
    );
    let registry = services.plugin_registry.expect("the registry named");
    assert_eq!(registry.shelf(), None, "nothing was read");
    assert_eq!(
        registry.refresh(),
        Err(openrecord_application::ports::plugin_registry::PluginRegistryError::Offline)
    );
    drop(running);
}
