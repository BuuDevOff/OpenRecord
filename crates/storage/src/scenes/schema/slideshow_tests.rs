//! Slideshow sources in the scene file (version 5, ADR-0165), and version
//! 4 files reading unchanged.

use openrecord_domain::scene::SourceProblem;
use serde_json::{json, Value};

use super::*;
use crate::scenes::fixture::{rich_document, small_document, source_item};

/// One scene placing a slideshow of files and one of a folder.
fn slideshow_document() -> SceneDocument {
    let files = Slideshow {
        slides: Slides::Files(vec![
            "C:\\Slides\\one é.png".into(),
            "C:\\Slides\\two \"b\".jpg".into(),
        ]),
        slide_ms: 7_500,
        transition: SlideTransition::Fade { ms: 750 },
        end: SlideshowEnd::Stop,
        shuffle: true,
    };
    let folder = Slideshow {
        slides: Slides::Folder("/home/someone/Slides".into()),
        slide_ms: 2_000,
        transition: SlideTransition::Cut,
        end: SlideshowEnd::Loop,
        shuffle: false,
    };
    let collection = SceneCollection::from_parts(
        "Slides".into(),
        vec![
            Source::new(SourceId::from_raw(2), "Files", SourceKind::Slideshow(files)),
            Source::new(
                SourceId::from_raw(3),
                "Folder",
                SourceKind::Slideshow(folder),
            ),
            Source::new(
                SourceId::from_raw(4),
                "Empty",
                SourceKind::Slideshow(Slideshow::default()),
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
fn a_slideshow_round_trips_and_is_spelled_as_documented() {
    let document = slideshow_document();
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
            "type": "slideshow",
            "slides": {
                "type": "files",
                "files": ["C:\\Slides\\one é.png", "C:\\Slides\\two \"b\".jpg"]
            },
            "slide_ms": 7500,
            "transition": { "type": "fade", "ms": 750 },
            "end": "stop",
            "shuffle": true
        })
    );
    assert_eq!(
        sources[1]["kind"],
        json!({
            "type": "slideshow",
            "slides": { "type": "folder", "folder": "/home/someone/Slides" },
            "slide_ms": 2000,
            "transition": { "type": "cut" },
            "end": "loop",
            "shuffle": false
        })
    );
    assert_eq!(
        sources[2]["kind"]["slides"],
        json!({ "type": "files", "files": [] })
    );
}

#[test]
fn version_4_files_read_unchanged() {
    for document in [small_document(), rich_document()] {
        let mut value = to_value(&document);
        value["version"] = json!(4);
        let decoded = decode(&serde_json::to_vec(&value).unwrap()).unwrap();
        assert_eq!(decoded.migrated_from, Some(4));
        assert_eq!(decoded.document, document);
        // Written again, the file is the current version and otherwise
        // the same.
        let mut again = to_value(&decoded.document);
        assert_eq!(again["version"], VERSION);
        again["version"] = json!(4);
        assert_eq!(again, value);
    }
}

#[test]
fn slideshow_settings_are_checked_when_read() {
    let with_show = |change: &dyn Fn(&mut Value)| {
        let mut value = to_value(&slideshow_document());
        change(&mut value["collection"]["sources"][0]["kind"]);
        decode(&serde_json::to_vec(&value).unwrap()).map(|decoded| decoded.document)
    };
    assert_eq!(
        with_show(&|kind| kind["slide_ms"] = json!(10)),
        Err(DecodeError::Invalid(Some(SceneError::InvalidSource(
            SourceProblem::SlideTiming
        ))))
    );
    assert_eq!(
        with_show(&|kind| kind["transition"] = json!({ "type": "fade", "ms": 9_000 })),
        Err(DecodeError::Invalid(Some(SceneError::InvalidSource(
            SourceProblem::SlideTiming
        ))))
    );
    assert_eq!(
        with_show(&|kind| kind["slides"]["files"] = json!(vec!["a.png"; 1001])),
        Err(DecodeError::Invalid(Some(SceneError::InvalidSource(
            SourceProblem::SlideCount
        ))))
    );
    assert_eq!(
        with_show(&|kind| kind["slides"] = json!({ "type": "folder", "folder": "" })),
        Err(DecodeError::Invalid(Some(SceneError::InvalidSource(
            SourceProblem::PathEmpty
        ))))
    );
    for broken in [
        json!({ "type": "folder" }),
        json!({ "type": "playlist", "files": [] }),
        json!(["a.png"]),
    ] {
        assert_eq!(
            with_show(&|kind| kind["slides"] = broken.clone()),
            Err(DecodeError::Invalid(None)),
            "{broken}"
        );
    }
    assert_eq!(
        with_show(&|kind| kind["end"] = json!("bounce")),
        Err(DecodeError::Invalid(None))
    );
    assert_eq!(
        with_show(&|kind| {
            kind.as_object_mut().unwrap().remove("shuffle");
        }),
        Err(DecodeError::Invalid(None))
    );
}
