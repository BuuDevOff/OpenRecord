//! Contract tests of the settings ports (TASK.md 14.3): what the port's
//! documentation promises, checked the same way against every adapter.
//!
//! `crates/application/tests/contracts_in_memory.rs` runs them against
//! the in-memory adapters the tests and the UI's stand-ins use, and
//! `crates/storage/tests/contracts_storage.rs` against the JSON files the
//! app opens, each including this file with `#[path]`, as the fuzz
//! harness is shared. Each contract takes `open`, which gives the store;
//! calling it again opens the same storage again (a JSON file read anew,
//! the same object for memory), so the contracts also check that what was
//! saved is still there after a restart. A store is dropped before it
//! is opened again: the app's files are open in one place at a time.

// Shared by the contract tests of several crates; each uses all of it.
#![allow(dead_code)]

use std::sync::Arc;

use openrecord_application::ports::audio_routing::AudioRoutingRepository;
use openrecord_application::ports::destinations::DestinationRepository;
use openrecord_application::ports::panel_windows::{PanelKind, PanelWindows};
use openrecord_application::ports::preferences::{
    AppearancePreferences, AppearanceTheme, BackdropMaterial, DiskSpaceLimits, PreferencesStore,
    WindowPlacement,
};
use openrecord_application::ports::scenes::{SceneCollectionRepository, SceneDocument};
use openrecord_application::ports::workspace::{
    SavedLayout, WorkspaceLayout, WorkspaceState, WorkspaceStore, RAIL_MAX, RAIL_MIN,
};
use openrecord_domain::audio_routing::{AudioRoutingState, PresetId, RoutingPreset};
use openrecord_domain::ids::{DestinationId, SceneId};
use openrecord_domain::platform::PlatformId;
use openrecord_domain::scene::Scene;
use openrecord_domain::stream::metadata::StreamMetadata;
use openrecord_domain::stream::profile::DestinationProfile;
use openrecord_domain::stream::{Destination, Protocol};

// ------------------------------------------------------------ preferences

fn appearance(window_opacity: u8) -> AppearancePreferences {
    AppearancePreferences {
        theme: AppearanceTheme::Light,
        window_opacity,
        blur: 40,
        material: BackdropMaterial::Mica,
        glow: 10,
        light: 90,
        opaque: false,
        opaque_canvases: true,
        pointer_sheen: false,
    }
}

/// `PreferencesStore`: nothing saved answers the defaults; what is saved
/// loads back and stays after a reopen; an invalid value is refused and
/// changes nothing.
pub fn preferences(open: &dyn Fn() -> Arc<dyn PreferencesStore>) {
    let store = open();
    assert_eq!(store.appearance().unwrap(), None, "no appearance saved");
    assert!(
        store.checks_for_updates().unwrap(),
        "update checks on until turned off"
    );
    assert_eq!(store.recordings_folder().unwrap(), None);
    assert_eq!(store.disk_space_limits().unwrap(), None);

    store.save_appearance(appearance(70)).unwrap();
    assert_eq!(store.appearance().unwrap(), Some(appearance(70)));
    let invalid = appearance(101);
    assert!(!invalid.is_valid());
    assert!(
        store.save_appearance(invalid).is_err(),
        "a percentage above 100"
    );
    assert_eq!(
        store.appearance().unwrap(),
        Some(appearance(70)),
        "a refused appearance changed the saved one"
    );

    store.save_checks_for_updates(false).unwrap();
    assert!(!store.checks_for_updates().unwrap());

    let folder = std::env::temp_dir().join("openrecord-contract-recordings");
    store.save_recordings_folder(Some(&folder)).unwrap();
    assert_eq!(
        store.recordings_folder().unwrap().as_deref(),
        Some(folder.as_path())
    );

    let limits = DiskSpaceLimits {
        warn_below_gib: 30,
        stop_below_gib: 3,
    };
    assert!(limits.is_valid());
    store.save_disk_space_limits(Some(limits)).unwrap();
    let too_high = DiskSpaceLimits {
        warn_below_gib: DiskSpaceLimits::MAX_GIB + 1,
        stop_below_gib: 1,
    };
    assert!(!too_high.is_valid());
    assert!(store.save_disk_space_limits(Some(too_high)).is_err());
    assert_eq!(store.disk_space_limits().unwrap(), Some(limits));

    drop(store);
    let reopened = open();
    assert_eq!(reopened.appearance().unwrap(), Some(appearance(70)));
    assert!(!reopened.checks_for_updates().unwrap());
    assert_eq!(
        reopened.recordings_folder().unwrap().as_deref(),
        Some(folder.as_path())
    );
    assert_eq!(reopened.disk_space_limits().unwrap(), Some(limits));

    reopened.save_recordings_folder(None).unwrap();
    reopened.save_disk_space_limits(None).unwrap();
    drop(reopened);
    let again = open();
    assert_eq!(
        again.recordings_folder().unwrap(),
        None,
        "back to the default"
    );
    assert_eq!(
        again.disk_space_limits().unwrap(),
        None,
        "back to the defaults"
    );
}

