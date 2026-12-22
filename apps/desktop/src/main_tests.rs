//! The composition root's wiring, checked over in-memory stores and
//! temporary folders: nothing here opens a window, a device or the
//! user's config directory.

use openrecord_application::ports::system_languages::SystemLanguages;

use super::*;

#[test]
fn the_interface_follows_the_languages_the_system_prefers() {
    let services = with_system_languages(UiServices::in_memory());
    let wired = services.system_languages.preferred();
    assert_eq!(wired, SystemDisplayLanguages.preferred());
    // Windows always names at least its own display language; the
    // in-memory services name none.
    if cfg!(windows) {
        assert!(!wired.is_empty(), "no language was read from the system");
    }
    let none: Vec<String> = Vec::new();
    assert_eq!(UiServices::in_memory().system_languages.preferred(), none);
}

/// The preview's capture comes from the port that falls back to DXGI
/// Desktop Duplication (ADR-0140). Building it and listing its sources
/// opens no capture.
#[cfg(windows)]
#[test]
fn the_preview_captures_through_the_port_with_the_duplication_fallback() {
    use openrecord_application::ports::capture::VideoSourceKind;
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let (port, unavailable) = display_capture(&clock);
    assert_eq!(unavailable, "");
    let port = port.expect("a capture port on Windows");
    let listed = futures::executor::block_on(port.enumerate()).expect("the sources are listed");
    // Whichever backend answers, its displays carry the ids of WGC, so a
    // scene's display source opens on either.
    for display in listed
        .iter()
        .filter(|source| source.kind == VideoSourceKind::Display)
    {
        assert!(
            display.id.as_str().starts_with("windows.display:"),
            "{}",
            display.id.as_str()
        );
    }
}
