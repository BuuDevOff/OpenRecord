//! Tests of the studio state file, in temporary folders.

use openrecord_application::services::studio::CollectionPairs;
use openrecord_domain::studio::{
    Bezier, Easing, Motion, MotionPreset, PairTransition, PairTransitions, Passage, Side, Turn,
};

use super::*;
use crate::test_support::TempDir;

fn saved() -> SavedStudio {
    let mut stingers = CanvasStingers::default();
    let swoosh = StingerSettings::new("stingers/tall", FrameRate::FPS_30, 400).unwrap();
    stingers.set(CanvasTarget::One(StudioCanvas::Mobile), Some(&swoosh));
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
        stingers,
        previews: [true, false],
        pairs: vec![pairs_in("main"), pairs_in("other")],
    }
}

/// Two pairs of scenes of `collection`.
fn pairs_in(collection: &str) -> CollectionPairs {
    let mut pairs = PairTransitions::default();
    for (canvas, transition) in [
        (StudioCanvas::Pc, Transition::fade(900).unwrap()),
        (StudioCanvas::Mobile, Transition::CUT),
    ] {
        pairs
            .set(PairTransition {
                canvas,
                from: SceneId::from_raw(3),
                to: SceneId::from_raw(4),
                transition,
            })
            .unwrap();
    }
    CollectionPairs {
        collection: CollectionKey::new(collection),
        pairs,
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

fn motion(motion: Motion) -> Transition {
    Transition::motion(700, motion).unwrap()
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
        Transition::wipe_toward(WipeDirection::Right, 300).unwrap(),
        Transition::wipe_toward(WipeDirection::Up, 300).unwrap(),
        Transition::wipe_toward(WipeDirection::Down, 300).unwrap(),
        Transition::stinger(800, 0).unwrap(),
        Transition::stinger(800, 800).unwrap(),
        motion(Motion::default()),
        motion(MotionPreset::Spring.settings().1),
        motion(MotionPreset::Quick.settings().1),
        motion(Motion {
            easing: Easing::Curve(Bezier::new([0, -1000, 1000, 2000]).unwrap()),
            turn: Turn::Counterclockwise,
            enter: Passage::Slide(Side::Top),
            leave: Passage::Slide(Side::Bottom),
            delay_ms: 250,
        }),
    ] {
        let mut state = saved();
        state.canvases[1].transition = transition;
        store.save(&state).unwrap();
        let reopened = JsonStudioStateStore::open(&path).unwrap().store;
        assert_eq!(reopened.load().unwrap(), Some(state), "{transition:?}");
    }
}

#[test]
fn the_file_holds_identifiers_and_the_collection_key_in_version_three() {
    let dir = TempDir::new("studio-format");
    let path = dir.path().join(STUDIO_STATE_FILE);
    let store = JsonStudioStateStore::open(&path).unwrap().store;
    store.save(&saved()).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.ends_with('\n'));
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["format"], "openrecord.studio");
    assert_eq!(value["version"], 3);
    assert_eq!(value["collection"], "main");
    assert_eq!(value["pc"]["program"], 3);
    assert_eq!(value["pc"]["transition"]["kind"], "wipe");
    assert_eq!(value["pc"]["transition"]["duration_ms"], 700);
    assert!(value["pc"]["transition"].get("cut_ms").is_none());
    assert_eq!(value["pc"]["transition"]["direction"], "left");
    assert!(value["pc"].get("stinger").is_none());
    assert_eq!(value["pc"]["preview_on"], true);
    assert_eq!(value["mobile"]["preview_on"], false);
    assert_eq!(value["mobile"]["stinger"]["folder"], "stingers/tall");
    assert_eq!(value["mobile"]["stinger"]["fps_num"], 30);
    assert_eq!(value["mobile"]["stinger"]["cut_ms"], 400);
    assert_eq!(value["mobile"]["preview"], serde_json::Value::Null);
    assert_eq!(value["mobile"]["transition"]["cut_ms"], 400);
    assert_eq!(value["pairs"].as_array().unwrap().len(), 4);
    assert_eq!(value["pairs"][1]["collection"], "main");
    assert_eq!(value["pairs"][1]["mobile"], true);
    assert_eq!(value["pairs"][1]["transition"]["kind"], "cut");
}