// ------------------------------------------------------------ destinations

fn destination(id: u64, channel: &str) -> Destination {
    Destination {
        id: DestinationId::from_raw(id),
        platform: PlatformId::new("twitch"),
        channel: channel.into(),
        protocol: Protocol::Rtmps,
        ingest_url: None,
        enabled: true,
    }
}

fn channels(store: &dyn DestinationRepository) -> Vec<String> {
    store
        .list()
        .unwrap()
        .into_iter()
        .map(|destination| destination.channel)
        .collect()
}

/// `DestinationRepository`: the list keeps the user's order; upsert
/// replaces in place; removing an unknown one is not an error. A store
/// that keeps profiles and titles keeps them through an upsert, forgets
/// them with a removal, and refuses an unknown destination; one that
/// keeps none refuses every one and answers `None`.
pub fn destinations(open: &dyn Fn() -> Arc<dyn DestinationRepository>) {
    let store = open();
    assert!(
        store.list().unwrap().is_empty(),
        "nothing saved is an empty list"
    );
    store.remove(DestinationId::from_raw(9)).unwrap();

    store.upsert(destination(3, "c")).unwrap();
    store.upsert(destination(1, "a")).unwrap();
    store.upsert(destination(2, "b")).unwrap();
    assert_eq!(channels(&*store), ["c", "a", "b"], "the user's order");
    store.upsert(destination(1, "renamed")).unwrap();
    assert_eq!(
        channels(&*store),
        ["c", "renamed", "b"],
        "replaced in place"
    );

    let id = DestinationId::from_raw(1);
    let unknown = DestinationId::from_raw(42);
    let profile = DestinationProfile::default();
    let metadata = StreamMetadata::new("Speedrun night", "509658").unwrap();
    let keeps_profiles = store.set_profile(id, Some(profile)).is_ok();
    let keeps_metadata = store.set_metadata(id, Some(metadata.clone())).is_ok();
    assert!(
        store.set_profile(unknown, Some(profile)).is_err(),
        "an unknown id"
    );
    assert!(store.set_metadata(unknown, Some(metadata.clone())).is_err());
    assert_eq!(store.profile(unknown).unwrap(), None);

    store.upsert(destination(1, "again")).unwrap();
    let expected_profile = keeps_profiles.then_some(profile);
    let expected_metadata = keeps_metadata.then(|| metadata.clone());
    assert_eq!(
        store.profile(id).unwrap(),
        expected_profile,
        "kept through upsert"
    );
    assert_eq!(store.metadata(id).unwrap(), expected_metadata);

    drop(store);
    let reopened = open();
    assert_eq!(channels(&*reopened), ["c", "again", "b"]);
    assert_eq!(reopened.profile(id).unwrap(), expected_profile);
    assert_eq!(reopened.metadata(id).unwrap(), expected_metadata);

    reopened.remove(id).unwrap();
    assert_eq!(channels(&*reopened), ["c", "b"]);
    reopened.upsert(destination(1, "new")).unwrap();
    assert_eq!(
        reopened.profile(id).unwrap(),
        None,
        "an identifier used again inherits no profile"
    );
    assert_eq!(reopened.metadata(id).unwrap(), None);
    drop(reopened);
    assert_eq!(channels(&*open()), ["c", "b", "new"]);
}

// ------------------------------------------------------------ workspace

