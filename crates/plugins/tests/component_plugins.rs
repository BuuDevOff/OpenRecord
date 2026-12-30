//! The example component plugin (`components/run_counter.wat`, ADR-0311)
//! end to end: built from its text, packaged and signed as a publisher
//! would, reviewed, installed, turned on, and run in its sandbox by the
//! plugin runtime of the app, which hears what it says and keeps what it
//! stores. Packages whose component asks for more than their manifest are
//! refused before anything is installed.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::plugin_host::{PluginHostError, PluginHostPort, PluginStatus};
use openrecord_application::services::plugin_catalog::{PluginEventKind, PluginEvents};
use openrecord_domain::plugin::{
    Capability, PluginId, PluginKind, PluginLimits, PluginManifest, PluginVersion, VersionRange,
};
use openrecord_plugins::compatibility::HOST_API_VERSION;
use openrecord_plugins::host::{HostConfig, PackageHost};
use openrecord_plugins::lifecycle::RestartPolicy;
use openrecord_plugins::manifest::{encode, Entry, PackageFile, PackagePath};
use openrecord_plugins::package::write_package;
use openrecord_plugins::runtime::{PluginRuntime, STORE_FOLDER};
use openrecord_plugins::signature::SigningKey;
use openrecord_plugins::trust::{Publisher, TrustStore};

const EXAMPLE: &str = include_str!("../components/run_counter.wat");

/// How long a test waits before it fails: long, so a loaded machine does
/// not fail it.
const PATIENCE: Duration = Duration::from_secs(120);

const ASKED: [Capability; 2] = [
    Capability::Notify,
    Capability::Storage { quota_bytes: 1024 },
];

fn publisher() -> SigningKey {
    SigningKey::from_seed(&[44; 32])
}

fn id() -> PluginId {
    PluginId::parse("org.openrecord.example.run-counter").unwrap()
}

/// A fresh folder for one test under the test target's folder.
fn folder(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("component-plugins")
        .join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn open(root: &Path) -> Arc<PackageHost> {
    let trust = TrustStore::new(
        None,
        vec![Publisher {
            name: "Open Record examples".into(),
            key: publisher().public_key(),
            id_prefix: Some("org.openrecord.example.".into()),
        }],
    )
    .unwrap();
    Arc::new(
        PackageHost::open(HostConfig {
            restart: RestartPolicy {
                backoff: vec![Duration::from_millis(10)],
                ..RestartPolicy::default()
            },
            ..HostConfig::new(root.join("data"), trust)
        })
        .unwrap(),
    )
}

/// The component written as `text`, in a signed package that asks for
/// `capabilities`.
fn package(root: &Path, text: &str, capabilities: &[Capability]) -> PathBuf {
    let component = wat::parse_str(text).unwrap();
    let manifest = PluginManifest {
        id: id(),
        name: "Run counter".into(),
        version: PluginVersion::new(1, 0, 0),
        publisher: "Open Record examples".into(),
        license: "MIT OR Apache-2.0".into(),
        kind: PluginKind::Component,
        host_api: VersionRange::compatible_with(HOST_API_VERSION),
        capabilities: capabilities.to_vec(),
        // The longest calls allowed: the test does not time them.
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
        &root.join("package"),
        &bytes,
        &[("plugin.wasm", &component)],
        Some(&publisher()),
    )
    .unwrap()
}

/// The next `count` things the runtime's plugins told the interface.
fn told(events: &PluginEvents, count: usize) -> Vec<PluginEventKind> {
    let deadline = Instant::now() + PATIENCE;
    let mut told = Vec::new();
    while told.len() < count {
        assert!(Instant::now() < deadline, "only {told:?}");
        std::thread::sleep(Duration::from_millis(5));
        told.extend(events.take().into_iter().map(|event| event.kind));
    }
    told
}

fn status(runtime: &PluginRuntime) -> PluginStatus {
    runtime.installed().unwrap()[0].status
}

#[test]
fn the_example_component_runs_and_remembers_across_launches() {
    let root = folder("example");
    let host = open(&root);
    let events = Arc::new(PluginEvents::default());
    let runtime = PluginRuntime::new(Arc::clone(&host), Arc::clone(&events));
    let review = runtime.review(&package(&root, EXAMPLE, &ASKED)).unwrap();
    assert_eq!(review.manifest.kind, PluginKind::Component);
    let installed = runtime.install(review, &ASKED).unwrap();
    assert_eq!(installed.status, PluginStatus::Disabled);
    assert_eq!(events.take(), []);

    runtime.set_enabled(&id(), true).unwrap();
    assert_eq!(
        told(&events, 1),
        [PluginEventKind::Said("Runs so far: 1".into())]
    );
    assert_eq!(status(&runtime), PluginStatus::Running);
    let kept = host.data_folder(&id()).join(STORE_FOLDER).join("runs");
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), "1");
    runtime.set_enabled(&id(), false).unwrap();
    assert_eq!(status(&runtime), PluginStatus::Disabled);
    // Two digits come back as well.
    std::fs::write(&kept, "41").unwrap();
    runtime.set_enabled(&id(), true).unwrap();
    assert_eq!(
        told(&events, 1),
        [PluginEventKind::Said("Runs so far: 42".into())]
    );
    runtime.shut_down();

    // The next launch of Open Record.
    let events = Arc::new(PluginEvents::default());
    let runtime = PluginRuntime::new(open(&root), Arc::clone(&events));
    runtime.start_enabled();
    assert_eq!(
        told(&events, 1),
        [PluginEventKind::Said("Runs so far: 43".into())]
    );
    runtime.shut_down();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_component_that_keeps_failing_is_turned_off() {
    let root = folder("failing");
    let failing = r#"(component
      (core module $Main (func (export "init") unreachable) (func (export "tick")))
      (core instance $main (instantiate $Main))
      (func (export "init") (canon lift (core func $main "init")))
      (func (export "tick") (canon lift (core func $main "tick"))))"#;
    let host = open(&root);
    let events = Arc::new(PluginEvents::default());
    let runtime = PluginRuntime::new(Arc::clone(&host), Arc::clone(&events));
    let review = runtime.review(&package(&root, failing, &[])).unwrap();
    runtime.install(review, &[]).unwrap();
    runtime.set_enabled(&id(), true).unwrap();
    let told = told(&events, 4);
    assert_eq!(
        told.last(),
        Some(&PluginEventKind::TurnedOff { reason: None }),
        "{told:?}"
    );
    assert_eq!(status(&runtime), PluginStatus::Quarantined);
    assert!(!host.any_enabled());
    runtime.shut_down();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_package_whose_component_asks_for_more_than_its_manifest_is_refused() {
    let root = folder("refused");
    let host = open(&root);
    let clock = r#"(component
      (import "wasi:clocks/wall-clock@0.2.0" (instance (export "now" (func)))))"#;
    for (text, capabilities) in [
        // The example, without the permission to notify.
        (EXAMPLE, &ASKED[1..]),
        // The system's clock, which no permission gives.
        (clock, &ASKED[..]),
        // No plugin at all.
        ("(component)", &[]),
    ] {
        let package = package(&root, text, capabilities);
        assert_eq!(host.review(&package).unwrap_err(), PluginHostError::Invalid);
        std::fs::remove_dir_all(package).unwrap();
    }
    let staging = root.join("data").join("staging");
    assert_eq!(std::fs::read_dir(staging).unwrap().count(), 0);
    assert_eq!(host.installed().unwrap(), []);
    let _ = std::fs::remove_dir_all(&root);
}
