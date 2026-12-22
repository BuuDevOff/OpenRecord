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
