//! The plugin runtime of Open Record (ADR-0256) over the example plugin
//! process, packaged, signed and installed as a publisher's would be:
//! nothing runs until a plugin is turned on, its calls reach the
//! interface's events and its storage, a plugin that keeps stopping is
//! turned off and stays off at the next launch, and a plugin the user
//! turned on before starts again at launch.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::plugin_host::{PluginHostPort, PluginStatus};
use openrecord_application::services::plugin_catalog::{PluginEventKind, PluginEvents};
use openrecord_domain::plugin::{
    Capability, PluginId, PluginKind, PluginLimits, PluginManifest, PluginVersion, VersionRange,
};
use openrecord_plugins::compatibility::HOST_API_VERSION;
use openrecord_plugins::host::{HostConfig, PackageHost};
use openrecord_plugins::lifecycle::RestartPolicy;
use openrecord_plugins::manifest::{encode, Entry, PackageFile, PackagePath, Target};
use openrecord_plugins::package::write_package;
use openrecord_plugins::runtime::{PluginRuntime, STORE_FOLDER};
use openrecord_plugins::signature::SigningKey;
use openrecord_plugins::trust::{Publisher, TrustStore};

const EXAMPLE: &str = env!("CARGO_BIN_EXE_openrecord-plugin-example");

/// How long a test waits for a state before it fails: long, so a loaded
/// machine does not fail it.
const PATIENCE: Duration = Duration::from_secs(60);

fn publisher() -> SigningKey {
    SigningKey::from_seed(&[43; 32])
}

fn id() -> PluginId {
    PluginId::parse("org.openrecord.example").unwrap()
}

fn trust() -> TrustStore {
    TrustStore::new(
        None,
        vec![Publisher {
            name: "Open Record examples".into(),
            key: publisher().public_key(),
            id_prefix: Some("org.openrecord.".into()),
        }],
    )
    .unwrap()
}

/// Restarts after 10 ms; the fourth stop within 10 minutes turns the
/// plugin off.
fn quick_restarts() -> RestartPolicy {
    RestartPolicy {
        backoff: vec![Duration::from_millis(10)],
        ..RestartPolicy::default()
    }
}

