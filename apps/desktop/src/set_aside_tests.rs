//! A settings file Open Record cannot read at startup is moved aside, and
//! the user is told what starts again: the folder of the recordings, the
//! channels, the tracks.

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
