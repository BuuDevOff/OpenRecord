//! Upgrade and migration tests (TASK.md section 14, ADR-0216): every older
//! format of every settings file, as the build of its version wrote it,
//! loads into today's model and is written back without losing a value.
//!
//! The files are in `tests/fixtures/upgrade`, one folder per kind of file
//! and one file per format version; their `README.md` says which commit
//! wrote each one and how. They are never edited: a format change adds a
//! file, it does not touch the old ones.
//!
//! Each fixture is copied to a temporary folder (a file that does not
//! read is moved aside, so a fixture is never opened in place), opened
//! through the adapter the app uses, checked to read as something other
//! than the defaults, saved again by today's code, and compared: every
//! value of the old file must be in the new one, at the same place (no
//! format so far moved or renamed a field; one that does will list the
//! places it moved here). The new file must carry the version today's
//! code writes.
//!
//! A guard requires a fixture for every version older than the one
//! today's code writes, so that raising a format's version without adding
//! the last version's fixture fails here.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use openrecord_application::ports::audio_routing::{
    AudioPresetCodec, AudioRoutingRepository, EffectPresetFiles,
};
use openrecord_application::ports::destinations::{CredentialStore, DestinationRepository};
use openrecord_application::ports::preferences::{ClipPreferences, PreferencesStore};
use openrecord_application::ports::recorder::RecordingCodec;
use openrecord_application::ports::scenes::{SceneCollectionFiles, SceneCollectionRepository};
use openrecord_application::ports::settings_archive::{PendingSettings, SettingsArchive};
use openrecord_application::ports::workspace::WorkspaceStore;
use openrecord_domain::audio_routing::AudioRoutingState;
use openrecord_storage::paths::{DESTINATIONS_FILE, PREFERENCES_FILE, SCENES_FILE};
use openrecord_storage::workspace::{JsonWorkspaceStore, WORKSPACE_FILE};
use openrecord_storage::{
    apply_pending, FsSettingsArchive, JsonAudioPresetCodec, JsonAudioRoutingRepository,
    JsonDestinationRepository, JsonEffectPresetFiles, JsonPreferencesStore, JsonSceneFiles,
    JsonSceneRepository, AUDIO_ROUTING_FILE,
};
use serde_json::Value;

// --- fixtures ----------------------------------------------------------------

/// One checked-in file of an older (or the current) format.
struct Fixture {
    /// Its path under `tests/fixtures/upgrade`.
    name: &'static str,
    bytes: &'static [u8],
}

macro_rules! fixtures {
    ($dir:literal: $($file:literal),+ $(,)?) => {
        &[$(Fixture {
            name: concat!($dir, "/", $file),
            bytes: include_bytes!(concat!("fixtures/upgrade/", $dir, "/", $file)),
        }),+]
    };
}

const PREFERENCES: &[Fixture] = fixtures!("preferences":
    "v1.json", "v2.json", "v3-recordings-folder.json", "v3-virtual-camera.json",
    "v3-update-check.json", "v3-pointer-light.json", "v4.json", "v5.json", "v6.json",
    "v7.json", "v8.json", "v9.json", "v10.json", "v11.json", "v12.json", "v13.json",
    "v14.json", "v15.json", "v16.json", "v17.json", "v18.json", "v19.json", "v20.json",
    "v21.json", "v22.json", "v23.json", "v24.json", "v25.json",
    "v26.json", "v27.json", "v28.json", "v29.json", "v30.json", "v31.json",
    "v32.json",
    "v33.json", "v34.json", "v35.json", "v36.json", "v37.json", "v38.json",
);

const AUDIO_ROUTING: &[Fixture] = fixtures!("audio-routing":
    "v1.json", "v2.json", "v3.json", "v3-effect-presets.json", "v4.json", "v5.json", "v6.json", "v7.json", "v8.json",
    "v9.json", "v10.json", "v11.json", "v12.json", "v13.json", "v14.json",
);

