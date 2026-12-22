use std::fs;
use std::sync::Arc;

use openrecord_application::services::scene::{SaveState, SceneService};
use openrecord_domain::ids::SceneId;
use serde_json::{json, Value};

use super::fixture::{
    float_bits, rich_document, small_document, transforms, v0_file, MARKER, TEST_MIGRATIONS,
};
use super::*;
use crate::paths::SCENES_FILE;
use crate::test_support::TempDir;

/// The decoder of a build whose history has a step from version 0.
fn decode_v0(bytes: &[u8]) -> Result<Decoded, DecodeError> {
    schema::decode_with(bytes, TEST_MIGRATIONS)
}

fn open(path: &Path) -> JsonSceneRepository {
    let opened = JsonSceneRepository::open(path).unwrap();
    assert_eq!(opened.set_aside, None);
    assert_eq!(opened.migrated_from, None);
    opened.repository
}

fn file_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// `small_document`'s file, changed by `change`.
fn small_file(change: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut value: Value =
        serde_json::from_slice(&schema::encode(&small_document()).unwrap()).unwrap();
    change(&mut value);
    serde_json::to_vec_pretty(&value).unwrap()
}

/// Neither the path nor anything planted in the collection appears in
/// `message`.
fn assert_private(message: &str, path: &Path) {
    assert!(!message.contains(MARKER), "{message}");
    assert!(!message.contains(SCENES_FILE), "{message}");
    assert!(
        !message.contains(&*path.parent().unwrap().to_string_lossy()),
        "{message}"
    );
}

#[test]
fn a_missing_file_holds_nothing_and_nothing_is_created_before_a_save() {
    let dir = TempDir::new("scenes-missing");
    let path = dir.path().join("config").join(SCENES_FILE);
    let repository = open(&path);
    assert_eq!(repository.load().unwrap(), None);
    assert!(repository.path().is_absolute());
    assert!(!dir.path().join("config").exists(), "open creates nothing");

    repository.save(&small_document()).unwrap();
    assert!(path.is_file(), "the first save creates the directory");
    assert_eq!(repository.load().unwrap(), Some(small_document()));
    assert_eq!(file_names(&dir.path().join("config")), [SCENES_FILE]);
}

#[test]
fn a_rich_collection_round_trips_with_its_bookkeeping() {
    let dir = TempDir::new("scenes-round-trip");
    let path = dir.path().join(SCENES_FILE);
    let document = rich_document();
    open(&path).save(&document).unwrap();

    let loaded = open(&path).load().unwrap().unwrap();
    assert_eq!(loaded, document);
    assert_eq!(loaded.active, Some(SceneId::from_raw(2)));
    assert_eq!(loaded.next_id, 100);
    let before: Vec<Vec<u32>> = transforms(&document).iter().map(float_bits).collect();
    let after: Vec<Vec<u32>> = transforms(&loaded).iter().map(float_bits).collect();
    assert_eq!(
        after, before,
        "every float, -0.0 included, reads back bit for bit"
    );
    assert_eq!(file_names(dir.path()), [SCENES_FILE]);
}

#[test]
fn the_file_carries_its_format_and_version() {
    let dir = TempDir::new("scenes-format");
    let path = dir.path().join(SCENES_FILE);
    open(&path).save(&small_document()).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.ends_with("}\n"));
    assert!(text.contains("\n  \"version\": 15,\n"), "pretty-printed");
    let value: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["format"], "openrecord.scenes");
    assert_eq!(value["version"], 15);
    assert_eq!(value["next_id"], 4);
    assert_eq!(value["active_scene"], 1);
    assert_eq!(value["collection"]["name"], "Small");
}

