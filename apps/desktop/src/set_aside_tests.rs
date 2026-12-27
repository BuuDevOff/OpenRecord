//! A settings file Open Record cannot read at startup is moved aside, and
//! the user is told what starts again: the folder of the recordings, the
//! channels, the tracks. One a newer Open Record wrote stays where it is,
//! and the user is told that nothing changed in this run is kept.

use super::*;

/// What waits for the window.
fn waiting(services: &UiServices) -> String {
    services
        .notifications
        .as_ref()
        .map_or_else(String::new, |inbox| format!("{inbox:?}"))
}

#[test]
fn a_settings_file_that_cannot_be_read_is_told_and_kept() {
    let scratch = Scratch::new("set-aside");
    for file in [PREFERENCES_FILE, DESTINATIONS_FILE, AUDIO_ROUTING_FILE] {
        std::fs::write(scratch.0.join(file), b"{ damaged").unwrap();
    }
    let mut services = UiServices::in_memory();
    assert!(destinations_in(&mut services, &scratch.0).is_ok());
    assert!(open_audio_routing(&scratch.0.join(AUDIO_ROUTING_FILE), &mut services).is_some());
    let mut services = with_preferences_in(services, &scratch.0);
    assert_eq!(services.preferences_persistence, Persistence::Saved);
    for file in [SavedFile::Settings, SavedFile::Channels, SavedFile::Audio] {
        let told = format!("Event(SetAside({file:?}))");
        assert_eq!(waiting(&services).matches(&told).count(), 1, "{file:?}");
    }
    // The inbox the app hands to the recorder afterwards is the same one.
    let inbox = notices::hand_inbox(&mut services);
    assert_eq!(format!("{inbox:?}").matches("Event(").count(), 3);
    let kept = file_names(&scratch.0)
        .iter()
        .filter(|name| name.contains(".corrupt-"))
        .count();
    assert_eq!(kept, 3, "the damaged files are kept");
}

#[test]
fn a_first_launch_tells_nothing() {
    let scratch = Scratch::new("set-aside-none");
    let mut services = UiServices::in_memory();
    assert!(destinations_in(&mut services, &scratch.0).is_ok());
    assert!(open_audio_routing(&scratch.0.join(AUDIO_ROUTING_FILE), &mut services).is_some());
    let services = with_preferences_in(services, &scratch.0);
    assert_eq!(waiting(&services), "");
}

/// After going back to an older version: every file is one it cannot read.
#[test]
fn settings_of_a_newer_version_are_left_as_they_are_and_told_once() {
    let scratch = Scratch::new("settings-newer");
    let files = [
        (PREFERENCES_FILE, "openrecord.preferences"),
        (DESTINATIONS_FILE, "openrecord.destinations"),
        (AUDIO_ROUTING_FILE, "openrecord.audio-routing"),
    ];
    let written = |format: &str| format!(r#"{{"format":"{format}","version":999}}"#);
    for (file, format) in files {
        std::fs::write(scratch.0.join(file), written(format)).unwrap();
    }
    let mut services = UiServices::in_memory();
    assert!(destinations_in(&mut services, &scratch.0).is_err());
    assert!(open_audio_routing(&scratch.0.join(AUDIO_ROUTING_FILE), &mut services).is_none());
    let services = with_preferences_in(services, &scratch.0);
    // The run goes on, over settings kept in memory.
    assert_eq!(services.preferences_persistence, Persistence::Memory);
    services.preferences.save_checks_for_updates(false).unwrap();
    assert_eq!(waiting(&services).matches("Event(").count(), 1);
    assert!(waiting(&services).contains("Event(Settings(Newer))"));
    for (file, format) in files {
        let now = std::fs::read_to_string(scratch.0.join(file)).unwrap();
        assert_eq!(now, written(format), "{file}");
    }
    assert_eq!(file_names(&scratch.0).len(), 3, "nothing was moved");
}

/// The scenes a newer version saved: an empty collection opens in their
/// place, which the user is told, once, and the file stays.
#[test]
fn scenes_of_a_newer_version_are_kept_and_told_at_the_first_start_only() {
    let scratch = Scratch::new("scenes-newer");
    let first = with_scene_library(UiServices::in_memory(), &scratch.0);
    assert_eq!(waiting(&first), "", "a first launch tells nothing");
    drop(first);
    let folder = scratch.0.join(SCENE_COLLECTIONS_DIR);
    let file = file_names(&folder)
        .into_iter()
        .find(|name| {
            std::path::Path::new(name)
                .extension()
                .is_some_and(|kind| kind == "json")
        })
        .map(|name| folder.join(name))
        .unwrap();
    let newer = r#"{"format":"openrecord.scenes","version":999}"#;
    std::fs::write(&file, newer).unwrap();

    let started = with_scene_library(UiServices::in_memory(), &scratch.0);
    assert!(waiting(&started).contains("Event(Settings(ScenesUnread))"));
    assert_eq!(started.scenes.persistence, ScenePersistence::Saved);
    drop(started);
    let again = with_scene_library(UiServices::in_memory(), &scratch.0);
    assert_eq!(
        waiting(&again),
        "",
        "the empty collection is the open one now"
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), newer);
}

/// A file that cannot be opened nor moved is told too: here a folder has
/// its name.
#[test]
fn settings_that_cannot_be_opened_are_told() {
    let scratch = Scratch::new("settings-shut");
    std::fs::create_dir(scratch.0.join(PREFERENCES_FILE)).unwrap();
    let services = with_preferences_in(UiServices::in_memory(), &scratch.0);
    assert_eq!(services.preferences_persistence, Persistence::Memory);
    assert!(waiting(&services).contains("Event(Settings(NotOpened))"));
}
