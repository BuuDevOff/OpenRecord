//! The port contracts of `tests/contracts` (TASK.md 14.3) run against
//! the app's own adapters: the JSON files of the destinations,
//! preferences, workspace, audio routing and scenes, each opened again
//! from its file to check what a restart reads, and the ring file and
//! hybrid medium of Instant Delay, both ways the ring is written (around
//! the system cache and through it). The same contracts run against the
//! in-memory adapters in `crates/application/tests/contracts_in_memory.rs`.
//!
//! Every file is in a folder of its own under the system's temporary
//! folder. The system credential store is not run here: it writes
//! outside temporary folders (its live test is `os_credential_store_live`).

#[path = "../../../tests/contracts/medium.rs"]
mod medium;
#[path = "../../../tests/contracts/stores.rs"]
mod stores;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use openrecord_application::ports::audio_routing::AudioRoutingRepository;
use openrecord_application::ports::destinations::DestinationRepository;
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::scenes::SceneCollectionRepository;
use openrecord_application::ports::workspace::WorkspaceStore;
use openrecord_domain::audio_routing::AudioRoutingState;
use openrecord_storage::delay_ring::{FsDelayRing, HybridMedium, RingIo, RingLayout};
use openrecord_storage::workspace::JsonWorkspaceStore;
use openrecord_storage::{
    JsonAudioRoutingRepository, JsonDestinationRepository, JsonPreferencesStore,
    JsonSceneRepository,
};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A folder of its own under the system's temporary folder, removed when
/// dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "openrecord-contract-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The files left in `dir`: a store writes its own file, no other.
fn files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn json_preferences_keep_the_contract() {
    let dir = TempDir::new("preferences");
    let path = dir.file("preferences.json");
    stores::preferences(&|| {
        let store: Arc<dyn PreferencesStore> =
            Arc::new(JsonPreferencesStore::open(&path).unwrap().store);
        store
    });
    assert_eq!(files(&dir.0), ["preferences.json"]);
}

#[test]
fn json_destinations_keep_the_contract() {
    let dir = TempDir::new("destinations");
    let path = dir.file("destinations.json");
    stores::destinations(&|| {
        let store: Arc<dyn DestinationRepository> =
            Arc::new(JsonDestinationRepository::open(&path).unwrap().repository);
        store
    });
    assert_eq!(files(&dir.0), ["destinations.json"]);
}

#[test]
fn the_json_workspace_keeps_the_contract() {
    let dir = TempDir::new("workspace");
    let path = dir.file("workspace.json");
    stores::workspace(&|| {
        let store: Arc<dyn WorkspaceStore> =
            Arc::new(JsonWorkspaceStore::open(&path).unwrap().store);
        store
    });
    assert_eq!(files(&dir.0), ["workspace.json"]);
}

#[test]
fn json_audio_routing_keeps_the_contract() {
    let dir = TempDir::new("audio-routing");
    let path = dir.file("audio-routing.json");
    stores::audio_routing(
        &|| {
            let store: Arc<dyn AudioRoutingRepository> =
                Arc::new(JsonAudioRoutingRepository::open(&path).unwrap().repository);
            store
        },
        &AudioRoutingState::first_run(),
    );
    assert_eq!(files(&dir.0), ["audio-routing.json"]);
}

#[test]
fn json_scenes_keep_the_contract() {
    let dir = TempDir::new("scenes");
    let path = dir.file("scenes.json");
    stores::scenes(&|| {
        let store: Arc<dyn SceneCollectionRepository> =
            Arc::new(JsonSceneRepository::open(&path).unwrap().repository);
        store
    });
    assert_eq!(files(&dir.0), ["scenes.json"]);
}

#[test]
fn the_ring_file_keeps_the_contract() {
    for io in [RingIo::Cached, RingIo::Unbuffered] {
        let dir = TempDir::new("ring");
        let layout = RingLayout::new(64 * 1024, 4).unwrap();
        let ring = FsDelayRing::new(io).create(&dir.0, layout, 2).unwrap();
        medium::packet_medium(&ring);
        drop(ring);
        assert!(files(&dir.0).is_empty(), "the ring file is deleted with it");
    }
}

#[test]
fn the_hybrid_medium_keeps_the_contract() {
    for window in [1, 10_000, 100_000, 1 << 30] {
        let dir = TempDir::new("hybrid");
        let layout = RingLayout::new(64 * 1024, 4).unwrap();
        let ring = FsDelayRing::new(RingIo::Cached)
            .create(&dir.0, layout, 2)
            .unwrap();
        medium::packet_medium(&HybridMedium::new(Box::new(ring), window));
    }
}
