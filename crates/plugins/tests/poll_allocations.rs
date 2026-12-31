//! Polling a plugin that is told the scenes and what plays allocates
//! almost nothing while nothing changes (ADR-0256): one such plugin runs,
//! and then nothing happens for two seconds, about a hundred polls.
//!
//! A counting global allocator counts every allocation of the process
//! meanwhile: the polling thread, the threads that read the plugin's pipe
//! and this one, which sleeps. 14 were left in the runs made as this was
//! written, against 700 with a new list at each poll; where the 14 come
//! from was not looked for. A plugin that asks for the inputs is not
//! counted here: its names are still copied at each poll
//! (`PackageHost::tell_inputs`).
//!
//! It lives in a test of its own, with one test, so that nothing else is
//! counted, and because the library forbids unsafe code. The system's
//! part is a stand-in: nothing of this computer is read.

#![warn(clippy::undocumented_unsafe_blocks)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openrecord_application::ports::media_sessions::{
    MediaSessionError, MediaSessions, MediaWatch, NowPlaying, Tell,
};
use openrecord_application::ports::plugin_host::PluginHostPort;
use openrecord_application::ports::scene_names::{SceneNames, ScenesNow};
use openrecord_application::services::plugin_actions::PluginActions;
use openrecord_application::services::plugin_catalog::PluginEvents;
use openrecord_domain::plugin::{
    Capability, PluginId, PluginKind, PluginLimits, PluginManifest, PluginVersion, VersionRange,
};
use openrecord_plugins::host::{HostConfig, PackageHost};
use openrecord_plugins::manifest::{encode, Entry, PackageFile, PackagePath, Target};
use openrecord_plugins::package::write_package;
use openrecord_plugins::runtime::{PluginRuntime, Sources, POLL_EVERY, STORE_FOLDER};
use openrecord_plugins::signature::SigningKey;
use openrecord_plugins::trust::{Publisher, TrustStore};

struct Counting;

static COUNTED: AtomicBool = AtomicBool::new(false);
static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);

fn count() {
    if COUNTED.load(Ordering::Relaxed) {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
    }
}

// SAFETY: every call forwards to the system allocator with the caller's
// arguments; counting touches only two atomics.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        // SAFETY: the caller's contract is forwarded as is.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count();
        // SAFETY: the caller's contract is forwarded as is.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count();
        // SAFETY: the caller's contract is forwarded as is.
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller's contract is forwarded as is.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

const EXAMPLE: &str = env!("CARGO_BIN_EXE_openrecord-plugin-example");

/// How long the test waits for the plugin before it fails: long, so a
/// loaded machine does not fail it.
const PATIENCE: Duration = Duration::from_secs(60);

/// How long nothing happens, and the polls of that time.
const QUIET: Duration = Duration::from_secs(2);

/// The most allocations of the process while nothing happens. One for
/// each poll would be about a hundred.
const MOST: u64 = 40;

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

fn rig(name: &str, host_api: PluginVersion) -> Rig {
    let (unavailable, more) = (false, &[]);
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("poll-allocations")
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
fn polling_a_plugin_that_does_nothing_allocates_almost_nothing() {
    let rig = rig("quiet", PluginVersion::new(0, 1, 4));
    rig.runtime.set_enabled(&id(), true).unwrap();
    rig.wait_stored("playing", "nothing 0");
    rig.wait_stored("scenes", "Game of Game, Pause");
    rig.player.plays("Song", 2_000);
    rig.wait_stored("playing", "Song 2000");
    wait("the action", || !rig.actions.all().is_empty());
    assert!(rig.runtime.is_polling() && rig.player.is_watched());
    // What it stored is answered, and every buffer has its size.
    std::thread::sleep(Duration::from_millis(500));

    // The quietest of three times: a heartbeat missed on a loaded machine
    // starts the plugin again, which is not what is counted.
    let quiet = || {
        let before = ALLOCATIONS.load(Ordering::SeqCst);
        COUNTED.store(true, Ordering::SeqCst);
        std::thread::sleep(QUIET);
        COUNTED.store(false, Ordering::SeqCst);
        ALLOCATIONS.load(Ordering::SeqCst) - before
    };
    let allocations = (0..3).map(|_| quiet()).min().unwrap();
    let polls = QUIET.as_millis() / POLL_EVERY.as_millis();
    println!("allocations of the process in {QUIET:?}, about {polls} polls: {allocations}");
    assert!(rig.runtime.is_polling(), "the plugin stopped meanwhile");
    assert!(allocations <= MOST, "{allocations} allocations");

    // It is still told what changes.
    rig.scenes.show("Pause");
    rig.wait_stored("scenes", "Pause of Game, Pause");
    rig.player.plays("Other", 10);
    rig.wait_stored("playing", "Other 10");
    assert!(rig
        .events
        .take()
        .iter()
        .all(|event| event.name == "Example"));
    rig.end();
}