#[test]
fn a_corrupt_file_is_kept_aside_byte_for_byte() {
    let invalid_collection = small_file(|v| {
        v["collection"]["scenes"][0]["items"][0]["content"] =
            json!({ "type": "scene", "scene": 1 });
    });
    let not_a_scene_file = br#"{"format":"openrecord.destinations","version":1}"#.to_vec();
    for (label, bytes) in [
        ("garbage", b"\x00\xffnot a scene file{{".to_vec()),
        ("another format", not_a_scene_file),
        ("a cycle", invalid_collection),
        ("version 0", v0_file()),
    ] {
        let dir = TempDir::new("scenes-corrupt");
        let path = dir.path().join(SCENES_FILE);
        fs::write(&path, &bytes).unwrap();

        let opened = JsonSceneRepository::open(&path).unwrap();
        let aside = opened.set_aside.clone().expect(label);
        let name = aside.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("scenes.json.corrupt-"), "{label}: {name}");
        assert_eq!(fs::read(&aside).unwrap(), bytes, "{label}");
        assert!(!path.exists(), "{label}");
        assert_eq!(opened.repository.load().unwrap(), None, "{label}");

        opened.repository.save(&small_document()).unwrap();
        assert_eq!(
            fs::read(&aside).unwrap(),
            bytes,
            "{label}: never overwritten"
        );
        assert_eq!(file_names(dir.path()), [SCENES_FILE.to_owned(), name]);
    }
}

#[test]
fn a_newer_format_is_refused_and_left_untouched() {
    let dir = TempDir::new("scenes-newer");
    let path = dir.path().join(SCENES_FILE);
    let newer = small_file(|v| {
        v["version"] = json!(16);
        v["collection"]["layouts"] = json!([{ "canvas": "mobile" }]);
    });
    fs::write(&path, &newer).unwrap();
    let error = JsonSceneRepository::open(&path).unwrap_err();
    assert!(
        matches!(
            error,
            SceneFileError::NewerSchema {
                found: 16,
                supported: 15
            }
        ),
        "{error:?}"
    );
    assert_private(&error.to_string(), &path);
    assert_eq!(fs::read(&path).unwrap(), newer);
    assert_eq!(file_names(dir.path()), [SCENES_FILE]);
    // The failed open released its claim.
    fs::remove_file(&path).unwrap();
    assert!(JsonSceneRepository::open(&path).is_ok());
}

#[test]
fn a_file_past_the_size_cap_is_refused_and_left_untouched() {
    let dir = TempDir::new("scenes-too-large");
    let path = dir.path().join(SCENES_FILE);
    // Valid JSON of a newer version, padded past the cap: it may be a
    // newer build's file, so it is not set aside.
    let mut bytes = small_file(|v| v["version"] = json!(16));
    bytes.resize(usize::try_from(MAX_SCENE_FILE_BYTES).unwrap() + 10, b' ');
    fs::write(&path, &bytes).unwrap();
    let error = JsonSceneRepository::open(&path).unwrap_err();
    assert!(
        matches!(error, SceneFileError::TooLarge { limit } if limit == 16 * 1024 * 1024),
        "{error:?}"
    );
    assert_eq!(error.to_string(), "the scene file is larger than 16 MiB");
    assert!(fs::read(&path).unwrap() == bytes, "left byte for byte");
    assert_eq!(file_names(dir.path()), [SCENES_FILE]);
}

#[test]
fn a_path_opens_once_per_process() {
    let dir = TempDir::new("scenes-claim");
    let path = dir.path().join(SCENES_FILE);
    let first = open(&path);
    let error = JsonSceneRepository::open(&path).unwrap_err();
    assert!(matches!(error, SceneFileError::AlreadyOpen));
    // The same spelling through another relative form is the same claim.
    let error = JsonSceneRepository::open(dir.path().join(".").join(SCENES_FILE)).unwrap_err();
    assert!(matches!(error, SceneFileError::AlreadyOpen), "{error:?}");
    // Another file opens independently.
    let other = open(&dir.path().join("other.json"));
    drop(first);
    drop(other);
    assert!(JsonSceneRepository::open(&path).is_ok());
}

