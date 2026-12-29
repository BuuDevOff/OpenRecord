//! Malformed and randomized stored files (`docs/security/fuzzing.md`):
//! preferences, scene collections (the app's file and imported
//! collection files), audio routing, routing and effect presets,
//! destinations, the workspace, upload settings, the OAuth providers
//! file and settings archives.
//!
//! The seeds are the upgrade fixtures (`tests/fixtures/upgrade`), every
//! format version each file ever had, and files today's code writes.
//! The cases are those files cut at every length, then structural
//! mutations of their JSON (values of another type, negative, huge and
//! fractional numbers, long strings, keys removed, array elements
//! repeated) and now and then of their bytes. Each is opened through
//! the adapter the app uses: it must load or refuse the file (a corrupt
//! file is set aside, a newer one refused), never panic, hang or hold
//! more than a cap of memory.

#[path = "../../../tests/fuzz/alloc.rs"]
mod alloc;
#[path = "../../../tests/fuzz/harness.rs"]
mod harness;
#[path = "../../../tests/fuzz/json.rs"]
mod json;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use openrecord_application::ports::audio_routing::{
    AudioPresetCodec, AudioRoutingRepository, EffectPresetFiles,
};
use openrecord_application::ports::destinations::DestinationRepository;
use openrecord_application::ports::live::upload::{
    RelaySettings, UploadSettings, UploadSettingsStore,
};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::scenes::{SceneCollectionFiles, SceneCollectionRepository};
use openrecord_application::ports::settings_archive::SettingsArchive;
use openrecord_application::ports::workspace::WorkspaceStore;
use openrecord_storage::oauth_providers::parse_oauth_providers;
use openrecord_storage::workspace::JsonWorkspaceStore;
use openrecord_storage::{
    FsSettingsArchive, JsonAudioPresetCodec, JsonAudioRoutingRepository, JsonDestinationRepository,
    JsonEffectPresetFiles, JsonPreferencesStore, JsonSceneFiles, JsonSceneRepository,
    JsonUploadSettingsStore,
};

#[global_allocator]
static ALLOCATOR: alloc::Counting = alloc::Counting;

/// Random files of each kind unless `OPENRECORD_FUZZ_ITERATIONS` says
/// otherwise. Each case writes and opens a file.
const ITERATIONS: usize = 400;

/// Most bytes opening one file may hold at once: the stores read at
/// most a few MiB and decode them into a model a few times larger.
const CAP: usize = 64 << 20;

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A folder of its own under the system's temporary folder, removed when
/// dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "openrecord-fuzz-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    /// The folder emptied, for the next case.
    fn emptied(&self) -> &Path {
        for entry in fs::read_dir(&self.0).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                fs::remove_dir_all(&path).unwrap();
            } else {
                fs::remove_file(&path).unwrap();
            }
        }
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Every fixture of `kind` under `tests/fixtures/upgrade`.
fn fixtures(kind: &str) -> Vec<Vec<u8>> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/upgrade")
        .join(kind);
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    paths.sort();
    let seeds: Vec<Vec<u8>> = paths.iter().map(|path| fs::read(path).unwrap()).collect();
    assert!(!seeds.is_empty(), "no fixture of {kind}");
    seeds
}

/// Writes each case as `name` in a folder of its own, then runs `open`
/// on its path under the memory cap.
fn check_file(kind: &'static str, seeds: Vec<Vec<u8>>, name: &'static str, open: fn(&Path)) {
    let dir = TempDir::new(kind);
    json::check(kind, seeds, ITERATIONS, move |input| {
        let path = dir.emptied().join(name);
        fs::write(&path, input).unwrap();
        alloc::bounded(kind, CAP, || open(&path));
    });
}

#[test]
fn fuzz_preferences() {
    check_file(
        "preferences",
        fixtures("preferences"),
        "preferences.json",
        |path| {
            if let Ok(opened) = JsonPreferencesStore::open(path) {
                let store = opened.store;
                let _ = store.appearance();
                // Saving writes every preference read back.
                if let Ok(checks) = store.checks_for_updates() {
                    let _ = store.save_checks_for_updates(checks);
                }
            }
        },
    );
}

#[test]
fn fuzz_scene_collections() {
    check_file("scenes", fixtures("scenes"), "scenes.json", |path| {
        if let Ok(opened) = JsonSceneRepository::open(path) {
            if let Ok(Some(document)) = opened.repository.load() {
                let _ = opened.repository.save(&document);
            }
        }
    });
}

#[test]
fn fuzz_imported_scene_collection_files() {
    check_file("scene import", fixtures("scenes"), "import.json", |path| {
        if let Ok(document) = SceneCollectionFiles::read(&JsonSceneFiles::new(), path) {
            let _ = SceneCollectionFiles::write(
                &JsonSceneFiles::new(),
                &path.with_extension("out.json"),
                &document,
            );
        }
    });
}