const ROUTING_PRESETS: &[Fixture] = fixtures!("audio-routing-preset":
    "v1.json", "v2.json", "v3.json", "v4.json", "v5.json", "v6.json", "v7.json", "v8.json",
    "v9.json", "v10.json", "v11.json", "v12.json", "v13.json", "v14.json",
);

const EFFECT_PRESETS: &[Fixture] = fixtures!("effect-preset":
    "v3.json", "v4.json", "v5.json", "v6.json", "v7.json", "v8.json", "v9.json", "v10.json",
    "v11.json", "v12.json", "v13.json", "v14.json",
);

const SCENES: &[Fixture] = fixtures!("scenes":
    "v1.json", "v2.json", "v3.json", "v4.json", "v5.json", "v6.json", "v7.json", "v8.json",
    "v9.json", "v10.json", "v11.json", "v12.json", "v13.json", "v14.json", "v15.json", "v16.json",
    "v17.json", "v18.json", "v19.json", "v20.json", "v21.json", "v22.json", "v23.json",
);

const DESTINATIONS: &[Fixture] =
    fixtures!("destinations": "v1.json", "v2.json", "v3.json", "v4.json");

const WORKSPACE: &[Fixture] = fixtures!("workspace": "v1.json", "v2.json");

const SETTINGS_ARCHIVE: &[u8] =
    include_bytes!("fixtures/upgrade/settings-export/v1-with-oldest-files.json");

