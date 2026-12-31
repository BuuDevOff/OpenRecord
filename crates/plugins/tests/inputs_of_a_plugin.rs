//! What a plugin that shows the keys is told, through the runtime the app
//! uses (ADR-0461): installed with its permission, shown as a source, with a
//! system that is made up. No test reads a keyboard.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openrecord_application::ports::input_watch::{
    InputEvent, InputKinds, InputSink, InputUnavailable, InputWatch, InputWatcher,
};
use openrecord_application::ports::plugin_host::PluginHostPort;
use openrecord_application::ports::plugin_pictures::{PluginPicture, PluginPictures, PluginView};
use openrecord_application::services::input_share::InputShare;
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

/// A computer whose keys the test presses.
#[derive(Default)]
struct Fake {
    sink: Arc<Mutex<Option<Arc<dyn InputSink>>>>,
}

impl InputWatcher for Fake {
    fn unavailable(&self) -> Option<InputUnavailable> {
        None
    }

    fn watch(
        &self,
        kinds: InputKinds,
        sink: Arc<dyn InputSink>,
    ) -> Result<InputWatch, InputUnavailable> {
        assert!(kinds.keyboard && !kinds.mouse && !kinds.gamepads);
        sink.private(false);
        *self.sink.lock().unwrap() = Some(sink);
        let sink = Arc::clone(&self.sink);
        Ok(InputWatch::new(move || *sink.lock().unwrap() = None))
    }
}

struct Rig {
    root: PathBuf,
    runtime: PluginRuntime,
    view: PluginView,
    share: Arc<InputShare>,
    sink: Arc<Mutex<Option<Arc<dyn InputSink>>>>,
}

/// The example plugin, installed from a manifest for host API `host_api`
/// and turned on.
fn rig(name: &str, host_api: &str, watcher: Option<Fake>) -> Rig {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("inputs")
        .join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let description = root.join("plugin.json");
    write_description(&description, host_api);
    let key = SigningKey::from_seed(&[45; 32]);
    let program = PathBuf::from(env!("CARGO_BIN_EXE_openrecord-plugin-example"));
    let programs = [(Target::current().unwrap(), program)];
    let package = pack(&description, &programs, &root.join("package"), &key).unwrap();
    let publisher = Publisher {
        name: "Open Record examples".into(),
        key: key.public_key(),
        id_prefix: None,
    };
    let trust = TrustStore::new(None, vec![publisher]).unwrap();
    let host = PackageHost::open(HostConfig::new(root.join("data"), trust)).unwrap();
    let review = host.review(&package).unwrap();
    let id = review.manifest.id.clone();
    let granted = review.manifest.capabilities.clone();
    host.install(review, &granted).unwrap();
    let data = host.data_folder(&id);
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("example-mode"), "inputs").unwrap();

    let sink = watcher
        .as_ref()
        .map_or_default(|fake| Arc::clone(&fake.sink));
    let share =
        Arc::new(watcher.map_or_else(InputShare::default, |fake| InputShare::new(Arc::new(fake))));
    let runtime = PluginRuntime::new(Arc::new(host), Arc::default());
    let runtime = runtime.with_inputs(Arc::clone(&share));
    runtime.set_enabled(&id, true).unwrap();
    Rig {
        root,
        runtime,
        view: view(id),
        share,
        sink,
    }
}

fn write_description(path: &Path, host_api: &str) {
    let text = format!(
        r#"{{
  "format": "openrecord.plugin",
  "version": 6,
  "id": "org.openrecord.example",
  "name": "Keys",
  "plugin_version": "1.0.0",
  "publisher": "Open Record",
  "license": "MIT",
  "kind": "media-process",
  "host_api": "{host_api}",
  "capabilities": ["video-source", "input-events"]
}}"#
    );
    std::fs::write(path, text).unwrap();
}

fn view(plugin: PluginId) -> PluginView {
    PluginView {
        plugin,
        settings: SettingValues::new(),
        place: None,
    }
}

impl Rig {
    /// Show the plugin as a scene does until it says `text`.
    fn until(&self, text: &str) {
        self.show_until(|rig| {
            matches!(rig.runtime.shown(&rig.view).1, PluginPicture::Text(shown) if *shown == *text)
        });
    }

    fn show_until(&self, done: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + PATIENCE;
        while !done(self) {
            assert!(Instant::now() < deadline, "not in time");
            self.runtime.want(&self.view, Duration::from_secs(1));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn is_watched(&self) -> bool {
        self.sink.lock().unwrap().is_some()
    }

    fn press(&self, code: &'static str, down: bool) {
        let sink = self.sink.lock().unwrap().clone().expect("watched");
        sink.event(InputEvent::Key { code, down });
    }

    fn private(&self, private: bool) {
        let sink = self.sink.lock().unwrap().clone().expect("watched");
        sink.private(private);
    }

    fn end(self) {
        self.runtime.shut_down();
        assert!(!self.is_watched(), "nothing is watched once it is off");
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn a_plugin_is_told_while_it_is_shown_and_the_user_lets_it() {
    let rig = rig("told", "0.1.4", Some(Fake::default()));
    rig.show_until(Rig::is_watched);
    assert_eq!(rig.share.status().plugins, ["Keys"]);
    rig.press("KeyA", true);
    rig.press("KeyB", true);
    rig.until("2 held");
    rig.press("KeyA", true);
    rig.press("KeyA", false);
    rig.until("1 held");

    // A password.
    rig.private(true);
    rig.until("paused");
    rig.press("KeyC", true);
    rig.private(false);
    rig.until("0 held");
    rig.press("KeyC", true);
    rig.press("KeyC", false);
    rig.press("KeyD", true);
    rig.until("1 held");

    // The user hides them.
    rig.share.hide(true);
    rig.until("paused");
    rig.show_until(|rig| !rig.is_watched());
    rig.share.hide(false);
    rig.until("0 held");

    // Nobody shows it any more.
    let deadline = Instant::now() + PATIENCE;
    while rig.is_watched() {
        assert!(Instant::now() < deadline, "still watched");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!rig.share.status().is_shown());
    rig.end();
}

#[test]
fn a_plugin_for_an_earlier_host_api_is_not_told() {
    let rig = rig("earlier", "0.1.3", Some(Fake::default()));
    rig.show_until(|rig| {
        let media = rig.runtime.host().media(&rig.view.plugin);
        media.is_running()
    });
    // Long enough for its request to be answered, several times over.
    let since = Instant::now();
    rig.show_until(|_| since.elapsed() > Duration::from_millis(500));
    assert!(!rig.is_watched());
    assert!(!rig.share.status().is_shown());
    rig.end();
}

#[test]
fn where_the_system_tells_nothing_the_interface_says_why() {
    let rig = rig("nowhere", "0.1.4", None);
    rig.show_until(|rig| rig.share.status().is_shown());
    let status = rig.share.status();
    assert_eq!(status.problem, Some(InputUnavailable::NotInThisBuild));
    rig.end();
}
