//! Tests of the scene collection library (ADR-0129).

use std::sync::Arc;

use openrecord_application::services::scene::{SaveState, SceneCollections};

use super::super::fixture::{rich_document, small_document, v0_file, TEST_MIGRATIONS};
use super::super::schema::Decoded;
use super::*;
use crate::test_support::TempDir;

/// The decoder of a build whose history has a step from version 0.
fn decode_v0(bytes: &[u8]) -> Result<Decoded, DecodeError> {
    schema::decode_with(bytes, TEST_MIGRATIONS)
}

fn file_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn named(name: &str) -> SceneDocument {
    let mut document = small_document();
    document.collection.rename(name).unwrap();
    document
}

/// A file a newer build wrote: version far above this build's.
fn newer_file() -> Vec<u8> {
    let mut value: serde_json::Value =
        serde_json::from_slice(&schema::encode(&small_document()).unwrap()).unwrap();
    value["version"] = serde_json::json!(schema::VERSION + 7);
    serde_json::to_vec(&value).unwrap()
}

#[test]
fn opening_creates_nothing_and_an_absent_directory_is_empty() {
    let temp = TempDir::new("library-empty");
    let dir = temp.path().join("scene-collections");
    let library = JsonSceneLibrary::open(&dir).unwrap();
    assert_eq!(library.list().unwrap(), []);
    assert_eq!(library.current().unwrap(), None);
    assert!(!dir.exists());
    assert!(matches!(
        JsonSceneLibrary::open(&dir),
        Err(SceneFileError::AlreadyOpen)
    ));
    drop(library);
    JsonSceneLibrary::open(&dir).unwrap();
}

#[test]
fn collections_round_trip_under_keys_that_only_grow() {
    let temp = TempDir::new("library-round-trip");
    let dir = temp.path().join("scene-collections");
    let library = JsonSceneLibrary::open(&dir).unwrap();
    let first = library.create(&named("Morning")).unwrap();
    let second = library.create(&rich_document()).unwrap();
    assert_eq!(first.as_str(), "collection-000001");
    assert_eq!(second.as_str(), "collection-000002");
    assert_eq!(
        file_names(&dir),
        ["collection-000001.json", "collection-000002.json"]
    );
    assert_eq!(library.load(&first).unwrap(), named("Morning"));
    assert_eq!(library.load(&second).unwrap(), rich_document());
    let listed = library.list().unwrap();
    assert_eq!(listed[0].name.as_deref(), Some("Morning"));
    assert_eq!(
        listed[1].name.as_deref(),
        Some(rich_document().collection.name())
    );

    library.save(&first, &named("Evening")).unwrap();
    assert_eq!(library.load(&first).unwrap(), named("Evening"));
    library.set_current(&second).unwrap();
    assert_eq!(library.current().unwrap(), Some(second.clone()));
    assert_eq!(
        fs::read_to_string(dir.join(CURRENT_FILE)).unwrap(),
        "collection-000002"
    );

    // Deleting moves the file aside; the next key is still above it.
    library.delete(&first).unwrap();
    let names = file_names(&dir);
    assert_eq!(names.len(), 3);
    assert!(names[0].starts_with("collection-000001.json.deleted-"));
    let third = library.create(&named("Night")).unwrap();
    assert_eq!(third.as_str(), "collection-000003");
    assert_eq!(library.list().unwrap().len(), 2);

    // Everything is there after a restart.
    drop(library);
    let library = JsonSceneLibrary::open(&dir).unwrap();
    assert_eq!(library.current().unwrap(), Some(second.clone()));
    assert_eq!(library.load(&third).unwrap(), named("Night"));
    assert!(library.load(&first).is_err());
}

