//! Tests of the studio state file, in temporary folders.

use super::*;
use crate::test_support::TempDir;

fn saved() -> SavedStudio {
    SavedStudio {
        collection: Some(CollectionKey::new("main")),
        enabled: true,
        canvases: [
            SavedCanvas {
                program: Some(SceneId::from_raw(3)),
                preview: Some(SceneId::from_raw(4)),
                transition: Transition::wipe(700).unwrap(),
            },
            SavedCanvas {
                program: Some(SceneId::from_raw(3)),
                preview: None,
                transition: Transition::stinger(1_200, 400).unwrap(),
            },
        ],
    }
}

#[test]
fn a_missing_file_is_no_saved_state_and_creates_nothing() {
    let dir = TempDir::new("studio-missing");
    let path = dir.path().join("sub").join(STUDIO_STATE_FILE);
    let opened = JsonStudioStateStore::open(&path).unwrap();
    assert_eq!(opened.unread, None);
    assert_eq!(opened.store.load().unwrap(), None);
    assert!(!path.exists());
    assert!(!path.parent().unwrap().exists());
}

#[test]
fn a_saved_state_reads_back_the_same_after_a_restart() {
    let dir = TempDir::new("studio-round-trip");
    let path = dir.path().join(STUDIO_STATE_FILE);
    let store = JsonStudioStateStore::open(&path).unwrap().store;
    store.save(&saved()).unwrap();
    assert_eq!(store.load().unwrap(), Some(saved()));
    let reopened = JsonStudioStateStore::open(&path).unwrap();
    assert_eq!(reopened.unread, None);
    assert_eq!(reopened.store.load().unwrap(), Some(saved()));
}

#[test]
fn every_transition_kind_reads_back() {
    let dir = TempDir::new("studio-kinds");
    let path = dir.path().join(STUDIO_STATE_FILE);
    let store = JsonStudioStateStore::open(&path).unwrap().store;
    for transition in [
        Transition::CUT,
        Transition::fade(50).unwrap(),
        Transition::wipe(20_000).unwrap(),
        Transition::stinger(800, 0).unwrap(),
        Transition::stinger(800, 800).unwrap(),
    ] {
        let mut state = saved();
        state.canvases[1].transition = transition;
        store.save(&state).unwrap();
        let reopened = JsonStudioStateStore::open(&path).unwrap().store;
        assert_eq!(reopened.load().unwrap(), Some(state), "{transition:?}");
    }
}

#[test]
fn the_file_holds_identifiers_and_the_collection_key_in_version_one() {
    let dir = TempDir::new("studio-format");
    let path = dir.path().join(STUDIO_STATE_FILE);
    let store = JsonStudioStateStore::open(&path).unwrap().store;
    store.save(&saved()).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.ends_with('\n'));
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["format"], "openrecord.studio");
    assert_eq!(value["version"], 1);
    assert_eq!(value["collection"], "main");
    assert_eq!(value["pc"]["program"], 3);
    assert_eq!(value["pc"]["transition"]["kind"], "wipe");
    assert_eq!(value["pc"]["transition"]["duration_ms"], 700);
    assert!(value["pc"]["transition"].get("cut_ms").is_none());
    assert_eq!(value["mobile"]["preview"], serde_json::Value::Null);
    assert_eq!(value["mobile"]["transition"]["cut_ms"], 400);
}

#[test]
fn a_hand_written_file_without_optional_fields_is_read() {
    let dir = TempDir::new("studio-minimal");
    let path = dir.path().join(STUDIO_STATE_FILE);
    std::fs::write(
        &path,
        r#"{"format":"openrecord.studio","version":1,"enabled":false,
            "pc":{"transition":{"kind":"cut"}},
            "mobile":{"program":0,"transition":{"kind":"stinger","duration_ms":1000}}}"#,
    )
    .unwrap();
    let opened = JsonStudioStateStore::open(&path).unwrap();
    assert_eq!(opened.unread, None);
    let state = opened.store.load().unwrap().unwrap();
    assert_eq!(state.collection, None);
    assert!(!state.enabled);
    assert_eq!(state.canvases[0].program, None);
    assert_eq!(state.canvases[0].transition, Transition::CUT);
    // Zero is no scene; a stinger without a cut point cuts halfway.
    assert_eq!(state.canvases[1].program, None);
    assert_eq!(
        state.canvases[1].transition,
        Transition::stinger(1_000, 500).unwrap()
    );
}

#[test]
fn a_corrupt_or_newer_file_is_not_read_and_is_left_as_it_was() {
    let dir = TempDir::new("studio-unread");
    let path = dir.path().join(STUDIO_STATE_FILE);
    let cases: [(&str, Unread); 6] = [
        ("not json", Unread::Corrupt),
        (
            r#"{"format":"openrecord.upload","version":1}"#,
            Unread::Corrupt,
        ),
        (
            r#"{"format":"openrecord.studio","version":2}"#,
            Unread::OtherVersion(2),
        ),
        (
            r#"{"format":"openrecord.studio","version":1}"#,
            Unread::Corrupt,
        ),
        (
            r#"{"format":"openrecord.studio","version":1,"enabled":true,
                "pc":{"transition":{"kind":"fade","duration_ms":10}},
                "mobile":{"transition":{"kind":"cut"}}}"#,
            Unread::Corrupt,
        ),
        (
            r#"{"format":"openrecord.studio","version":1,"enabled":true,
                "pc":{"transition":{"kind":"spin","duration_ms":300}},
                "mobile":{"transition":{"kind":"cut"}}}"#,
            Unread::Corrupt,
        ),
    ];
    for (text, unread) in cases {
        std::fs::write(&path, text).unwrap();
        let opened = JsonStudioStateStore::open(&path).unwrap();
        assert_eq!(opened.unread, Some(unread), "{text}");
        assert_eq!(opened.store.load().unwrap(), None);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }
}

#[test]
fn a_file_too_large_is_not_read() {
    let dir = TempDir::new("studio-large");
    let path = dir.path().join(STUDIO_STATE_FILE);
    std::fs::write(&path, vec![b' '; 70 * 1024]).unwrap();
    let opened = JsonStudioStateStore::open(&path).unwrap();
    assert_eq!(opened.unread, Some(Unread::Inaccessible));
}

#[test]
fn a_failed_write_keeps_what_was_saved_and_names_no_path() {
    let dir = TempDir::new("studio-failed");
    // A file where the folder should be: the write cannot happen.
    let blocker = dir.path().join("blocker");
    std::fs::write(&blocker, b"x").unwrap();
    let store = JsonStudioStateStore::open(blocker.join(STUDIO_STATE_FILE))
        .unwrap()
        .store;
    let error = store.save(&saved()).unwrap_err().to_string();
    assert!(!error.contains("blocker"), "{error}");
    assert_eq!(store.load().unwrap(), None);
}
