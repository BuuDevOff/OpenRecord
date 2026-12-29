//! Media playlist and audio file sources in the scene file (ADR-0274),
//! and files of the version before reading unchanged.

use openrecord_domain::scene::SourceProblem;
use serde_json::{json, Value};

use super::*;
use crate::scenes::fixture::{rich_document, small_document, source_item};

/// One scene placing a shuffled playlist with every switch off, an empty
/// playlist, an audio file with its switches off and one with no file
/// yet.
fn media_document() -> SceneDocument {
    let shuffled = MediaPlaylist {
        files: vec![
            "C:\\Clips\\intro é \"1\".mkv".into(),
            "/home/someone/b.mp4".into(),
        ],
        looping: false,
        order: PlaylistOrder::Shuffled { seed: u64::MAX - 1 },
        restart_on_activate: false,
        paused: true,
        cue: PlaylistCue {
            position: 7,
            serial: 3,
        },
    };
    let once = AudioFile {
        file: Some("D:\\Music\\bed \"2\".wav".into()),
        looping: false,
        restart_on_activate: false,
    };
    let collection = SceneCollection::from_parts(
        "Media".into(),
        vec![
            Source::new(
                SourceId::from_raw(2),
                "Clips",
                SourceKind::MediaPlaylist(shuffled),
            ),
            Source::new(
                SourceId::from_raw(3),
                "Empty",
                SourceKind::MediaPlaylist(MediaPlaylist::default()),
            ),
            Source::new(SourceId::from_raw(4), "Bed", SourceKind::AudioFile(once)),
            Source::new(
                SourceId::from_raw(5),
                "Jingle",
                SourceKind::AudioFile(AudioFile::default()),
            ),
        ],
        vec![Scene {
            id: SceneId::from_raw(1),
            name: "Main".into(),
            items: vec![
                source_item(6, 2),
                source_item(7, 3),
                source_item(8, 4),
                source_item(9, 5),
            ],
            mobile_items: None,
        }],
    )
    .unwrap();
    SceneDocument {
        collection,
        active: Some(SceneId::from_raw(1)),
        next_id: 10,
    }
}

fn to_value(document: &SceneDocument) -> Value {
    serde_json::from_slice(&encode(document).unwrap()).unwrap()
}

#[test]
fn playlists_and_audio_files_round_trip_and_are_spelled_as_documented() {
    let document = media_document();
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
            "type": "media_playlist",
            "files": ["C:\\Clips\\intro é \"1\".mkv", "/home/someone/b.mp4"],
            "looping": false,
            "order": { "type": "shuffled", "seed": u64::MAX - 1 },
            "restart_on_activate": false,
            "paused": true,
            "cue": { "position": 7, "serial": 3 }
        })
    );
    assert_eq!(
        sources[1]["kind"],
        json!({
            "type": "media_playlist",
            "files": [],
            "looping": true,
            "order": { "type": "in_order" },
            "restart_on_activate": true,
            "paused": false,
            "cue": { "position": 0, "serial": 0 }
        })
    );
    assert_eq!(
        sources[2]["kind"],
        json!({
            "type": "audio_file",
            "file": "D:\\Music\\bed \"2\".wav",
            "looping": false,
            "restart_on_activate": false
        })
    );
    assert_eq!(
        sources[3]["kind"],
        json!({
            "type": "audio_file",
            "file": null,
            "looping": true,
            "restart_on_activate": true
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
        let mut again = to_value(&decoded.document);
        assert_eq!(again["version"], VERSION);
        again["version"] = json!(before);
        assert_eq!(again, value);
    }
}

#[test]
fn playlist_and_audio_file_settings_are_checked_when_read() {
    let with_kind = |source: usize, change: &dyn Fn(&mut Value)| {
        let mut value = to_value(&media_document());
        change(&mut value["collection"]["sources"][source]["kind"]);
        decode(&serde_json::to_vec(&value).unwrap()).map(|decoded| decoded.document)
    };
    let refused = |problem| {
        Err(DecodeError::Invalid(Some(SceneError::InvalidSource(
            problem,
        ))))
    };
    assert_eq!(
        with_kind(0, &|kind| kind["files"] = json!(["a.mp4", ""])),
        refused(SourceProblem::PathEmpty)
    );
    assert_eq!(
        with_kind(0, &|kind| kind["files"] = json!(vec!["a.mp4"; 1001])),
        refused(SourceProblem::PlaylistCount)
    );
    assert_eq!(
        with_kind(2, &|kind| kind["file"] = json!("a\u{7}b.wav")),
        refused(SourceProblem::PathControlCharacter)
    );
    for (source, field) in [(0, "cue"), (0, "order"), (2, "restart_on_activate")] {
        assert_eq!(
            with_kind(source, &|kind| {
                kind.as_object_mut().unwrap().remove(field);
            }),
            Err(DecodeError::Invalid(None)),
            "{field}"
        );
    }
    assert_eq!(
        with_kind(0, &|kind| kind["order"] = json!({ "type": "random" })),
        Err(DecodeError::Invalid(None))
    );
}
