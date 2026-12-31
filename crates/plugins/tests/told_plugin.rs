//! What a plugin process is told over its real pipe, through the runtime
//! the app uses: what plays (ADR-0460), the scenes and the actions the user
//! asks for (ADR-0462). The example plugin stores what it is told. The
//! system's part is a stand-in: nothing of this computer is read.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openrecord_application::ports::media_sessions::{
    MediaSessionError, MediaSessions, MediaWatch, NowPlaying, Tell,
};
use openrecord_application::ports::plugin_host::PluginHostPort;
use openrecord_application::ports::scene_names::{SceneNames, ScenesNow};
use openrecord_application::services::plugin_actions::{ActionId, PluginActions};
use openrecord_application::services::plugin_catalog::{PluginEventKind, PluginEvents};
use openrecord_domain::plugin::{
    Capability, PluginId, PluginKind, PluginLimits, PluginManifest, PluginVersion, VersionRange,
};
use openrecord_plugins::host::{HostConfig, PackageHost};
use openrecord_plugins::manifest::{encode, Entry, PackageFile, PackagePath, Target};
use openrecord_plugins::package::write_package;
use openrecord_plugins::runtime::{PluginRuntime, Sources, STORE_FOLDER};
use openrecord_plugins::signature::SigningKey;
use openrecord_plugins::trust::{Publisher, TrustStore};

const EXAMPLE: &str = env!("CARGO_BIN_EXE_openrecord-plugin-example");

/// How long a test waits for the plugin before it fails: long, so a loaded
/// machine does not fail it.
const PATIENCE: Duration = Duration::from_secs(60);

/// A player nobody hears, watched or not.
#[derive(Default)]
struct Player {
    tell: Arc<Mutex<Option<Tell>>>,
    unavailable: bool,
}

impl std::fmt::Debug for Player {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Player")
    }
}

struct Watched(Arc<Mutex<Option<Tell>>>);

impl Drop for Watched {
    fn drop(&mut self) {
        *self.0.lock().unwrap() = None;
    }
}

impl MediaSessions for Player {
    fn watch(&self, tell: Tell) -> Result<MediaWatch, MediaSessionError> {
        if self.unavailable {
            return Err(MediaSessionError::Unavailable);
        }
        tell(None);
        *self.tell.lock().unwrap() = Some(tell);
        Ok(MediaWatch::new(Watched(Arc::clone(&self.tell))))
    }
}

impl Player {
    fn is_watched(&self) -> bool {
        self.tell.lock().unwrap().is_some()
    }

    fn plays(&self, title: &str, art: usize) {
        let playing = NowPlaying {
            player: "Player".into(),
            title: title.into(),
            artist: String::new(),
            album: String::new(),
            playing: true,
            position: Duration::ZERO,
            length: Duration::ZERO,
            at: Instant::now(),
            art: Some(vec![7; art].into()),
        };
        self.tell.lock().unwrap().as_ref().unwrap()(Some(playing));
    }
}

#[derive(Debug, Default)]
struct Scenes(Mutex<(u64, ScenesNow)>);

impl Scenes {
    fn show(&self, name: &str) {
        let mut now = self.0.lock().unwrap();
        now.0 += 1;
        now.1 = ScenesNow {
            active: Some(name.into()),
            names: vec!["Game".into(), "Pause".into()],
        };
    }
}

impl SceneNames for Scenes {
    fn revision(&self) -> (u64, u64) {
        (self.0.lock().unwrap().0, 0)
    }

    fn now(&self) -> ScenesNow {
        self.0.lock().unwrap().1.clone()
    }
}

struct Rig {
    root: PathBuf,
    runtime: PluginRuntime,
    events: Arc<PluginEvents>,
    player: Arc<Player>,
    scenes: Arc<Scenes>,
    actions: Arc<PluginActions>,
}

fn id() -> PluginId {
    PluginId::parse("org.openrecord.example").unwrap()
}

fn package(
    root: &Path,
    key: &SigningKey,
    host_api: PluginVersion,
    more: &[Capability],
) -> (PathBuf, Vec<Capability>) {
    let entry = if cfg!(windows) {
        "bin/example.exe"
    } else {
        "bin/example"
    };
    let binary = std::fs::read(EXAMPLE).unwrap();
    let mut capabilities = vec![
        Capability::Notify,
        Capability::Storage { quota_bytes: 4096 },
        Capability::ReadScenes,
        Capability::MediaSession,
        Capability::Hotkeys,
    ];
    capabilities.extend_from_slice(more);
    let manifest = PluginManifest {
        id: id(),
        name: "Example".into(),
        version: PluginVersion::new(1, 0, 0),
        publisher: "Open Record examples".into(),
        license: "MIT".into(),
        kind: PluginKind::MediaProcess,
        host_api: VersionRange::compatible_with(host_api),
        capabilities: capabilities.clone(),
        limits: PluginLimits::DEFAULT,
    };
    let target = Target::current().unwrap();
    let path = PackagePath::parse(entry).unwrap();
    let files = [PackageFile::of(entry, &binary).unwrap()];
    let bytes = encode(&manifest, &Entry::PerTarget(vec![(target, path)]), &files);
    let folder = root.join("package");
    let package = write_package(&folder, &bytes, &[(entry, &binary)], Some(key)).unwrap();
    (package, capabilities)
}

fn rig(name: &str, host_api: PluginVersion, unavailable: bool) -> Rig {
    rig_asking(name, host_api, unavailable, &[])
}