#[test]
fn unreadable_files_are_listed_without_a_name_and_never_changed() {
    let temp = TempDir::new("library-unreadable");
    let dir = temp.path();
    let library = JsonSceneLibrary::open(dir).unwrap();
    let good = library.create(&named("Good")).unwrap();
    let corrupt = b"{ not json".to_vec();
    let newer = newer_file();
    let too_large = vec![b' '; usize::try_from(MAX_FILE_BYTES).unwrap() + 1];
    fs::write(dir.join("collection-000005.json"), &corrupt).unwrap();
    fs::write(dir.join("collection-000006.json"), &newer).unwrap();
    fs::write(dir.join("collection-000007.json"), &too_large).unwrap();
    // Not collection files: ignored.
    fs::write(dir.join("notes.json"), b"{}").unwrap();
    fs::write(dir.join("collection-12.json"), b"{}").unwrap();
    fs::create_dir(dir.join("collection-000009.json")).unwrap();

    let listed = library.list().unwrap();
    let summary: Vec<(&str, Option<&str>)> = listed
        .iter()
        .map(|entry| (entry.key.as_str(), entry.name.as_deref()))
        .collect();
    assert_eq!(
        summary,
        [
            ("collection-000001", Some("Good")),
            ("collection-000005", None),
            ("collection-000006", None),
            ("collection-000007", None),
        ]
    );
    for key in [
        "collection-000005",
        "collection-000006",
        "collection-000007",
    ] {
        let key = CollectionKey::new(key);
        assert!(library.load(&key).is_err());
    }
    assert!(matches!(
        library.read(&CollectionKey::new("collection-000006")),
        Err(SceneFileError::NewerSchema { .. })
    ));
    assert!(matches!(
        library.read(&CollectionKey::new("collection-000007")),
        Err(SceneFileError::TooLarge { .. })
    ));
    assert_eq!(
        fs::read(dir.join("collection-000005.json")).unwrap(),
        corrupt
    );
    assert_eq!(fs::read(dir.join("collection-000006.json")).unwrap(), newer);
    assert_eq!(
        fs::read(dir.join("collection-000007.json")).unwrap(),
        too_large
    );
    // A new key goes above the unreadable ones.
    assert_eq!(
        library.create(&named("Next")).unwrap().as_str(),
        "collection-000008"
    );
    // An unreadable collection can be deleted.
    library
        .delete(&CollectionKey::new("collection-000005"))
        .unwrap();
    assert!(!dir.join("collection-000005.json").exists());
    assert!(library.load(&good).is_ok());
}

#[test]
fn keys_that_are_not_ours_are_refused_before_any_path_is_built() {
    let temp = TempDir::new("library-keys");
    let dir = temp.path().join("lib");
    let library = JsonSceneLibrary::open(&dir).unwrap();
    library.create(&named("Good")).unwrap();
    let outside = temp.path().join("outside.json");
    fs::write(&outside, schema::encode(&named("Outside")).unwrap()).unwrap();
    for raw in [
        "",
        "../outside",
        "..\\outside",
        "collection-000001/../../outside",
        "collection-1",
        "COLLECTION-000001",
        "collection-00000a",
        "collection-0000000000000000000000000000001",
        "outside",
    ] {
        let key = CollectionKey::new(raw);
        assert!(library.load(&key).is_err(), "{raw}");
        assert!(library.save(&key, &named("X")).is_err(), "{raw}");
        assert!(library.delete(&key).is_err(), "{raw}");
        assert!(library.set_current(&key).is_err(), "{raw}");
    }
    // An unknown key of the right shape is refused too, and creates
    // nothing.
    let unknown = CollectionKey::new("collection-000042");
    assert!(library.save(&unknown, &named("X")).is_err());
    assert!(library.set_current(&unknown).is_err());
    assert!(library.delete(&unknown).is_err());
    assert_eq!(file_names(&dir), ["collection-000001.json"]);
    assert_eq!(
        fs::read(&outside).unwrap(),
        schema::encode(&named("Outside")).unwrap()
    );

    // A tampered `current` file names no collection.
    for tampered in [
        "../outside",
        "collection-000001\0",
        "",
        "x".repeat(300).as_str(),
    ] {
        fs::write(dir.join(CURRENT_FILE), tampered).unwrap();
        assert_eq!(library.current().unwrap(), None, "{tampered:?}");
    }
    fs::write(dir.join(CURRENT_FILE), "collection-000001\n").unwrap();
    assert_eq!(
        library.current().unwrap(),
        Some(CollectionKey::new("collection-000001"))
    );
}

