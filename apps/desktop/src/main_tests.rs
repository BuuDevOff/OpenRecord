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

/// A folder under the system's temporary directory, removed on drop.
struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("openrecord-desktop-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The files in `dir`, sorted.
fn file_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn the_scenes_of_an_older_scenes_json_open_as_a_collection_of_the_library() {
    let scratch = Scratch::new("scene-library-adopt");
    let older = SceneService::in_memory();
    older.add_scene(Some("Intro")).unwrap();
    older.add_scene(Some("Gameplay")).unwrap();
    let legacy = scratch.0.join(SCENES_FILE);
    JsonSceneFiles::new()
        .write_file(&legacy, &older.document())
        .unwrap();
    let before = std::fs::read(&legacy).unwrap();

    let services = with_scene_library(UiServices::in_memory(), &scratch.0);
    assert_eq!(services.scenes.persistence, ScenePersistence::Saved);
    let collections = services
        .scenes
        .library()
        .expect("the collection menu edits the wired service");
    let names: Vec<String> = services
        .scenes
        .service
        .snapshot()
        .scenes()
        .iter()
        .map(|scene| scene.name.clone())
        .collect();
    assert_eq!(names, ["Intro", "Gameplay"]);
    assert_eq!(collections.list().unwrap().len(), 1);
    // The older file is copied, never changed.
    assert_eq!(std::fs::read(&legacy).unwrap(), before);
    assert_ne!(file_names(&scratch.0.join(SCENE_COLLECTIONS_DIR)).len(), 0);

    // An edit is saved into the open collection, not into scenes.json.
    services.scenes.service.add_scene(Some("Outro")).unwrap();
    services.scenes.service.flush().unwrap();
    assert_eq!(std::fs::read(&legacy).unwrap(), before);
    drop(services);
    let again = with_scene_library(UiServices::in_memory(), &scratch.0);
    assert_eq!(again.scenes.service.snapshot().scenes().len(), 3);
    assert_eq!(again.scenes.library().unwrap().list().unwrap().len(), 1);
}

#[test]
fn without_any_collection_an_empty_one_is_made_and_saved() {
    let scratch = Scratch::new("scene-library-empty");
    let services = with_scene_library(UiServices::in_memory(), &scratch.0);
    assert_eq!(services.scenes.persistence, ScenePersistence::Saved);
    assert!(services.scenes.library().is_some());
    assert_eq!(services.scenes.service.snapshot().scenes().len(), 0);
    assert!(!scratch.0.join(SCENES_FILE).exists());
    assert_ne!(file_names(&scratch.0.join(SCENE_COLLECTIONS_DIR)).len(), 0);
}

#[test]
fn a_library_already_open_keeps_the_scenes_in_memory() {
    let scratch = Scratch::new("scene-library-busy");
    let first = with_scene_library(UiServices::in_memory(), &scratch.0);
    assert_eq!(first.scenes.persistence, ScenePersistence::Saved);
    let second = with_scene_library(UiServices::in_memory(), &scratch.0);
    assert_eq!(second.scenes.persistence, ScenePersistence::Memory);
    assert!(second.scenes.library().is_none());
}