/// A fresh folder for one test under the test target's folder.
fn folder(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("plugin-runtime")
        .join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

/// The host over `root`'s data folder, restarting plugins quickly.
fn open(root: &Path) -> Arc<PackageHost> {
    Arc::new(
        PackageHost::open(HostConfig {
            restart: quick_restarts(),
            ..HostConfig::new(root.join("data"), trust())
        })
        .unwrap(),
    )
}

/// Package the example plugin, sign it, and install it, off.
fn install(root: &Path, host: &PackageHost) {
    let entry_name = if cfg!(windows) {
        "bin/example.exe"
    } else {
        "bin/example"
    };
    let binary = std::fs::read(EXAMPLE).unwrap();
    let capabilities = [
        Capability::Notify,
        Capability::Storage { quota_bytes: 4096 },
    ];
    let manifest = PluginManifest {
        id: id(),
        name: "Example".into(),
        version: PluginVersion::new(1, 0, 0),
        publisher: "Open Record examples".into(),
        license: "MIT OR Apache-2.0".into(),
        kind: PluginKind::MediaProcess,
        host_api: VersionRange::compatible_with(HOST_API_VERSION),
        capabilities: capabilities.to_vec(),
        limits: PluginLimits::DEFAULT,
    };
    let bytes = encode(
        &manifest,
        &Entry::PerTarget(vec![(
            Target::current().unwrap(),
            PackagePath::parse(entry_name).unwrap(),
        )]),
        &[PackageFile::of(entry_name, &binary).unwrap()],
    );
    let package = write_package(
        &root.join("package"),
        &bytes,
        &[(entry_name, &binary)],
        Some(&publisher()),
    )
    .unwrap();
    let review = host.review(&package).unwrap();
    host.install(review, &capabilities).unwrap();
}

fn status(runtime: &PluginRuntime) -> PluginStatus {
    runtime.installed().unwrap()[0].status
}

/// Wait until `done` holds, failing after [`PATIENCE`].
fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < deadline, "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_plugin_runs_only_once_turned_on_and_its_calls_reach_the_app() {
    let root = folder("on");
    let host = open(&root);
    install(&root, &host);
    let events = Arc::new(PluginEvents::default());
    let runtime = PluginRuntime::new(Arc::clone(&host), Arc::clone(&events));
    // Nothing was turned on: the launch starts nothing.
    runtime.start_enabled();
    assert!(!runtime.launched());
    assert!(!runtime.is_polling());
    assert_eq!(status(&runtime), PluginStatus::Disabled);

    let revision = events.revision();
    runtime.set_enabled(&id(), true).unwrap();
    assert!(events.revision() > revision);
    let mut said = Vec::new();
    wait("the plugin's notification", || {
        for event in events.take() {
            if let PluginEventKind::Said(text) = event.kind {
                assert_eq!(event.name, "Example");
                said.push(text);
            }
        }
        !said.is_empty()
    });
    // A heartbeat missed on a loaded machine restarts it, and it says it
    // again.
    assert_eq!(said[0], "Example plugin started");
    let stored = host.data_folder(&id()).join(STORE_FOLDER).join("greeting");
    wait("the plugin's stored value", || {
        std::fs::read_to_string(&stored).is_ok_and(|value| value == "hello")
    });
    wait("the plugin running", || {
        status(&runtime) == PluginStatus::Running
    });
    assert!(runtime.is_polling());

    runtime.set_enabled(&id(), false).unwrap();
    assert_eq!(status(&runtime), PluginStatus::Disabled);
    wait("the polling to end", || !runtime.is_polling());
    runtime.shut_down();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_plugin_that_keeps_stopping_is_turned_off_and_stays_off() {
    let root = folder("crash");
    let host = open(&root);
    install(&root, &host);
    // The example exits right after its welcome, each time.
    let data = host.data_folder(&id());
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("example-mode"), "crash").unwrap();
    let events = Arc::new(PluginEvents::default());
    let runtime = PluginRuntime::new(Arc::clone(&host), Arc::clone(&events));
    runtime.set_enabled(&id(), true).unwrap();

    let mut told = Vec::new();
    wait("the plugin turned off", || {
        told.extend(events.take().into_iter().map(|event| event.kind));
        told.contains(&PluginEventKind::TurnedOff { reason: None })
    });
    assert_eq!(
        told,
        [
            PluginEventKind::Stopped {
                faults: 1,
                reason: None,
            },
            PluginEventKind::Stopped {
                faults: 2,
                reason: None,
            },
            PluginEventKind::Stopped {
                faults: 3,
                reason: None,
            },
            PluginEventKind::TurnedOff { reason: None },
        ]
    );
    assert_eq!(status(&runtime), PluginStatus::Quarantined);
    wait("the polling to end", || !runtime.is_polling());
    runtime.shut_down();
    drop(runtime);

    // The next launch does not start it: it was saved as off.
    let host = open(&root);
    assert!(!host.any_enabled());
    let runtime = PluginRuntime::new(Arc::clone(&host), Arc::default());
    runtime.start_enabled();
    assert!(!runtime.launched());
    assert!(!runtime.is_polling());
    assert_eq!(status(&runtime), PluginStatus::Disabled);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_plugin_turned_on_before_starts_again_at_launch() {
    let root = folder("launch");
    let host = open(&root);
    install(&root, &host);
    host.set_enabled(&id(), true).unwrap();
    host.stop_all();
    drop(host);

    let host = open(&root);
    assert!(host.any_enabled());
    let events = Arc::new(PluginEvents::default());
    let runtime = PluginRuntime::new(Arc::clone(&host), Arc::clone(&events));
    runtime.start_enabled();
    assert!(runtime.launched());
    wait("the plugin running", || {
        status(&runtime) == PluginStatus::Running
    });
    // Exiting stops it and keeps it on for the next launch.
    runtime.shut_down();
    assert!(!runtime.is_polling());
    assert!(host.any_enabled());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_plugin_that_cannot_start_at_launch_is_turned_off_and_told() {
    let root = folder("damaged");
    let host = open(&root);
    install(&root, &host);
    host.set_enabled(&id(), true).unwrap();
    host.stop_all();
    drop(host);
    // Its program was changed since it was installed.
    let versions = root.join("data").join("installed").join(id().as_str());
    let version = std::fs::read_dir(&versions)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let program = version.join(if cfg!(windows) {
        "bin/example.exe"
    } else {
        "bin/example"
    });
    std::fs::write(&program, b"changed").unwrap();

    let host = open(&root);
    let events = Arc::new(PluginEvents::default());
    let runtime = PluginRuntime::new(Arc::clone(&host), Arc::clone(&events));
    runtime.start_enabled();
    let mut told = Vec::new();
    wait("the plugin not started", || {
        told.extend(events.take());
        !told.is_empty()
    });
    assert_eq!(told[0].plugin, id());
    assert_eq!(told[0].name, "Example");
    assert!(matches!(told[0].kind, PluginEventKind::NotStarted(_)));
    assert!(!host.any_enabled());
    wait("no polling", || !runtime.is_polling());
    runtime.shut_down();
    let _ = std::fs::remove_dir_all(&root);
}