#[test]
fn a_failed_save_keeps_the_file_and_memory_and_names_nothing_private() {
    let dir = TempDir::new("scenes-write-fails");
    let path = dir.path().join(SCENES_FILE);
    let repository = open(&path);
    repository.save(&small_document()).unwrap();
    let before = fs::read(&path).unwrap();

    // A directory in place of the file makes the rename over it fail.
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    let error = repository.save(&rich_document()).unwrap_err();
    let message = error.to_string();
    assert!(
        message.contains("cannot access the scene file"),
        "{message}"
    );
    assert_private(&message, &path);
    assert_eq!(repository.load().unwrap(), Some(small_document()));

    fs::remove_dir(&path).unwrap();
    fs::write(&path, &before).unwrap();
    assert_eq!(file_names(dir.path()), [SCENES_FILE]);
}

#[test]
fn a_collection_too_large_to_read_back_is_not_saved() {
    use openrecord_domain::ids::SourceId;
    use openrecord_domain::scene::SceneCollection;
    use openrecord_domain::source::{Source, SourceKind, TextAlign};

    let dir = TempDir::new("scenes-write-too-large");
    let path = dir.path().join(SCENES_FILE);
    let repository = open(&path);
    repository.save(&small_document()).unwrap();
    let before = fs::read(&path).unwrap();

    let text: String = std::iter::repeat_n('😀', 4096).collect();
    let sources = (0..1100_u64)
        .map(|n| {
            Source::new(
                SourceId::from_raw(10 + n),
                format!("Text {n}"),
                SourceKind::Text {
                    text: text.clone(),
                    size_px: 64,
                    rgba: 0xFFFF_FFFF,
                    align: TextAlign::Left,
                    outline: None,
                },
            )
        })
        .collect();
    let big = SceneDocument {
        collection: SceneCollection::from_parts("Big".into(), sources, Vec::new()).unwrap(),
        active: None,
        next_id: 2000,
    };
    let error = repository.write(&big).unwrap_err();
    assert!(
        matches!(error, SceneFileError::TooLargeToWrite { .. }),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "the scene collection is larger than 16 MiB once saved, so it was not saved"
    );
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(repository.load().unwrap(), Some(small_document()));
    assert_eq!(file_names(dir.path()), [SCENES_FILE]);
}

#[test]
fn a_migrated_file_keeps_its_original_before_the_first_save() {
    let dir = TempDir::new("scenes-migrate");
    let path = dir.path().join(SCENES_FILE);
    let original = v0_file();
    fs::write(&path, &original).unwrap();

    let opened = JsonSceneRepository::open_with(&path, decode_v0).unwrap();
    assert_eq!(opened.migrated_from, Some(0));
    assert_eq!(opened.set_aside, None);
    let repository = opened.repository;
    assert_eq!(repository.load().unwrap(), Some(small_document()));
    // Opening wrote nothing.
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_eq!(file_names(dir.path()), [SCENES_FILE]);

    repository.save(&small_document()).unwrap();
    assert_eq!(
        file_names(dir.path()),
        [SCENES_FILE, "scenes.json.v0"].map(String::from)
    );
    assert_eq!(
        fs::read(dir.path().join("scenes.json.v0")).unwrap(),
        original
    );
    let value: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(value["version"], 15);

    // Later saves keep the one copy.
    repository.save(&rich_document()).unwrap();
    assert_eq!(file_names(dir.path()).len(), 2);
    drop(repository);
    // The file is current now: this build's table opens it as it is.
    assert_eq!(open(&path).load().unwrap(), Some(rich_document()));
}

#[test]
fn the_original_of_a_migration_never_replaces_an_earlier_copy() {
    let dir = TempDir::new("scenes-migrate-twice");
    let path = dir.path().join(SCENES_FILE);
    fs::write(dir.path().join("scenes.json.v0"), b"an earlier copy").unwrap();
    let original = v0_file();
    fs::write(&path, &original).unwrap();

    let repository = JsonSceneRepository::open_with(&path, decode_v0)
        .unwrap()
        .repository;
    repository.save(&small_document()).unwrap();
    assert_eq!(
        fs::read(dir.path().join("scenes.json.v0")).unwrap(),
        b"an earlier copy"
    );
    assert_eq!(
        fs::read(dir.path().join("scenes.json.v0-1")).unwrap(),
        original
    );
}

