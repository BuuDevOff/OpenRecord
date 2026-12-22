//! The example plugins of `docs/guide/plugin-sdk.md` (`TASK.md` 12.5),
//! end to end: each binary is packaged and signed as a publisher would,
//! reviewed, installed and enabled by the package host, and run under its
//! supervisor until it has made its calls over protocol 1.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use openrecord_application::ports::plugin_host::{PluginHostPort, PluginStatus, SignatureState};
use openrecord_domain::plugin::{
    Capability, PluginId, PluginKind, PluginLimits, PluginManifest, PluginVersion, VersionRange,
};
use openrecord_plugins::compatibility::HOST_API_VERSION;
use openrecord_plugins::host::{HostConfig, PackageHost};
use openrecord_plugins::manifest::{encode, Entry, PackageFile, PackagePath, Target};
use openrecord_plugins::package::write_package;
use openrecord_plugins::protocol::{Call, Outcome};
use openrecord_plugins::signature::SigningKey;
use openrecord_plugins::supervisor::CallHandler;
use openrecord_plugins::trust::{Publisher, TrustStore};

/// How long a test waits for the plugin's calls before it fails.
const PATIENCE: Duration = Duration::from_secs(60);

#[derive(Debug, Default)]
struct Recorder {
    calls: Vec<Call>,
    logs: usize,
}

impl CallHandler for Recorder {
    fn call(&mut self, _plugin: &PluginId, call: &Call) -> Outcome {
        self.calls.push(call.clone());
        Outcome::Done
    }

    fn log(&mut self, _plugin: &PluginId, _text: &str) {
        self.logs += 1;
    }
}

impl Recorder {
    fn stored(&self, wanted: &str) -> Option<&str> {
        self.calls.iter().rev().find_map(|call| match call {
            Call::Store { key, value } if key == wanted => Some(value.as_str()),
            _ => None,
        })
    }

    fn notified(&self, wanted: &str) -> bool {
        self.calls
            .iter()
            .any(|call| matches!(call, Call::Notify { text } if text == wanted))
    }
}

fn publisher() -> SigningKey {
    SigningKey::from_seed(&[42; 32])
}

/// A fresh folder for one example under the test target's folder.
fn folder(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("example-plugins")
        .join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

/// Package `program` as the plugin `id` with `capabilities`, sign it,
/// then review, install and enable it, and poll it until `done` holds.
fn run_example(
    name: &str,
    program: &str,
    id: &str,
    capabilities: &[Capability],
    done: impl Fn(&Recorder) -> bool,
) -> Recorder {
    let root = folder(name);
    let entry_name = if cfg!(windows) {
        format!("bin/{name}.exe")
    } else {
        format!("bin/{name}")
    };
    let binary = std::fs::read(program).unwrap();
    let manifest = PluginManifest {
        id: PluginId::parse(id).unwrap(),
        name: format!("Example {name}"),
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
            PackagePath::parse(&entry_name).unwrap(),
        )]),
        &[PackageFile::of(&entry_name, &binary).unwrap()],
    );
    let package = write_package(
        &root.join("package"),
        &bytes,
        &[(&entry_name, &binary)],
        Some(&publisher()),
    )
    .unwrap();
    let trust = TrustStore::new(
        None,
        vec![Publisher {
            name: "Open Record examples".into(),
            key: publisher().public_key(),
            id_prefix: Some("org.openrecord.example.".into()),
        }],
    )
    .unwrap();
    let host = PackageHost::open(HostConfig::new(root.join("data"), trust)).unwrap();
    let review = host.review(&package).unwrap();
    assert_eq!(review.signature, SignatureState::TrustedKey);
    assert_eq!(review.manifest, manifest);
    let plugin_id = manifest.id.clone();
    let installed = host.install(review, capabilities).unwrap();
    assert_eq!(installed.status, PluginStatus::Disabled);
    host.set_enabled(&plugin_id, true).unwrap();

    let mut recorder = Recorder::default();
    let deadline = Instant::now() + PATIENCE;
    loop {
        host.poll(&mut recorder);
        let status = host.installed().unwrap()[0].status;
        // A heartbeat missed on a loaded machine is a fault the host
        // recovers from by a restart; four in a row would quarantine it.
        assert_ne!(status, PluginStatus::Quarantined, "{name}");
        if status == PluginStatus::Running && done(&recorder) {
            break;
        }
        assert!(Instant::now() < deadline, "{name}: {:?}", recorder.calls);
        std::thread::sleep(Duration::from_millis(10));
    }
    host.set_enabled(&plugin_id, false).unwrap();
    assert_eq!(host.installed().unwrap()[0].status, PluginStatus::Disabled);
    host.uninstall(&plugin_id, true).unwrap();
    assert_eq!(host.installed().unwrap(), []);
    let _ = std::fs::remove_dir_all(&root);
    recorder
}

#[test]
fn the_source_example_draws_its_frames() {
    let recorder = run_example(
        "source",
        env!("CARGO_BIN_EXE_openrecord-plugin-example-source"),
        "org.openrecord.example.source",
        &[
            Capability::VideoSource,
            Capability::Notify,
            Capability::Storage { quota_bytes: 4096 },
        ],
        |recorder| recorder.notified("Test pattern ready"),
    );
    assert_eq!(recorder.stored("frames"), Some("30"));
    // 30 frames of 64 x 36 RGBA pixels.
    assert_eq!(recorder.stored("frame-bytes"), Some("276480"));
}

#[test]
fn the_audio_effect_example_halves_the_level() {
    let recorder = run_example(
        "audio-effect",
        env!("CARGO_BIN_EXE_openrecord-plugin-example-audio-effect"),
        "org.openrecord.example.gain",
        &[
            Capability::AudioEffect,
            Capability::Storage { quota_bytes: 4096 },
        ],
        |recorder| recorder.stored("peak-out").is_some(),
    );
    assert_eq!(recorder.stored("peak-in"), Some("1.000"));
    assert_eq!(recorder.stored("peak-out"), Some("0.500"));
}

#[test]
fn the_widget_example_updates_its_text_on_heartbeats() {
    let recorder = run_example(
        "widget",
        env!("CARGO_BIN_EXE_openrecord-plugin-example-widget"),
        "org.openrecord.example.widget",
        &[Capability::Storage { quota_bytes: 4096 }],
        |recorder| recorder.stored("widget.text") == Some("Ticks: 3"),
    );
    // Only the widget's text, and only its first three updates (counted
    // again from 1 if a restart came between).
    for call in &recorder.calls {
        assert!(
            matches!(
                call,
                Call::Store { key, value }
                    if key == "widget.text" && ["Ticks: 1", "Ticks: 2", "Ticks: 3"].contains(&value.as_str())
            ),
            "{call:?}"
        );
    }
}

#[test]
fn the_destination_stub_says_it_is_ready() {
    let recorder = run_example(
        "destination",
        env!("CARGO_BIN_EXE_openrecord-plugin-example-destination"),
        "org.openrecord.example.destination",
        &[
            Capability::ReadOutputState,
            Capability::Notify,
            Capability::Storage { quota_bytes: 4096 },
        ],
        |recorder| recorder.stored("packets").is_some() && recorder.logs == 1,
    );
    assert!(recorder.notified("Destination stub ready"));
    assert_eq!(recorder.stored("packets"), Some("0"));
}
