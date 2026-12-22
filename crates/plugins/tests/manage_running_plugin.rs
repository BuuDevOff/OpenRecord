//! Installing, updating, rolling back and uninstalling a plugin that
//! runs (ADR-0290), over the example plugin process packaged and signed
//! as a publisher's would be, through the catalog the Plugins page uses:
//! the running program is stopped before its files change, and the one
//! that takes its place is started.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::plugin_host::{PluginHostPort, PluginStatus, SignatureState};
use openrecord_application::services::plugin_catalog::{InstallChange, PluginCatalog};
use openrecord_domain::plugin::{
    Capability, PluginId, PluginKind, PluginLimits, PluginManifest, PluginVersion, VersionRange,
};
use openrecord_plugins::compatibility::HOST_API_VERSION;
use openrecord_plugins::host::{HostConfig, PackageHost};
use openrecord_plugins::manifest::{
    encode, Entry, PackageFile, PackagePath, Target, MANIFEST_FILE_NAME,
};
use openrecord_plugins::package::write_package;
use openrecord_plugins::runtime::PluginRuntime;
use openrecord_plugins::signature::SigningKey;
use openrecord_plugins::trust::{Publisher, TrustStore};

const EXAMPLE: &str = env!("CARGO_BIN_EXE_openrecord-plugin-example");

/// How long a test waits for a state before it fails: long, so a loaded
/// machine does not fail it.
const PATIENCE: Duration = Duration::from_secs(60);

const PROGRAM: &str = if cfg!(windows) {
    "bin/example.exe"
} else {
    "bin/example"
};

fn publisher() -> SigningKey {
    SigningKey::from_seed(&[44; 32])
}

fn id() -> PluginId {
    PluginId::parse("org.openrecord.example").unwrap()
}

fn v(minor: u32) -> PluginVersion {
    PluginVersion::new(1, minor, 0)
}

/// The manifest file of a signed package of version 1.`minor`.
fn package(root: &Path, minor: u32) -> PathBuf {
    let binary = std::fs::read(EXAMPLE).unwrap();
    let manifest = PluginManifest {
        id: id(),
        name: "Example".into(),
        version: v(minor),
        publisher: "Open Record examples".into(),
        license: "MIT OR Apache-2.0".into(),
        kind: PluginKind::MediaProcess,
        host_api: VersionRange::compatible_with(HOST_API_VERSION),
        capabilities: vec![
            Capability::Notify,
            Capability::Storage { quota_bytes: 4096 },
        ],
        limits: PluginLimits::DEFAULT,
    };
    let bytes = encode(
        &manifest,
        &Entry::PerTarget(vec![(
            Target::current().unwrap(),
            PackagePath::parse(PROGRAM).unwrap(),
        )]),
        &[PackageFile::of(PROGRAM, &binary).unwrap()],
    );
    write_package(
        &root.join(format!("package-{minor}")),
        &bytes,
        &[(PROGRAM, &binary)],
        Some(&publisher()),
    )
    .unwrap()
    .join(MANIFEST_FILE_NAME)
}

/// Wait until the plugin runs, whatever restarts a loaded machine causes.
fn wait_running(catalog: &PluginCatalog, version: PluginVersion) {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let installed = catalog.installed().unwrap();
        assert_eq!(installed[0].manifest.version, version);
        if installed[0].status == PluginStatus::Running {
            return;
        }
        assert!(Instant::now() < deadline, "waited too long for {version}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_running_plugin_is_stopped_first_and_the_version_in_its_place_runs() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("manage-running")
        .join(std::process::id().to_string());
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let trust = TrustStore::new(
        None,
        vec![Publisher {
            name: "Examples".into(),
            key: publisher().public_key(),
            id_prefix: Some("org.openrecord.".into()),
        }],
    )
    .unwrap();
    let data = root.join("data");
    let host = Arc::new(PackageHost::open(HostConfig::new(data.clone(), trust)).unwrap());
    let runtime = Arc::new(PluginRuntime::new(host, Arc::default()));
    let catalog = PluginCatalog::new(
        Arc::clone(&runtime) as Arc<dyn PluginHostPort>,
        HOST_API_VERSION,
    );
    let versions = data.join("plugins").join(id().as_str());
    let program = |version: &str| versions.join(version).join(PROGRAM);

    // Installed off, from the manifest file the system's dialog gave.
    let plan = catalog.plan_install(&package(&root, 0), None).unwrap();
    assert_eq!(plan.change, InstallChange::New);
    assert_eq!(plan.shown.signature, SignatureState::TrustedKey);
    assert_eq!(plan.shown.signer.as_deref(), Some("Examples"));
    assert!(!versions.exists());
    let installed = catalog.install_planned(&plan).unwrap();
    assert_eq!(installed.status, PluginStatus::Disabled);
    assert!(!runtime.is_polling());
    catalog.enable(&id()).unwrap();
    wait_running(&catalog, v(0));

    // Updated twice while it runs: the second update removes 1.0, whose
    // program Windows would not let go while it ran.
    for minor in [1, 2] {
        let plan = catalog
            .plan_install(&package(&root, minor), Some(&id()))
            .unwrap();
        assert!(plan.restarts);
        assert_eq!(plan.change, InstallChange::Update { from: v(minor - 1) });
        let updated = catalog.install_planned(&plan).unwrap();
        assert_eq!(updated.previous, Some(v(minor - 1)));
        wait_running(&catalog, v(minor));
    }
    assert!(!program("1.0.0").exists());

    // Back to 1.1 while 1.2 runs: 1.2 is stopped, its files go, 1.1 runs.
    let back = catalog.roll_back(&id()).unwrap();
    assert_eq!((back.manifest.version, back.previous), (v(1), None));
    assert!(!program("1.2.0").exists());
    wait_running(&catalog, v(1));

    // Uninstalled while it runs, its data with it.
    let kept = data.join("plugin-data").join(id().as_str());
    assert!(kept.exists());
    catalog.uninstall(&id(), true).unwrap();
    assert_eq!(catalog.installed(), Ok(vec![]));
    assert!(!versions.exists());
    assert!(!kept.exists());
    runtime.shut_down();
    let _ = std::fs::remove_dir_all(&root);
}