/// A file of the build before directions, stingers and preview switches:
/// its wipe goes left, as it did, and both previews are on.
#[test]
fn a_version_one_file_is_read_and_written_again_in_version_three() {
    let dir = TempDir::new("studio-version-one");
    let path = dir.path().join(STUDIO_STATE_FILE);
    std::fs::write(
        &path,
        r#"{"format":"openrecord.studio","version":1,"collection":"main","enabled":true,
            "pc":{"program":3,"preview":4,"transition":{"kind":"wipe","duration_ms":700}},
            "mobile":{"program":3,"preview":3,"transition":{"kind":"cut","duration_ms":0}}}"#,
    )
    .unwrap();
    let opened = JsonStudioStateStore::open(&path).unwrap();
    assert_eq!(opened.unread, None);
    let state = opened.store.load().unwrap().unwrap();
    assert_eq!(
        state.canvases[0].transition,
        Transition::wipe_toward(WipeDirection::Left, 700).unwrap()
    );
    assert_eq!(state.stingers, CanvasStingers::default());
    assert_eq!(state.previews, [true; 2]);
    assert_eq!(state.pairs, Vec::new());
    opened.store.save(&state).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"version\": 3"), "{text}");
    let again = JsonStudioStateStore::open(&path).unwrap();
    assert_eq!(again.store.load().unwrap(), Some(state));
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
    let cases: [(&str, Unread); 10] = [
        ("not json", Unread::Corrupt),
        (
            r#"{"format":"openrecord.upload","version":1}"#,
            Unread::Corrupt,
        ),
        (
            r#"{"format":"openrecord.studio","version":4}"#,
            Unread::OtherVersion(4),
        ),
        (
            r#"{"format":"openrecord.studio","version":1}"#,
            Unread::Corrupt,
        ),
        (
            r#"{"format":"openrecord.studio","version":2,"enabled":true,
                "pc":{"transition":{"kind":"wipe","duration_ms":300,"direction":"sideways"}},
                "mobile":{"transition":{"kind":"cut"}}}"#,
            Unread::Corrupt,
        ),
        (
            r#"{"format":"openrecord.studio","version":2,"enabled":true,
                "pc":{"transition":{"kind":"cut"},
                      "stinger":{"folder":"a","fps_num":0,"fps_den":1,"cut_ms":0}},
                "mobile":{"transition":{"kind":"cut"}}}"#,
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
        (
            // A curve whose time goes back.
            r#"{"format":"openrecord.studio","version":3,"enabled":true,
                "pc":{"transition":{"kind":"motion","duration_ms":300,"motion":{
                    "easing":"curve","curve":[1200,0,0,0],
                    "turn":"shortest","enter":"fade","leave":"fade"}}},
                "mobile":{"transition":{"kind":"cut"}}}"#,
            Unread::Corrupt,
        ),
        (
            // A stinger for one pair.
            r#"{"format":"openrecord.studio","version":3,"enabled":true,
                "pc":{"transition":{"kind":"cut"}},"mobile":{"transition":{"kind":"cut"}},
                "pairs":[{"collection":"main","mobile":false,"from":1,"to":2,
                    "transition":{"kind":"stinger","duration_ms":800}}]}"#,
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
fn a_newer_file_is_kept_when_a_save_replaces_it() {
    let dir = TempDir::new("studio-newer");
    let path = dir.path().join(STUDIO_STATE_FILE);
    let newer = r#"{"format":"openrecord.studio","version":4,"enabled":true}"#;
    std::fs::write(&path, newer).unwrap();
    let opened = JsonStudioStateStore::open(&path).unwrap();
    opened.store.save(&saved()).unwrap();
    let kept = path.with_extension("json.v4");
    assert_eq!(std::fs::read_to_string(kept).unwrap(), newer);
    assert_ne!(std::fs::read_to_string(&path).unwrap(), newer);
}

#[test]
fn a_file_too_large_is_not_read() {
    let dir = TempDir::new("studio-large");
    let path = dir.path().join(STUDIO_STATE_FILE);
    std::fs::write(&path, vec![b' '; 4 * 1024 * 1024 + 1]).unwrap();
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

#[test]
fn the_most_pairs_written_are_read_again() {
    let dir = TempDir::new("studio-many-pairs");
    let path = dir.path().join(STUDIO_STATE_FILE);
    let store = JsonStudioStateStore::open(&path).unwrap().store;
    let longest = motion(Motion {
        easing: Easing::Curve(Bezier::new([1000, -1000, 1000, -1000]).unwrap()),
        turn: Turn::Counterclockwise,
        enter: Passage::Slide(Side::Bottom),
        leave: Passage::Slide(Side::Bottom),
        delay_ms: 10_000,
    });
    let all = (0..12).map(|collection| {
        let mut pairs = PairTransitions::default();
        for to in 0..PairTransitions::MAX {
            let pair = PairTransition {
                canvas: StudioCanvas::Pc,
                from: SceneId::from_raw(u64::MAX),
                to: SceneId::from_raw(u64::MAX - 1 - u64::try_from(to).unwrap()),
                transition: longest,
            };
            pairs.set(pair).unwrap();
        }
        CollectionPairs {
            collection: CollectionKey::new(format!("{collection:032}")),
            pairs,
        }
    });
    let mut state = saved();
    state.pairs = all.collect();
    store.save(&state).unwrap();
    let opened = JsonStudioStateStore::open(&path).unwrap();
    assert_eq!(opened.unread, None);
    let read = opened.store.load().unwrap().unwrap().pairs;
    assert_eq!(read, state.pairs[..10]);
}
