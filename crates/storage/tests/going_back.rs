//! After an update, the settings files of the version before are still
//! there for whoever goes back to it: the first save of an older format in
//! a newer one keeps the file as it was, beside itself, byte for byte.
//!
//! The files are the upgrade fixtures (`tests/fixtures/upgrade`), as the
//! builds of their versions wrote them, opened through the adapters the
//! app uses.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use openrecord_application::ports::audio_routing::AudioRoutingRepository;
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::workspace::WorkspaceStore;
use openrecord_storage::paths::PREFERENCES_FILE;
use openrecord_storage::workspace::{JsonWorkspaceStore, WORKSPACE_FILE};
use openrecord_storage::{JsonAudioRoutingRepository, JsonPreferencesStore, AUDIO_ROUTING_FILE};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A folder of this test, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "openrecord-going-back-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Save twice through `save` over the file `name` holding `old` in format
/// `version`, and check that the old file, and it alone, was kept.
fn kept_once(name: &str, version: u64, old: &[u8], save: impl Fn(&Path)) {
    let dir = TempDir::new();
    let path = dir.0.join(name);
    fs::write(&path, old).unwrap();
    save(&path);
    save(&path);
    assert_ne!(fs::read(&path).unwrap(), old, "{name} was saved again");
    let copy = format!("{name}.v{version}");
    let mut names: Vec<String> = fs::read_dir(&dir.0)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, [name.to_owned(), copy.clone()]);
    assert!(fs::read(dir.0.join(copy)).unwrap() == old, "{name} changed");
}

#[test]
fn the_settings_of_the_version_before_an_update_are_kept_beside_the_new_ones() {
    kept_once(
        PREFERENCES_FILE,
        29,
        include_bytes!("fixtures/upgrade/preferences/v29.json"),
        |path| {
            let store = JsonPreferencesStore::open(path).unwrap().store;
            store.save_checks_for_updates(false).unwrap();
        },
    );
    kept_once(
        AUDIO_ROUTING_FILE,
        11,
        include_bytes!("fixtures/upgrade/audio-routing/v11.json"),
        |path| {
            let repository = JsonAudioRoutingRepository::open(path).unwrap().repository;
            let mut state = repository.load().unwrap();
            state.presets.pop();
            repository.save(&state).unwrap();
        },
    );
    kept_once(
        WORKSPACE_FILE,
        1,
        include_bytes!("fixtures/upgrade/workspace/v1.json"),
        |path| {
            let store = JsonWorkspaceStore::open(path).unwrap().store;
            store.save(&store.load().unwrap()).unwrap();
        },
    );
}
