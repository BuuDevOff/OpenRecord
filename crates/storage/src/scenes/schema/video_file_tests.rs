//! Video file sources in the scene file (ADR-0193), and files of the
//! version before reading unchanged.

use openrecord_domain::scene::SourceProblem;
use serde_json::{json, Value};

use super::*;
use crate::scenes::fixture::{rich_document, small_document, source_item};

/// One scene placing a video file with every switch off, one with the
/// defaults and one with no file yet.
fn video_document() -> SceneDocument {
    let once = VideoFile {
        file: Some("C:\\Clips\\intro é \"1\".mkv".into()),
        looping: false,
        restart_on_activate: false,
        paused: true,
    };
    let looping = VideoFile {
        file: Some("/home/someone/clip.mp4".into()),
        ..VideoFile::default()
    };
    let collection = SceneCollection::from_parts(
        "Clips".into(),
        vec![
            Source::new(SourceId::from_raw(2), "Once", SourceKind::VideoFile(once)),
            Source::new(
                SourceId::from_raw(3),
                "Loop",
                SourceKind::VideoFile(looping),
            ),
            Source::new(
                SourceId::from_raw(4),
                "Empty",
                SourceKind::VideoFile(VideoFile::default()),
            ),
        ],
        vec![Scene {
            id: SceneId::from_raw(1),
            name: "Main".into(),
            items: vec![source_item(5, 2), source_item(6, 3), source_item(7, 4)],
            mobile_items: None,
        }],
    )
    .unwrap();
    SceneDocument {
        collection,
        active: Some(SceneId::from_raw(1)),
        next_id: 8,
    }
}

fn to_value(document: &SceneDocument) -> Value {
    serde_json::from_slice(&encode(document).unwrap()).unwrap()
}

#[test]
fn a_video_file_round_trips_and_is_spelled_as_documented() {
    let document = video_document();
    let bytes = encode(&document).unwrap();
    let back = decode(&bytes).unwrap();
    assert_eq!(back.migrated_from, None);
    assert_eq!(back.document, document);
    let value = to_value(&document);
    assert_eq!(value["version"], VERSION);
    let sources = &value["collection"]["sources"];
    assert_eq!(
        sources[0]["kind"],
        json!({
            "type": "video_file",
            "file": "C:\\Clips\\intro é \"1\".mkv",
            "looping": false,
            "restart_on_activate": false,
            "paused": true
        })
    );
    assert_eq!(
        sources[2]["kind"],
        json!({
            "type": "video_file",
            "file": null,
            "looping": true,
            "restart_on_activate": true,
            "paused": false
        })
    );
}

#[test]
fn files_of_the_version_before_read_unchanged() {
    let before = VERSION - 1;
    for document in [small_document(), rich_document()] {
        let mut value = to_value(&document);
        value["version"] = json!(before);
        let decoded = decode(&serde_json::to_vec(&value).unwrap()).unwrap();
        assert_eq!(decoded.migrated_from, Some(before));
        assert_eq!(decoded.document, document);
        // Written again, the file is the current version and otherwise
        // the same.
        let mut again = to_value(&decoded.document);
        assert_eq!(again["version"], VERSION);
        again["version"] = json!(before);
        assert_eq!(again, value);
    }
}

#[test]
fn video_file_settings_are_checked_when_read() {
    let with_kind = |change: &dyn Fn(&mut Value)| {
        let mut value = to_value(&video_document());
        change(&mut value["collection"]["sources"][0]["kind"]);
        decode(&serde_json::to_vec(&value).unwrap()).map(|decoded| decoded.document)
    };
    assert_eq!(
        with_kind(&|kind| kind["file"] = json!("")),
        Err(DecodeError::Invalid(Some(SceneError::InvalidSource(
            SourceProblem::PathEmpty
        ))))
    );
    assert_eq!(
        with_kind(&|kind| kind["file"] = json!("a\u{7}b.mp4")),
        Err(DecodeError::Invalid(Some(SceneError::InvalidSource(
            SourceProblem::PathControlCharacter
        ))))
    );
    assert_eq!(
        with_kind(&|kind| {
            kind.as_object_mut().unwrap().remove("paused");
        }),
        Err(DecodeError::Invalid(None))
    );
}
