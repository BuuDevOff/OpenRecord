//! Network sources in the scene file (ADR-0304).

use openrecord_domain::scene::SourceProblem;
use openrecord_domain::source::NetworkProblem;
use serde_json::{json, Value};

use super::*;
use crate::scenes::fixture::source_item;

/// One scene placing a network source with an address and one without.
fn document() -> SceneDocument {
    let kinds = [
        SourceKind::Network(NetworkSource {
            address: Some("http://192.168.1.20:8080/live.ts?token=a".into()),
        }),
        SourceKind::Network(NetworkSource::default()),
    ];
    let sources: Vec<_> = (2..)
        .zip(kinds)
        .map(|(id, kind)| Source::new(SourceId::from_raw(id), "Source", kind))
        .collect();
    let items = (2..4).map(|id| source_item(id + 10, id)).collect();
    let collection = SceneCollection::from_parts(
        "Live".into(),
        sources,
        vec![Scene {
            id: SceneId::from_raw(1),
            name: "Main".into(),
            items,
            mobile_items: None,
        }],
    )
    .unwrap();
    SceneDocument {
        collection,
        active: Some(SceneId::from_raw(1)),
        next_id: 20,
    }
}

#[test]
fn the_addresses_come_back_as_they_were_and_are_spelled_as_documented() {
    let document = document();
    let bytes = encode(&document).unwrap();
    assert_eq!(decode(&bytes).unwrap().document, document);
    let file: Value = serde_json::from_slice(&bytes).unwrap();
    let kinds: Vec<_> = file["collection"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|source| source["kind"].clone())
        .collect();
    assert_eq!(
        kinds,
        [
            json!({ "type": "network", "address": "http://192.168.1.20:8080/live.ts?token=a" }),
            json!({ "type": "network", "address": null }),
        ]
    );
}

#[test]
fn a_file_with_an_address_that_cannot_be_read_is_refused() {
    let bytes = encode(&document()).unwrap();
    let with = |index: usize, key: &str, value: &str| {
        let mut file: Value = serde_json::from_slice(&bytes).unwrap();
        file["collection"]["sources"][index]["kind"][key] = json!(value);
        decode(&serde_json::to_vec(&file).unwrap()).err()
    };
    assert_eq!(
        with(0, "address", "file:///C:/private.mp4"),
        Some(DecodeError::Invalid(Some(SceneError::InvalidSource(
            SourceProblem::NetworkAddress(NetworkProblem::Scheme)
        ))))
    );
}