// --- helpers -------------------------------------------------------------------

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A folder of its own under the system's temporary folder, removed when
/// dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "openrecord-upgrade-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The fixture's bytes as this system can read them: the recordings
/// folder of the preferences fixtures is a Windows path, written on
/// Windows, and only an absolute path is a valid folder.
fn bytes_here(fixture: &Fixture) -> Vec<u8> {
    let text = std::str::from_utf8(fixture.bytes).expect("fixtures are UTF-8");
    if cfg!(windows) {
        text.as_bytes().to_vec()
    } else {
        text.replace(r#""D:\\Recordings""#, r#""/srv/Recordings""#)
            .into_bytes()
    }
}

fn json(bytes: &[u8], what: &str) -> Value {
    serde_json::from_slice(bytes).unwrap_or_else(|error| panic!("{what}: not JSON: {error}"))
}

fn version_of(value: &Value) -> u64 {
    value["version"].as_u64().expect("a version number")
}

/// Every value of `old` is in `new` at the same place.
fn assert_kept(what: &str, old: &Value, new: &Value) {
    let lost = lost_values(old, new);
    assert!(
        lost.is_empty(),
        "{what}: values of the old file lost or changed when today's code wrote it again:\n{}",
        lost.join("\n")
    );
}

/// Where a value of `old` is missing or different in `new`, one line
/// each. The root `version` is left out: it is meant to change.
fn lost_values(old: &Value, new: &Value) -> Vec<String> {
    let mut lost = Vec::new();
    compare("", old, new, &mut lost);
    lost
}

fn compare(path: &str, old: &Value, new: &Value, lost: &mut Vec<String>) {
    match (old, new) {
        (Value::Object(old), Value::Object(new)) => {
            for (key, old_value) in old {
                if path.is_empty() && key == "version" {
                    continue;
                }
                let here = format!("{path}/{key}");
                match new.get(key) {
                    Some(new_value) => compare(&here, old_value, new_value, lost),
                    None => lost.push(format!("{here}: missing (was {old_value})")),
                }
            }
        }
        (Value::Array(old), Value::Array(new)) => {
            if old.len() != new.len() {
                lost.push(format!("{path}: {} items, then {}", old.len(), new.len()));
                return;
            }
            for (index, (old, new)) in old.iter().zip(new).enumerate() {
                compare(&format!("{path}/{index}"), old, new, lost);
            }
        }
        (Value::Number(old), Value::Number(new)) => {
            let (a, b) = (old.as_f64().unwrap(), new.as_f64().unwrap());
            if (a - b).abs() > 1e-9 * a.abs().max(b.abs()).max(1.0) {
                lost.push(format!("{path}: {old}, then {new}"));
            }
        }
        _ if old == new => {}
        _ => lost.push(format!("{path}: {old}, then {new}")),
    }
}

/// The versions from `first` to below `current` that no fixture has.
fn missing_versions(fixtures: &[Fixture], first: u64, current: u64) -> Vec<u64> {
    let versions: BTreeSet<u64> = fixtures
        .iter()
        .map(|fixture| version_of(&json(fixture.bytes, fixture.name)))
        .collect();
    assert!(
        versions.iter().all(|&version| version <= current),
        "a fixture is newer than version {current}, the one today's code writes"
    );
    (first..current)
        .filter(|version| !versions.contains(version))
        .collect()
}

/// Every version from `first` to below `current` has a fixture.
fn assert_every_older_version(what: &str, fixtures: &[Fixture], first: u64, current: u64) {
    let missing = missing_versions(fixtures, first, current);
    assert!(
        missing.is_empty(),
        "{what}: today's code writes version {current}; add a fixture of version(s) {missing:?} \
         (see tests/fixtures/upgrade/README.md)"
    );
}

#[test]
fn the_comparison_finds_lost_and_changed_values() {
    let old = serde_json::json!({
        "version": 1,
        "a": { "b": 1.5, "c": [1, 2], "d": "x" },
        "e": null,
    });
    let same_and_more = serde_json::json!({
        "version": 2,
        "a": { "b": 1.5, "c": [1, 2], "d": "x", "new": true },
        "e": null,
    });
    assert_eq!(lost_values(&old, &same_and_more), Vec::<String>::new());
    let changed = serde_json::json!({
        "version": 2,
        "a": { "b": 1.25, "c": [1], "d": "y" },
    });
    assert_eq!(
        lost_values(&old, &changed),
        [
            "/a/b: 1.5, then 1.25",
            "/a/c: 2 items, then 1",
            "/a/d: \"x\", then \"y\"",
            "/e: missing (was null)",
        ]
    );
}

#[test]
fn the_guard_names_a_version_without_a_fixture() {
    let fixtures = [
        Fixture {
            name: "one",
            bytes: br#"{"version": 1}"#,
        },
        Fixture {
            name: "three",
            bytes: br#"{"version": 3}"#,
        },
    ];
    assert_eq!(missing_versions(&fixtures, 1, 3), [2]);
    assert_eq!(missing_versions(&fixtures, 1, 4), [2]);
    assert_eq!(missing_versions(&fixtures[..1], 1, 2), Vec::<u64>::new());
}

// --- preferences -------------------------------------------------------------

/// Open the fixture, check it read, save it again and give the new file.
fn rewrite_preferences(fixture: &Fixture) -> Value {
    let dir = TempDir::new("prefs");
    let path = dir.path().join(PREFERENCES_FILE);
    fs::write(&path, bytes_here(fixture)).unwrap();
    let opened = JsonPreferencesStore::open(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", fixture.name));
    assert_eq!(opened.set_aside, None, "{} read as corrupt", fixture.name);
    let store = opened.store;
    assert!(
        store.appearance().unwrap().is_some(),
        "{}: its appearance was not read",
        fixture.name
    );
    // Saving one preference writes them all.
    store
        .save_checks_for_updates(store.checks_for_updates().unwrap())
        .unwrap();
    let new = json(&fs::read(&path).unwrap(), fixture.name);
    // And the file today's code wrote reads back the same.
    let again = JsonPreferencesStore::open(&path).unwrap();
    assert_eq!(again.set_aside, None);
    assert_eq!(
        again.store.appearance().unwrap(),
        store.appearance().unwrap()
    );
    new
}

fn current_preferences_version() -> u64 {
    let dir = TempDir::new("prefs-current");
    let path = dir.path().join(PREFERENCES_FILE);
    let store = JsonPreferencesStore::open(&path).unwrap().store;
    store.save_checks_for_updates(true).unwrap();
    version_of(&json(&fs::read(&path).unwrap(), "today's preferences"))
}

#[test]
fn every_preferences_version_loads_and_keeps_its_values() {
    let current = current_preferences_version();
    assert_every_older_version("preferences", PREFERENCES, 1, current);
    for fixture in PREFERENCES {
        let old = json(&bytes_here(fixture), fixture.name);
        let new = rewrite_preferences(fixture);
        assert_eq!(version_of(&new), current, "{}", fixture.name);
        assert_kept(fixture.name, &old, &new);
    }
}

/// The store of the preferences fixture `name`.
fn open(name: &str) -> JsonPreferencesStore {
    let fixture = PREFERENCES
        .iter()
        .find(|fixture| fixture.name == name)
        .unwrap();
    let dir = TempDir::new("prefs-fields");
    let path = dir.path().join(PREFERENCES_FILE);
    fs::write(&path, bytes_here(fixture)).unwrap();
    // The store holds what it read; the folder may go.
    JsonPreferencesStore::open(&path).unwrap().store
}

#[test]
fn the_preferences_fields_of_versions_1_to_19_read_into_the_model() {
    // Version 1 had no `opaque_canvases`: on, its default.
    let v1 = open("preferences/v1.json");
    assert!(v1.appearance().unwrap().unwrap().opaque_canvases);
    assert!(v1.checks_for_updates().unwrap());
    // The early version 3 files each kept their own extra field.
    assert!(open("preferences/v3-recordings-folder.json")
        .recordings_folder()
        .unwrap()
        .is_some());
    assert!(open("preferences/v3-virtual-camera.json")
        .camera_name()
        .unwrap()
        .is_some());
    assert!(!open("preferences/v3-update-check.json")
        .checks_for_updates()
        .unwrap());
    assert!(
        open("preferences/v3-pointer-light.json")
            .appearance()
            .unwrap()
            .unwrap()
            .pointer_sheen
    );
    let v7 = open("preferences/v7.json");
    assert!(v7.file_name_template().unwrap().is_some());
    assert!(open("preferences/v8.json")
        .disk_space_limits()
        .unwrap()
        .is_some());
    assert!(open("preferences/v9.json").canvas_set().unwrap().is_some());
    assert!(open("preferences/v10.json")
        .audio_routing_mode()
        .unwrap()
        .is_some());
    let v11 = open("preferences/v11.json");
    assert!(v11.recording_container().unwrap().is_some());
    assert!(v11.replay_preferences().unwrap().is_some());
    assert!(open("preferences/v12.json")
        .display_settings()
        .unwrap()
        .is_some());
    assert!(!open("preferences/v13.json")
        .hotkey_overrides()
        .unwrap()
        .is_empty());
    assert!(open("preferences/v14.json")
        .file_splitting()
        .unwrap()
        .is_some());
    assert!(open("preferences/v15.json")
        .recording_selection()
        .unwrap()
        .is_some());
    assert!(open("preferences/v16.json")
        .window_placement()
        .unwrap()
        .is_some());
    assert!(open("preferences/v17.json")
        .adaptive_policy()
        .unwrap()
        .is_some_and(|policy| policy.enabled));
    assert!(open("preferences/v19.json")
        .delay_folder()
        .unwrap()
        .is_some());
}

#[test]
fn the_preferences_fields_since_version_20_read_into_the_model() {
    assert_eq!(
        open("preferences/v20.json")
            .interface_language()
            .unwrap()
            .as_deref(),
        Some("fr")
    );
    assert!(open("preferences/v21.json")
        .background_hotkeys()
        .unwrap()
        .contains("production::ToggleRecord"));
    // Before version 22, system notifications read as on.
    assert!(open("preferences/v21.json").system_notifications().unwrap());
    assert!(!open("preferences/v22.json").system_notifications().unwrap());
    // Before version 23, no encoder settings: the encoder's defaults.
    assert_eq!(open("preferences/v22.json").output_video().unwrap(), None);
    assert!(open("preferences/v23.json")
        .output_video()
        .unwrap()
        .is_some());
    // Before version 24, one delay for all and no minimum.
    assert_eq!(open("preferences/v23.json").delay_plan().unwrap(), None);
    let v24 = open("preferences/v24.json");
    assert!(v24.delay_plan().unwrap().is_some());
    // Before version 25, no delay policy and no shortcut of a preset.
    assert_eq!(v24.delay_policy().unwrap(), None);
    assert!(v24
        .delay_preferences()
        .unwrap()
        .is_some_and(|delay| delay.presets.iter().all(|preset| preset.keys.is_none())));
    // Before version 26, Competitive Protection followed the platforms.
    let v25 = open("preferences/v25.json");
    assert!(v25.delay_policy().unwrap().is_some());
    let plan = v25.delay_plan().unwrap().expect("a plan");
    assert_ne!(plan.destinations.len(), 0);
    assert!(plan
        .destinations
        .iter()
        .all(|kept| kept.protected.is_none()));
    // Before version 27, nothing chosen of what plays beside the delay.
    let v26 = open("preferences/v26.json");
    let plan = v26.delay_plan().unwrap().expect("a plan");
    assert_eq!(plan.destinations[0].protected, Some(false));
    assert_eq!(v26.delay_effects().unwrap(), None);
    // Before version 28, a lower delay at once, a fault filled, and no
    // source kept live.
    let v27 = open("preferences/v27.json");
    assert!(v27.delay_effects().unwrap().is_some());
    let policy = v27.delay_policy().unwrap().expect("a policy");
    assert!(!policy.gradual && !policy.save_skipped);
    assert_eq!(v27.delay_live().unwrap(), None);
    // Before version 29, copies next to their recording, the default
    // reserve, and nothing removed by age.
    let v28 = open("preferences/v28.json");
    assert!(v28.delay_live().unwrap().is_some());
    assert_eq!(v28.repaired_copies_folder().unwrap(), None);
    assert_eq!(v28.emergency_reserve_mib().unwrap(), None);
    assert_eq!(v28.keep_days().unwrap(), None);
    // Before version 30, the graphics card and the threads automatic.
    let v29 = open("preferences/v29.json");
    assert_eq!(v29.keep_days().unwrap(), Some(30));
    let processing = v29.processing().unwrap();
    assert_eq!(
        (processing.graphics_card, processing.software_threads),
        (None, None)
    );
    // Before version 31, no codec for the recordings alone.
    let v30 = open("preferences/v30.json");
    assert!(v30.processing().unwrap().graphics_card.is_some());
    assert_eq!(v30.recording_codec().unwrap(), RecordingCodec::Automatic);
    // Before version 32, VP9 was the only other codec of recordings.
    let v31 = open("preferences/v31.json");
    assert_eq!(v31.recording_codec().unwrap(), RecordingCodec::Vp9);
    // Before version 33, no clips without a recording.
    let v32 = open("preferences/v32.json");
    assert_eq!(v32.recording_codec().unwrap(), RecordingCodec::Av1);
    assert!(!v32.clipping().unwrap());
    // The clips were switched on before their choices existed.
    let v33 = open("preferences/v33.json");
    assert!(v33.clipping().unwrap());
    assert_eq!(v33.clip_preferences().unwrap(), ClipPreferences::default());
    // Before version 35, no clips started by a game, no folder per game and
    // no limit on their space.
    // Version 36 adds performance mode, on as before it (ADR-0414).
    let v35 = open("preferences/v35.json");
    assert!(v35.delay_policy().unwrap().unwrap().performance);
    // Before version 37, no choice stood for the usual codec: it is the
    // automatic one now (ADR-0435).
    let v36 = open("preferences/v36.json");
    assert_eq!(v36.recording_codec().unwrap(), RecordingCodec::Automatic);
    // Before version 38, no shortcut of a plugin (ADR-0462).
    let v37 = open("preferences/v37.json");
    assert_eq!(v37.recording_codec().unwrap(), RecordingCodec::Usual);
    assert_eq!(v37.plugin_hotkeys().unwrap().iter().count(), 0);
    // Before version 39 nothing said whether several tracks are shown:
    // one is, until the user asks for more (ADR-0471).
    let v38 = open("preferences/v38.json");
    assert_eq!(v38.plugin_hotkeys().unwrap().iter().count(), 1);
    assert!(!v38.multitrack().unwrap());

    let v34 = open("preferences/v34.json");
    let clips = v34.clip_preferences().unwrap();
    assert_eq!(clips.lengths, [10, 45, 90]);
    assert!(!clips.game && !clips.notice && clips.sound);
    assert!(!clips.with_games && !clips.game_folders);
    assert_eq!(clips.max_gib, None);
}

// --- audio routing, its presets and effect presets ---------------------------

fn current_routing_version() -> u64 {
    let dir = TempDir::new("routing-current");
    let path = dir.path().join(AUDIO_ROUTING_FILE);
    let repository = JsonAudioRoutingRepository::open(&path).unwrap().repository;
    repository.save(&AudioRoutingState::default()).unwrap();
    version_of(&json(&fs::read(&path).unwrap(), "today's routing"))
}

#[test]
fn every_audio_routing_version_loads_and_keeps_its_values() {
    let current = current_routing_version();
    assert_every_older_version("audio routing", AUDIO_ROUTING, 1, current);
    for fixture in AUDIO_ROUTING {
        let dir = TempDir::new("routing");
        let path = dir.path().join(AUDIO_ROUTING_FILE);
        fs::write(&path, fixture.bytes).unwrap();
        let opened = JsonAudioRoutingRepository::open(&path)
            .unwrap_or_else(|error| panic!("{}: {error}", fixture.name));
        assert_eq!(opened.set_aside, None, "{} read as corrupt", fixture.name);
        let repository = opened.repository;
        let state = repository.load().unwrap();
        assert_ne!(state, AudioRoutingState::default(), "{}", fixture.name);
        assert!(!state.presets.is_empty(), "{}", fixture.name);
        let old = json(fixture.bytes, fixture.name);
        let saved_effect_presets = old["effect_presets"]
            .as_array()
            .is_some_and(|presets| !presets.is_empty());
        assert_eq!(
            !state.effect_presets.is_empty(),
            saved_effect_presets,
            "{}",
            fixture.name
        );
        // A save of what is loaded writes only when the file is gone.
        fs::remove_file(&path).unwrap();
        repository.save(&state).unwrap();
        // One repository per file at a time.
        drop(repository);
        let new = json(&fs::read(&path).unwrap(), fixture.name);
        assert_eq!(version_of(&new), current, "{}", fixture.name);
        assert_kept(fixture.name, &json(fixture.bytes, fixture.name), &new);
        let again = JsonAudioRoutingRepository::open(&path).unwrap();
        assert_eq!(again.set_aside, None);
        assert_eq!(again.repository.load().unwrap(), state, "{}", fixture.name);
    }
}

#[test]
fn every_exported_routing_preset_version_imports() {
    let current = current_routing_version();
    assert_every_older_version("routing presets", ROUTING_PRESETS, 1, current);
    let codec = JsonAudioPresetCodec;
    for fixture in ROUTING_PRESETS {
        let preset = codec
            .decode(fixture.bytes)
            .unwrap_or_else(|error| panic!("{}: {error}", fixture.name));
        let new = json(&codec.encode(&preset).unwrap(), fixture.name);
        assert_eq!(version_of(&new), current, "{}", fixture.name);
        assert_kept(fixture.name, &json(fixture.bytes, fixture.name), &new);
    }
}

#[test]
fn every_exported_effect_preset_version_imports() {
    // Effect presets were first saved and exported in routing version 3.
    let current = current_routing_version();
    assert_every_older_version("effect presets", EFFECT_PRESETS, 3, current);
    let files = JsonEffectPresetFiles;
    for fixture in EFFECT_PRESETS {
        let dir = TempDir::new("effect-preset");
        let path = dir.path().join("preset.json");
        fs::write(&path, fixture.bytes).unwrap();
        let preset = files
            .read(&path)
            .unwrap_or_else(|error| panic!("{}: {error}", fixture.name));
        let again = dir.path().join("again.json");
        files.write(&again, &preset).unwrap();
        let new = json(&fs::read(&again).unwrap(), fixture.name);
        assert_eq!(version_of(&new), current, "{}", fixture.name);
        assert_kept(fixture.name, &json(fixture.bytes, fixture.name), &new);
    }
}

// --- scenes ----------------------------------------------------------------------

#[test]
fn every_scene_collection_version_loads_and_keeps_its_values() {
    let current = {
        let dir = TempDir::new("scenes-current");
        let path = dir.path().join(SCENES_FILE);
        fs::write(&path, SCENES[0].bytes).unwrap();
        let repository = JsonSceneRepository::open(&path).unwrap().repository;
        let document = repository.load().unwrap().unwrap();
        fs::remove_file(&path).unwrap();
        repository.save(&document).unwrap();
        version_of(&json(&fs::read(&path).unwrap(), "today's scenes"))
    };
    assert_every_older_version("scenes", SCENES, 1, current);
    for fixture in SCENES {
        let version = version_of(&json(fixture.bytes, fixture.name));
        let dir = TempDir::new("scenes");
        let path = dir.path().join(SCENES_FILE);
        fs::write(&path, fixture.bytes).unwrap();
        let opened = JsonSceneRepository::open(&path)
            .unwrap_or_else(|error| panic!("{}: {error}", fixture.name));
        assert_eq!(opened.set_aside, None, "{} read as corrupt", fixture.name);
        let expected_from = (version < current).then_some(version);
        assert_eq!(opened.migrated_from, expected_from, "{}", fixture.name);
        let document = opened
            .repository
            .load()
            .unwrap()
            .unwrap_or_else(|| panic!("{}: no collection", fixture.name));
        // The same file picked for an import reads the same.
        let imported = JsonSceneFiles::new()
            .read(&path)
            .unwrap_or_else(|error| panic!("{} as an import: {error}", fixture.name));
        assert_eq!(imported, document, "{}", fixture.name);
        fs::remove_file(&path).unwrap();
        opened.repository.save(&document).unwrap();
        let new = json(&fs::read(&path).unwrap(), fixture.name);
        assert_eq!(version_of(&new), current, "{}", fixture.name);
        assert_kept(fixture.name, &json(fixture.bytes, fixture.name), &new);
    }
}

// --- destinations ----------------------------------------------------------------

/// Today's code writes a destination list in the lowest version that holds
/// what it carries (version 1 while no destination has a stream profile),
/// so each fixture is written back in its own version, and the newest
/// fixture gives the newest version.
#[test]
fn every_destination_list_version_loads_and_keeps_its_values() {
    let mut newest = 0;
    for fixture in DESTINATIONS {
        let old = json(fixture.bytes, fixture.name);
        let dir = TempDir::new("destinations");
        let path = dir.path().join(DESTINATIONS_FILE);
        fs::write(&path, fixture.bytes).unwrap();
        let opened = JsonDestinationRepository::open(&path)
            .unwrap_or_else(|error| panic!("{}: {error}", fixture.name));
        assert_eq!(opened.set_aside, None, "{} read as corrupt", fixture.name);
        let repository = opened.repository;
        let listed = repository.list().unwrap();
        assert_eq!(listed.len(), 2, "{}", fixture.name);
        // Upserting a destination as it is writes the whole list.
        repository.upsert(listed[0].clone()).unwrap();
        let new = json(&fs::read(&path).unwrap(), fixture.name);
        assert_eq!(version_of(&new), version_of(&old), "{}", fixture.name);
        newest = newest.max(version_of(&new));
        assert_kept(fixture.name, &old, &new);
    }
    assert_every_older_version("destinations", DESTINATIONS, 1, newest);
}

// --- workspace ---------------------------------------------------------------------

#[test]
fn every_workspace_version_loads_and_keeps_its_values() {
    let current = {
        let dir = TempDir::new("workspace-current");
        let path = dir.path().join(WORKSPACE_FILE);
        let store = JsonWorkspaceStore::open(&path).unwrap().store;
        store.save(&store.load().unwrap()).unwrap();
        version_of(&json(&fs::read(&path).unwrap(), "today's workspace"))
    };
    assert_every_older_version("workspace", WORKSPACE, 1, current);
    for fixture in WORKSPACE {
        let dir = TempDir::new("workspace");
        let path = dir.path().join(WORKSPACE_FILE);
        fs::write(&path, fixture.bytes).unwrap();
        let opened = JsonWorkspaceStore::open(&path)
            .unwrap_or_else(|error| panic!("{}: {error}", fixture.name));
        assert!(
            opened.unread.is_none(),
            "{} was not read: {:?}",
            fixture.name,
            opened.unread
        );
        let state = opened.store.load().unwrap();
        fs::remove_file(&path).unwrap();
        opened.store.save(&state).unwrap();
        let new = json(&fs::read(&path).unwrap(), fixture.name);
        assert_eq!(version_of(&new), current, "{}", fixture.name);
        assert_kept(fixture.name, &json(fixture.bytes, fixture.name), &new);
    }
}

// --- the settings archive ------------------------------------------------------------

/// No import touches a secret; only a reset clears them.
fn no_secrets(_profile: &str) -> Arc<dyn CredentialStore> {
    unreachable!("an import reads no credential")
}

#[test]
fn an_archive_of_the_oldest_files_imports_and_every_file_loads() {
    let config = TempDir::new("archive-config");
    let scratch = TempDir::new("archive-scratch");
    let user = TempDir::new("archive-user");
    let archive_path = user.path().join("settings.json");
    fs::write(&archive_path, SETTINGS_ARCHIVE).unwrap();
    let archive = FsSettingsArchive::with_scratch(config.path(), scratch.path());
    let preview = archive
        .check_import(&archive_path)
        .unwrap_or_else(|error| panic!("the archive: {error}"));
    assert_eq!(preview.version, 1);
    assert_eq!(preview.files.len(), 5, "{preview:?}");
    assert_eq!(preview.destinations, 2);
    archive
        .schedule(&PendingSettings::Import {
            from: archive_path.clone(),
        })
        .unwrap();
    let applied = apply_pending(config.path(), &no_secrets)
        .unwrap()
        .expect("an import was pending");
    assert!(applied.import);

    // Every file, as old as it is, opens through its own store.
    let preferences = JsonPreferencesStore::open(config.path().join(PREFERENCES_FILE)).unwrap();
    assert_eq!(preferences.set_aside, None);
    assert!(preferences.store.appearance().unwrap().is_some());
    let routing = JsonAudioRoutingRepository::open(config.path().join(AUDIO_ROUTING_FILE)).unwrap();
    assert_eq!(routing.set_aside, None);
    assert_ne!(
        routing.repository.load().unwrap(),
        AudioRoutingState::default()
    );
    let scenes = JsonSceneRepository::open(config.path().join(SCENES_FILE)).unwrap();
    assert_eq!(scenes.set_aside, None);
    assert_eq!(scenes.migrated_from, Some(1));
    assert!(scenes.repository.load().unwrap().is_some());
    let destinations =
        JsonDestinationRepository::open(config.path().join(DESTINATIONS_FILE)).unwrap();
    assert_eq!(destinations.set_aside, None);
    assert_eq!(destinations.repository.list().unwrap().len(), 2);
    let workspace = JsonWorkspaceStore::open(config.path().join(WORKSPACE_FILE)).unwrap();
    assert!(workspace.unread.is_none(), "{:?}", workspace.unread);
}
