//! What a scene is given of a plugin through the runtime the app uses
//! (ADR-0306): the source and widget templates, installed and turned on
//! as a user would, their pictures and text read through the
//! application's port, and nothing left of them once turned off.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::plugin_host::PluginHostPort;
use openrecord_application::ports::plugin_pictures::{PluginPicture, PluginPictures, PluginView};
use openrecord_domain::plugin::settings::SettingValues;
use openrecord_domain::plugin::PluginId;
use openrecord_plugins::host::{HostConfig, PackageHost};
use openrecord_plugins::manifest::Target;
use openrecord_plugins::pack::pack;
use openrecord_plugins::runtime::PluginRuntime;
use openrecord_plugins::signature::SigningKey;
use openrecord_plugins::trust::{Publisher, TrustStore};

/// How long a test waits for the plugin before it fails: long, so a
/// loaded machine does not fail it.
const PATIENCE: Duration = Duration::from_secs(60);

/// A runtime with the template `name`, built as `program`, installed off.
fn installed(name: &str, program: &str) -> (PathBuf, PluginRuntime, PluginId) {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("plugin-source")
        .join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let key = SigningKey::from_seed(&[44; 32]);
    let description = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../templates/plugins")
        .join(name)
        .join("plugin.json");
    let programs = [(Target::current().unwrap(), PathBuf::from(program))];
    let package = pack(&description, &programs, &root.join("package"), &key).unwrap();
    let publisher = Publisher {
        name: "Open Record examples".into(),
        key: key.public_key(),
        id_prefix: Some("org.openrecord.example.".into()),
    };
    let trust = TrustStore::new(None, vec![publisher]).unwrap();
    let host = PackageHost::open(HostConfig::new(root.join("data"), trust)).unwrap();
    let review = host.review(&package).unwrap();
    let id = review.manifest.id.clone();
    let granted = review.manifest.capabilities.clone();
    host.install(review, &granted).unwrap();
    (root, PluginRuntime::new(Arc::new(host), Arc::default()), id)
}

/// `id` as a source where nothing was set shows it.
fn view(id: &PluginId) -> PluginView {
    PluginView {
        plugin: id.clone(),
        settings: SettingValues::new(),
        place: None,
    }
}

/// Ask for the picture of `time` as a view does at each frame, until
/// `done` takes what is shown.
fn look<T>(
    runtime: &PluginRuntime,
    id: &PluginId,
    time: Duration,
    mut done: impl FnMut(PluginPicture) -> Option<T>,
) -> T {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let view = view(id);
        runtime.want(&view, time);
        if let Some(taken) = done(runtime.shown(&view).1) {
            return taken;
        }
        assert!(Instant::now() < deadline, "{id} showed nothing in time");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn is_off(runtime: &PluginRuntime, id: &PluginId) -> bool {
    matches!(runtime.shown(&view(id)).1, PluginPicture::NotRunning)
}

#[test]
fn a_source_plugin_shows_its_pictures_while_it_is_on() {
    let program = env!("CARGO_BIN_EXE_openrecord-plugin-example-source");
    let (root, runtime, id) = installed("source", program);
    runtime.want(&view(&id), Duration::ZERO);
    assert!(is_off(&runtime, &id), "installed, not turned on");

    runtime.set_enabled(&id, true).unwrap();
    let size = look(&runtime, &id, Duration::ZERO, |shown| match shown {
        PluginPicture::Frame(frame) => Some(frame.size()),
        _ => None,
    });
    assert_eq!(size, (64, 36));

    let revision = runtime.shown(&view(&id)).0;
    runtime.set_enabled(&id, false).unwrap();
    assert!(is_off(&runtime, &id));
    assert_ne!(runtime.shown(&view(&id)).0, revision, "a view sees it go");
    runtime.shut_down();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_widget_plugin_shows_its_text_while_it_is_on() {
    let program = env!("CARGO_BIN_EXE_openrecord-plugin-example-widget");
    let (root, runtime, id) = installed("widget", program);
    runtime.set_enabled(&id, true).unwrap();
    let text = look(&runtime, &id, Duration::ZERO, |shown| match shown {
        PluginPicture::Text(text) => Some(text),
        _ => None,
    });
    assert!(text.starts_with("Ticks: "), "{text}");
    runtime.shut_down();
    assert!(is_off(&runtime, &id));
    let _ = std::fs::remove_dir_all(&root);
}