/// [`rig`] whose plugin also asks for `more`.
fn rig_asking(name: &str, host_api: PluginVersion, unavailable: bool, more: &[Capability]) -> Rig {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("told-plugin")
        .join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let key = SigningKey::from_seed(&[45; 32]);
    let publisher = Publisher {
        name: "Open Record examples".into(),
        key: key.public_key(),
        id_prefix: Some("org.openrecord.".into()),
    };
    let trust = TrustStore::new(None, vec![publisher]).unwrap();
    let host = PackageHost::open(HostConfig::new(root.join("data"), trust)).unwrap();
    let (package, granted) = package(&root, &key, host_api, more);
    let review = host.review(&package).unwrap();
    host.install(review, &granted).unwrap();
    let data = host.data_folder(&id());
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("example-mode"), "told").unwrap();
    let player = Arc::new(Player {
        unavailable,
        ..Player::default()
    });
    let scenes = Arc::new(Scenes::default());
    scenes.show("Game");
    let actions = Arc::new(PluginActions::default());
    let events = Arc::new(PluginEvents::default());
    let sources = Sources {
        actions: Arc::clone(&actions),
        sessions: Arc::clone(&player) as Arc<dyn MediaSessions>,
        scenes: Some(Arc::clone(&scenes) as Arc<dyn SceneNames>),
    };
    let runtime = PluginRuntime::new(Arc::new(host), Arc::clone(&events)).with_sources(sources);
    Rig {
        root,
        runtime,
        events,
        player,
        scenes,
        actions,
    }
}

impl Rig {
    fn stored(&self, key: &str) -> Option<String> {
        let folder = self.runtime.host().data_folder(&id()).join(STORE_FOLDER);
        std::fs::read_to_string(folder.join(key)).ok()
    }

    fn wait_stored(&self, key: &str, wanted: &str) {
        wait(wanted, || self.stored(key).as_deref() == Some(wanted));
    }

    fn end(self) {
        self.runtime.shut_down();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < deadline, "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_plugin_is_told_what_plays_the_scenes_and_its_actions_while_it_runs() {
    let rig = rig("told", PluginVersion::new(0, 1, 4), false);
    assert!(!rig.player.is_watched(), "nothing runs yet");
    rig.runtime.set_enabled(&id(), true).unwrap();
    rig.wait_stored("playing", "nothing 0");
    rig.wait_stored("scenes", "Game of Game, Pause");
    assert!(rig.player.is_watched());
    // Larger than a frame, so it does not go in one.
    rig.player.plays("Song", 200_000);
    rig.wait_stored("playing", "Song 200000");
    rig.scenes.show("Pause");
    rig.wait_stored("scenes", "Pause of Game, Pause");

    wait("the action", || !rig.actions.all().is_empty());
    let offered = rig.actions.all().remove(0);
    assert_eq!(offered.plugin_name, "Example");
    assert_eq!(offered.label.in_language("fr"), "Lancer");
    assert!(rig.actions.press(&offered.id));
    rig.wait_stored("action", "start");

    rig.runtime.set_enabled(&id(), false).unwrap();
    assert_eq!(rig.actions.all(), []);
    wait("the end of the watch", || !rig.player.is_watched());
    rig.end();
}

#[test]
fn a_plugin_built_before_host_api_0_1_4_is_told_nothing_and_offers_nothing() {
    let rig = rig("before", PluginVersion::new(0, 1, 3), false);
    rig.runtime.set_enabled(&id(), true).unwrap();
    let activity = |rig: &Rig| rig.stored("greeting").is_some();
    wait("the plugin", || activity(&rig));
    std::thread::sleep(Duration::from_millis(300));
    assert!(!rig.player.is_watched());
    for key in ["playing", "scenes", "action"] {
        assert_eq!(rig.stored(key), None, "{key}");
    }
    assert_eq!(rig.actions.all(), []);
    let start = ActionId::new(id(), "start").unwrap();
    assert!(!rig.actions.press(&start));
    rig.end();
}

#[test]
fn a_system_that_does_not_tell_what_plays_is_said_once() {
    let rig = rig("unavailable", PluginVersion::new(0, 1, 4), true);
    rig.runtime.set_enabled(&id(), true).unwrap();
    rig.wait_stored("playing", "nothing 0");
    std::thread::sleep(Duration::from_millis(200));
    let events = rig.events.take();
    let said = events
        .iter()
        .filter(|event| event.kind == PluginEventKind::PlayingNotTold);
    assert_eq!(said.count(), 1, "{events:?}");
    rig.end();
}

/// What counts the viewers for the plugins starts from this: nothing looks
/// while no plugin that asked runs.
#[test]
fn the_app_hears_of_the_viewers_only_while_a_plugin_that_counts_them_runs() {
    let counter = || {
        let said = Arc::new(AtomicU32::new(0));
        let count = Arc::clone(&said);
        (said, move || {
            count.fetch_add(1, Ordering::Relaxed);
        })
    };
    let rig = rig("not-counting", PluginVersion::new(0, 1, 4), false);
    let (said, count) = counter();
    rig.runtime.when_counting(count);
    rig.runtime.set_enabled(&id(), true).unwrap();
    rig.wait_stored("playing", "nothing 0");
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(said.load(Ordering::Relaxed), 0);
    rig.end();

    let more = [Capability::ReadViewers];
    let rig = rig_asking("counting", PluginVersion::new(0, 1, 4), false, &more);
    let (said, count) = counter();
    rig.runtime.when_counting(count);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(said.load(Ordering::Relaxed), 0, "it does not run yet");
    rig.runtime.set_enabled(&id(), true).unwrap();
    wait("the word", || said.load(Ordering::Relaxed) > 0);
    rig.runtime.set_enabled(&id(), false).unwrap();
    wait("the end of the polls", || !rig.runtime.is_polling());
    let before = said.load(Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(said.load(Ordering::Relaxed), before);
    rig.end();
}
