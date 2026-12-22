//! A component plugin in what the composition root builds (ADR-0311):
//! the example, installed and turned on through the catalog the Plugins
//! page drives, runs in its sandbox, reaches the interface's events, and
//! starts again at the next launch, but not on a safe start. No process
//! is started: a component is not a program.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use openrecord_application::ports::plugin_host::{PluginHostError, PluginStatus};
use openrecord_application::services::plugin_catalog::PluginEventKind;
use openrecord_domain::plugin::{
    Capability, PluginId, PluginKind, PluginLimits, PluginManifest, PluginVersion, VersionRange,
};
use openrecord_plugins::manifest::{encode, Entry, PackageFile, PackagePath};
use openrecord_plugins::package::write_package;
use openrecord_plugins::signature::SigningKey;
use openrecord_plugins::trust::Publisher;

use super::*;

const EXAMPLE: &str = include_str!("../../../crates/plugins/components/run_counter.wat");

/// How long a test waits before it fails: long, so a loaded machine does
/// not fail it.
const PATIENCE: Duration = Duration::from_secs(120);

const ASKED: [Capability; 2] = [
    Capability::Notify,
    Capability::Storage { quota_bytes: 1024 },
];

fn publisher() -> SigningKey {
    SigningKey::from_seed(&[11; 32])
}

/// The example component, signed, asking for `capabilities`.
fn package(root: &Path, capabilities: &[Capability]) -> PathBuf {
    let component = wat::parse_str(EXAMPLE).unwrap();
    let manifest = PluginManifest {
        id: PluginId::parse("org.example.run-counter").unwrap(),
        name: "Run counter".into(),
        version: PluginVersion::new(1, 0, 0),
        publisher: "Example".into(),
        license: "MIT".into(),
        kind: PluginKind::Component,
        host_api: VersionRange::compatible_with(HOST_API_VERSION),
        capabilities: capabilities.to_vec(),
        limits: PluginLimits {
            call_budget_ms: 1_000,
            ..PluginLimits::DEFAULT
        },
    };
    let bytes = encode(
        &manifest,
        &Entry::Any(PackagePath::parse("plugin.wasm").unwrap()),
        &[PackageFile::of("plugin.wasm", &component).unwrap()],
    );
    write_package(
        &root.join(format!("package-{}", capabilities.len())),
        &bytes,
        &[("plugin.wasm", &component)],
        Some(&publisher()),
    )
    .unwrap()
}

/// The next thing a plugin of `services` tells the interface.
fn told(services: &UiServices) -> (String, PluginEventKind) {
    let events = services.plugins.as_ref().unwrap().events();
    let deadline = Instant::now() + PATIENCE;
    loop {
        if let Some(event) = events.take().into_iter().next() {
            return (event.name, event.kind);
        }
        assert!(Instant::now() < deadline, "the plugin said nothing");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn said(text: &str) -> (String, PluginEventKind) {
    ("Run counter".into(), PluginEventKind::Said(text.into()))
}

#[test]
fn a_component_plugin_runs_in_the_app_and_again_at_the_next_launch() {
    let root = std::env::temp_dir()
        .join("openrecord-desktop-plugins-component")
        .join(std::process::id().to_string());
    let _ = std::fs::remove_dir_all(&root);
    let config = root.join("config");
    std::fs::create_dir_all(&config).unwrap();
    let trust = TrustStore::new(
        None,
        vec![Publisher {
            name: "Test key".into(),
            key: publisher().public_key(),
            id_prefix: Some("org.example.".into()),
        }],
    )
    .unwrap();
    std::fs::write(config.join(TRUST_FILE_NAME), trust.encode()).unwrap();

    let (services, running) = with_plugins(UiServices::in_memory(), Some(&config), false);
    let catalog = services.plugins.clone().unwrap();
    // It imports `notify`, which this package does not ask for.
    assert_eq!(
        catalog.review(&package(&root, &ASKED[1..])).unwrap_err(),
        PluginHostError::Invalid
    );
    let review = catalog.review(&package(&root, &ASKED)).unwrap();
    let installed = catalog.install(review, &ASKED).unwrap();
    let id = installed.manifest.id;
    catalog.enable(&id).unwrap();
    assert_eq!(told(&services), said("Runs so far: 1"));
    assert_eq!(
        catalog.installed().unwrap()[0].status,
        PluginStatus::Running
    );
    drop(running);

    let (services, running) = with_plugins(UiServices::in_memory(), Some(&config), true);
    assert_eq!(
        services.plugins.as_ref().unwrap().installed().unwrap()[0].status,
        PluginStatus::NotStarted
    );
    drop(running);

    let (services, running) = with_plugins(UiServices::in_memory(), Some(&config), false);
    assert_eq!(told(&services), said("Runs so far: 2"));
    services.plugins.as_ref().unwrap().disable(&id).unwrap();
    assert!(running.runtime().unwrap().host().is_idle());
    drop(running);
    let _ = std::fs::remove_dir_all(&root);
}