#[test]
fn an_older_file_is_migrated_and_its_original_kept_at_the_first_save() {
    let temp = TempDir::new("library-migrate");
    let dir = temp.path();
    let library = JsonSceneLibrary::open_with(dir, decode_v0).unwrap();
    let original = v0_file();
    fs::write(dir.join("collection-000001.json"), &original).unwrap();
    let key = CollectionKey::new("collection-000001");
    let document = library.load(&key).unwrap();
    assert_eq!(document, small_document());
    // Reading changes nothing on disk.
    assert_eq!(file_names(dir), ["collection-000001.json"]);
    library.save(&key, &named("Saved")).unwrap();
    assert_eq!(
        file_names(dir),
        ["collection-000001.json", "collection-000001.json.v0"]
    );
    assert_eq!(
        fs::read(dir.join("collection-000001.json.v0")).unwrap(),
        original
    );
    // The backup is written once.
    library.save(&key, &named("Again")).unwrap();
    assert_eq!(file_names(dir).len(), 2);
    assert_eq!(library.load(&key).unwrap(), named("Again"));
}

#[test]
fn the_single_file_of_adr_0026_is_adopted_into_an_empty_library_only() {
    let temp = TempDir::new("library-adopt");
    let legacy = temp.path().join("scenes.json");
    let dir = temp.path().join("scene-collections");
    let library = JsonSceneLibrary::open(&dir).unwrap();
    assert_eq!(library.adopt(&legacy).unwrap(), None);

    fs::write(&legacy, b"garbage").unwrap();
    assert!(matches!(
        library.adopt(&legacy),
        Err(SceneFileError::NotSceneFile | SceneFileError::Invalid(_))
    ));
    assert_eq!(fs::read(&legacy).unwrap(), b"garbage");
    assert_eq!(library.list().unwrap(), []);

    let bytes = schema::encode(&rich_document()).unwrap();
    fs::write(&legacy, &bytes).unwrap();
    let key = library.adopt(&legacy).unwrap().unwrap();
    assert_eq!(library.load(&key).unwrap(), rich_document());
    assert_eq!(library.current().unwrap(), Some(key));
    assert_eq!(fs::read(&legacy).unwrap(), bytes);
    // Once the library has a collection, the old file is left alone.
    assert_eq!(library.adopt(&legacy).unwrap(), None);
    assert_eq!(library.list().unwrap().len(), 1);
}

#[test]
fn the_collections_service_switches_and_keeps_everything_across_restarts() {
    let temp = TempDir::new("library-service");
    let dir = temp.path().join("scene-collections");

    let opened = SceneCollections::open(Arc::new(JsonSceneLibrary::open(&dir).unwrap())).unwrap();
    assert!(opened.created);
    let collections = opened.collections;
    let service = Arc::clone(collections.service());
    service.add_scene(Some("Intro")).unwrap();
    let show = collections.create(Some("Show")).unwrap();
    collections.switch(&show).unwrap();
    service.add_scene(Some("Live")).unwrap();
    service.flush().unwrap();
    assert_eq!(service.save_state(), SaveState::Saved);
    let untitled = collections.list().unwrap()[0].key.clone();
    drop(service);
    drop(collections);

    // The next start opens Show, and Untitled kept its scene.
    let opened = SceneCollections::open(Arc::new(JsonSceneLibrary::open(&dir).unwrap())).unwrap();
    assert!(!opened.created);
    assert_eq!(opened.unreadable, Vec::<CollectionKey>::new());
    let collections = opened.collections;
    assert_eq!(collections.open_key(), show);
    let names: Vec<String> = collections
        .service()
        .snapshot()
        .scenes()
        .iter()
        .map(|scene| scene.name.clone())
        .collect();
    assert_eq!(names, ["Live"]);
    collections.switch(&untitled).unwrap();
    assert_eq!(collections.service().snapshot().scenes()[0].name, "Intro");

    // A collection corrupted on disk cannot be switched to, and the next
    // start falls back to another one without touching it.
    fs::write(dir.join(format!("{}.json", show.as_str())), b"{").unwrap();
    assert!(collections.switch(&show).is_err());
    assert_eq!(collections.open_key(), untitled);
    fs::write(dir.join(CURRENT_FILE), show.as_str()).unwrap();
    drop(collections);
    let opened = SceneCollections::open(Arc::new(JsonSceneLibrary::open(&dir).unwrap())).unwrap();
    assert_eq!(opened.unreadable, std::slice::from_ref(&show));
    assert_eq!(opened.collections.open_key(), untitled);
    assert_eq!(
        fs::read(dir.join(format!("{}.json", show.as_str()))).unwrap(),
        b"{"
    );
}
