//! The region a display source keeps, in the scene file (version 7,
//! ADR-0196), and version 6 files reading with the whole display.

use openrecord_domain::scene::SourceProblem;
use serde_json::{json, Value};

use super::*;
use crate::scenes::fixture::{rich_document, source_item};

/// A display keeping its top-left quarter, beside a display keeping all
/// of it.
fn region_document() -> SceneDocument {
    let display = |id: u64| {
        Source::new(
            SourceId::from_raw(id),
            "Screen",
            SourceKind::Display {
                target: Some(CaptureTarget {
                    key: "display:1".into(),
                    label: "Display 1".into(),
                }),
                cursor: true,
            },
        )
    };
    let mut corner = display(2);
    corner.region = Some(SourceRegion::new(0, 0, 1280, 720));
    let collection = SceneCollection::from_parts(
        "Regions".into(),
        vec![corner, display(3)],
        vec![Scene {
            id: SceneId::from_raw(1),
            name: "Main".into(),
            items: vec![source_item(4, 2), source_item(5, 3)],
            mobile_items: None,
        }],
    )
    .unwrap();
    SceneDocument {
        collection,
        active: Some(SceneId::from_raw(1)),
        next_id: 6,
    }
}

fn to_value(document: &SceneDocument) -> Value {
    serde_json::from_slice(&encode(document).unwrap()).unwrap()
}

#[test]
fn a_region_round_trips_and_is_spelled_as_documented() {
    let document = region_document();
    let value = to_value(&document);
    assert_eq!(value["version"], VERSION);
    let sources = &value["collection"]["sources"];
    assert_eq!(
        sources[0]["region"],
        json!({ "x": 0, "y": 0, "width": 1280, "height": 720 })
    );
    assert_eq!(sources[1]["region"], Value::Null);
    let back = decode(&encode(&document).unwrap()).unwrap();
    assert_eq!(back.migrated_from, None);
    assert_eq!(back.document, document);
}

#[test]
fn version_6_sources_keep_the_whole_display() {
    let mut value = to_value(&rich_document());
    value["version"] = json!(6);
    for source in value["collection"]["sources"].as_array_mut().unwrap() {
        source.as_object_mut().unwrap().remove("region").unwrap();
    }
    let decoded = decode(&serde_json::to_vec(&value).unwrap()).unwrap();
    assert_eq!(decoded.migrated_from, Some(6));
    assert_eq!(decoded.document, rich_document());
    assert!(decoded
        .document
        .collection
        .sources()
        .iter()
        .all(|source| source.region.is_none()));
    // Written again, every source has the field.
    let again = to_value(&decoded.document);
    assert!(again["collection"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .all(|source| source["region"] == Value::Null));
}

#[test]
fn a_region_is_checked_when_read() {
    let with_region = |index: usize, region: Value| {
        let mut value = to_value(&region_document());
        value["collection"]["sources"][index]["region"] = region;
        decode(&serde_json::to_vec(&value).unwrap())
    };
    assert_eq!(
        with_region(0, json!({ "x": 1, "y": 0, "width": 2, "height": 2 })),
        Err(DecodeError::Invalid(Some(SceneError::InvalidSource(
            SourceProblem::Region
        ))))
    );
    assert_eq!(
        with_region(0, json!({ "x": 0, "y": 0, "width": 0, "height": 2 })),
        Err(DecodeError::Invalid(Some(SceneError::InvalidSource(
            SourceProblem::Region
        ))))
    );
    assert_eq!(
        with_region(0, json!({ "x": 0, "y": 0, "width": 2 })),
        Err(DecodeError::Invalid(None))
    );
    assert!(with_region(1, json!({ "x": 2, "y": 2, "width": 4, "height": 4 })).is_ok());
    let mut value = to_value(&rich_document());
    // The rich document's second source is a window.
    value["collection"]["sources"][1]["region"] =
        json!({ "x": 0, "y": 0, "width": 2, "height": 2 });
    assert_eq!(
        decode(&serde_json::to_vec(&value).unwrap()),
        Err(DecodeError::Invalid(Some(SceneError::InvalidSource(
            SourceProblem::RegionNotDisplay
        ))))
    );
}