#[test]
fn a_failed_copy_of_the_original_fails_the_save() {
    let dir = TempDir::new("scenes-migrate-no-room");
    let path = dir.path().join(SCENES_FILE);
    let original = v0_file();
    fs::write(&path, &original).unwrap();
    // Every name the copy may take is taken.
    fs::write(dir.path().join("scenes.json.v0"), b"taken").unwrap();
    for n in 1..1000 {
        fs::write(dir.path().join(format!("scenes.json.v0-{n}")), b"taken").unwrap();
    }

    let repository = JsonSceneRepository::open_with(&path, decode_v0)
        .unwrap()
        .repository;
    let error = repository.save(&rich_document()).unwrap_err();
    assert_private(&error.to_string(), &path);
    assert_eq!(fs::read(&path).unwrap(), original, "not overwritten");
    assert_eq!(repository.load().unwrap(), Some(small_document()));

    // Once a name is free, the next save keeps the copy and goes through.
    fs::remove_file(dir.path().join("scenes.json.v0-500")).unwrap();
    repository.save(&rich_document()).unwrap();
    assert_eq!(
        fs::read(dir.path().join("scenes.json.v0-500")).unwrap(),
        original
    );
    assert_eq!(repository.load().unwrap(), Some(rich_document()));
}

#[test]
fn nothing_private_reaches_debug_output() {
    let dir = TempDir::new("scenes-debug");
    let path = dir.path().join(SCENES_FILE);
    let repository = open(&path);
    repository.save(&rich_document()).unwrap();
    let debug = format!("{repository:?}");
    assert!(debug.contains("JsonSceneRepository"), "{debug}");
    assert!(!debug.contains(MARKER), "{debug}");
}

#[test]
fn the_service_repairs_a_loaded_file_and_saves_it_on_the_next_flush() {
    let dir = TempDir::new("scenes-service");
    let path = dir.path().join(SCENES_FILE);
    fs::write(
        &path,
        small_file(|v| {
            v["active_scene"] = json!(99);
            v["next_id"] = json!(1);
        }),
    )
    .unwrap();

    let service = SceneService::new(Arc::new(open(&path))).unwrap();
    assert_eq!(service.active(), Some(SceneId::from_raw(1)));
    assert_eq!(service.save_state(), SaveState::Pending);
    service.flush().unwrap();
    assert_eq!(service.save_state(), SaveState::Saved);
    let value: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(value["active_scene"], 1);
    assert_eq!(value["next_id"], 4);

    // An edit reaches the file on the next flush, and a reopened service
    // starts from it.
    let added = service.add_scene(Some("Second")).unwrap();
    service.flush().unwrap();
    drop(service);
    let reopened = SceneService::new(Arc::new(open(&path))).unwrap();
    assert!(reopened.snapshot().scene(added).is_some());
    assert_eq!(reopened.document().collection.scenes().len(), 2);
    assert_eq!(reopened.save_state(), SaveState::Saved);
}

#[test]
fn identifiers_at_the_top_of_the_range_load_and_new_ones_are_refused() {
    use openrecord_domain::scene::SceneError;

    let dir = TempDir::new("scenes-top-id");
    let path = dir.path().join(SCENES_FILE);
    fs::write(
        &path,
        small_file(|v| {
            v["collection"]["scenes"][0]["items"][0]["id"] = json!(u64::MAX);
            v["next_id"] = json!(u64::MAX);
        }),
    )
    .unwrap();

    let service = SceneService::new(Arc::new(open(&path))).unwrap();
    assert_eq!(service.document().next_id, u64::MAX);
    let revision = service.revision();
    // The allocator saturates: the next identifier would repeat one in
    // use, so the collection refuses it and nothing changes.
    assert_eq!(
        service.add_scene(Some("Another")),
        Err(SceneError::DuplicateId(u64::MAX))
    );
    assert_eq!(service.revision(), revision);
    assert_eq!(service.document().collection.scenes().len(), 1);
}