#[test]
fn fuzz_audio_routing() {
    check_file(
        "audio routing",
        fixtures("audio-routing"),
        "audio-routing.json",
        |path| {
            if let Ok(opened) = JsonAudioRoutingRepository::open(path) {
                if let Ok(state) = opened.repository.load() {
                    let _ = opened.repository.save(&state);
                }
            }
        },
    );
}

#[test]
fn fuzz_routing_presets() {
    json::check(
        "routing presets",
        fixtures("audio-routing-preset"),
        ITERATIONS * 4,
        |input| {
            alloc::bounded("routing presets", CAP, || {
                if let Ok(preset) = JsonAudioPresetCodec.decode(input) {
                    let _ = JsonAudioPresetCodec.encode(&preset);
                }
            });
        },
    );
}

#[test]
fn fuzz_effect_presets() {
    check_file(
        "effect presets",
        fixtures("effect-preset"),
        "preset.json",
        |path| {
            if let Ok(preset) = JsonEffectPresetFiles.read(path) {
                let _ = JsonEffectPresetFiles.write(&path.with_extension("out.json"), &preset);
            }
        },
    );
}

#[test]
fn fuzz_destinations() {
    check_file(
        "destinations",
        fixtures("destinations"),
        "destinations.json",
        |path| {
            if let Ok(opened) = JsonDestinationRepository::open(path) {
                if let Ok(list) = opened.repository.list() {
                    if let Some(first) = list.into_iter().next() {
                        let _ = opened.repository.upsert(first);
                    }
                }
            }
        },
    );
}

#[test]
fn fuzz_the_workspace() {
    check_file(
        "workspace",
        fixtures("workspace"),
        "workspace.json",
        |path| {
            if let Ok(opened) = JsonWorkspaceStore::open(path) {
                if let Ok(state) = opened.store.load() {
                    let _ = opened.store.save(&state);
                }
            }
        },
    );
}

#[test]
fn fuzz_upload_settings() {
    let dir = TempDir::new("upload-seed");
    let path = dir.emptied().join("upload.json");
    let store = JsonUploadSettingsStore::open(&path).unwrap().store;
    store
        .save(&UploadSettings {
            upload_kbps: Some(20_000),
            relay: Some(RelaySettings {
                enabled: true,
                url: "rtmps://127.0.0.1:4443/live".to_owned(),
            }),
        })
        .unwrap();
    let seed = fs::read(&path).unwrap();
    check_file("upload settings", vec![seed], "upload.json", |path| {
        if let Ok(opened) = JsonUploadSettingsStore::open(path) {
            if let Ok(settings) = opened.store.load() {
                let _ = opened.store.save(&settings);
            }
        }
    });
}

#[test]
fn fuzz_the_oauth_providers_file() {
    let seed = br#"{
      "format": "openrecord.oauth-providers",
      "version": 1,
      "providers": {
        "twitch": {
          "authorization_endpoint": "https://id.example.test/authorize",
          "token_endpoint": "https://id.example.test/token",
          "revocation_endpoint": "https://id.example.test/revoke",
          "client_id": "client-1",
          "scopes": ["a:b"],
          "redirect": { "host": "localhost", "port": 3000, "path": "/cb" }
        },
        "youtube": {
          "authorization_endpoint": "https://id.example.test/auth",
          "token_endpoint": "https://id.example.test/token",
          "client_id": "client-2",
          "extra_authorization_parameters": { "access_type": "offline" }
        }
      }
    }"#;
    assert!(parse_oauth_providers(std::str::from_utf8(seed).unwrap()).is_ok());
    json::check(
        "oauth providers",
        vec![seed.to_vec()],
        ITERATIONS * 4,
        |input| {
            alloc::bounded("oauth providers", CAP, || {
                if let Ok(text) = std::str::from_utf8(input) {
                    let _ = parse_oauth_providers(text);
                }
            });
        },
    );
}

/// Settings archives, checked for import as Settings does before it
/// schedules one; the check reads every file the archive holds.
#[test]
fn fuzz_settings_archives() {
    check_file(
        "settings archive",
        fixtures("settings-export"),
        "settings.json",
        |path| {
            thread_local! {
                static DIRS: (TempDir, TempDir) =
                    (TempDir::new("archive-config"), TempDir::new("archive-scratch"));
            }
            DIRS.with(|(config, scratch)| {
                let archive = FsSettingsArchive::with_scratch(config.emptied(), scratch.emptied());
                let _ = archive.check_import(path);
            });
        },
    );
}