fn changed_workspace() -> WorkspaceState {
    let mut state = WorkspaceState::default();
    state.layout.left_rail = RAIL_MAX;
    state.saved.push(SavedLayout {
        name: "Streaming".into(),
        layout: WorkspaceLayout {
            right_rail: RAIL_MIN,
            ..WorkspaceLayout::DEFAULT
        },
    });
    assert!(state.is_valid());
    state
}

/// `WorkspaceStore`: the default state when nothing was saved; a save
/// replaces it and stays after a reopen; an invalid state is refused
/// and changes nothing.
pub fn workspace(open: &dyn Fn() -> Arc<dyn WorkspaceStore>) {
    let store = open();
    assert_eq!(store.load().unwrap(), WorkspaceState::default());
    let state = changed_workspace();
    store.save(&state).unwrap();
    assert_eq!(store.load().unwrap(), state);

    let mut invalid = state.clone();
    invalid.layout.left_rail = RAIL_MIN - 1;
    assert!(!invalid.is_valid());
    assert!(store.save(&invalid).is_err(), "an invalid state");
    assert_eq!(
        store.load().unwrap(),
        state,
        "a refused state changed the saved one"
    );
    // The panels' windows are kept apart: neither save changes the other.
    assert_eq!(store.panel_windows().unwrap(), PanelWindows::default());
    let mut windows = PanelWindows::default();
    assert!(windows.place(
        PanelKind::Chat,
        WindowPlacement {
            x: 10,
            y: 20,
            width: 360,
            height: 640,
            maximized: false,
            display: None,
        }
    ));
    store.save_panel_windows(&windows).unwrap();
    assert_eq!(store.load().unwrap(), state);
    store.save(&state).unwrap();
    assert_eq!(store.panel_windows().unwrap(), windows);
    drop(store);
    let reopened = open();
    assert_eq!(reopened.load().unwrap(), state, "kept after a reopen");
    assert_eq!(reopened.panel_windows().unwrap(), windows);
}

// ------------------------------------------------------------ audio routing

/// `AudioRoutingRepository`: the routing the store starts with,
/// `starting`, when nothing was saved (the one-track state for the store
/// of the app, ADR-0471; the six-track one for the store in memory, which
/// tests build on); a save replaces the whole state and stays after a
/// reopen.
pub fn audio_routing(
    open: &dyn Fn() -> Arc<dyn AudioRoutingRepository>,
    starting: &AudioRoutingState,
) {
    let store = open();
    assert_eq!(store.load().unwrap(), *starting);
    let mut state = AudioRoutingState::default();
    state.presets.push(RoutingPreset::capture(
        PresetId::from_raw(7),
        "Stream",
        &state.document,
    ));
    store.save(&state).unwrap();
    assert_eq!(store.load().unwrap(), state);
    drop(store);
    let reopened = open();
    assert_eq!(reopened.load().unwrap(), state, "kept after a reopen");

    let replaced = AudioRoutingState::default();
    reopened.save(&replaced).unwrap();
    drop(reopened);
    assert_eq!(open().load().unwrap(), replaced, "the whole state replaced");
}

// ------------------------------------------------------------ scenes

fn document(names: &[&str]) -> SceneDocument {
    let mut document = SceneDocument::empty();
    for (index, name) in names.iter().enumerate() {
        let id = SceneId::from_raw(u64::try_from(index).unwrap() + 1);
        document
            .collection
            .insert_scene(index, Scene::new(id, *name))
            .unwrap();
    }
    document.active = Some(SceneId::from_raw(1));
    document.repaired()
}

/// `SceneCollectionRepository`: `None` when nothing was saved; a save
/// replaces what was saved and stays after a reopen.
pub fn scenes(open: &dyn Fn() -> Arc<dyn SceneCollectionRepository>) {
    let store = open();
    assert_eq!(store.load().unwrap(), None, "nothing saved yet");
    let first = document(&["Starting soon", "Game"]);
    store.save(&first).unwrap();
    assert_eq!(store.load().unwrap(), Some(first.clone()));
    drop(store);
    let reopened = open();
    assert_eq!(reopened.load().unwrap(), Some(first), "kept after a reopen");
    let second = document(&["Just chatting"]);
    reopened.save(&second).unwrap();
    drop(reopened);
    assert_eq!(open().load().unwrap(), Some(second), "replaced");
}
