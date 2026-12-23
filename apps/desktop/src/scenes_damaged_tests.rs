//! The scenes the user had open cannot be read at startup, as after a disk
//! lost part of their file: others open, the user is told, and the file
//! stays as it is.

use super::*;

/// What waits for the window.
fn waiting(services: &UiServices) -> String {
    services
        .notifications
        .as_ref()
        .map_or_else(String::new, |inbox| format!("{inbox:?}"))
}

const TOLD: &str = "Event(SetAside(Scenes))";

#[test]
fn scenes_that_cannot_be_read_are_told_and_their_file_is_kept() {
    let scratch = Scratch::new("scenes-damaged");
    let services = with_scene_library(UiServices::in_memory(), &scratch.0);
    services.scenes.service.add_scene(Some("Gameplay")).unwrap();
    services.scenes.service.flush().unwrap();
    assert_eq!(waiting(&services), "", "a first launch tells nothing");
    let key = services
        .scenes
        .library()
        .unwrap()
        .open_key()
        .as_str()
        .to_owned();
    drop(services);

    // Half of the file is left.
    let dir = scratch.0.join(SCENE_COLLECTIONS_DIR);
    let name = file_names(&dir)
        .into_iter()
        .find(|name| name.starts_with(&key))
        .expect("the file of the open collection");
    let file = dir.join(name);
    let half = std::fs::read(&file).unwrap();
    let half = &half[..half.len() / 2];
    std::fs::write(&file, half).unwrap();

    let services = with_scene_library(UiServices::in_memory(), &scratch.0);
    assert_eq!(waiting(&services).matches(TOLD).count(), 1);
    assert_eq!(services.scenes.persistence, ScenePersistence::Saved);
    assert_eq!(services.scenes.service.snapshot().scenes().len(), 0);
    assert_eq!(std::fs::read(&file).unwrap(), half);
}

#[test]
fn an_older_scenes_json_that_cannot_be_read_is_told() {
    let scratch = Scratch::new("scenes-json-damaged");
    std::fs::write(scratch.0.join(SCENES_FILE), b"{ damaged").unwrap();
    let services = with_scene_library(UiServices::in_memory(), &scratch.0);
    assert_eq!(waiting(&services).matches(TOLD).count(), 1);
}
