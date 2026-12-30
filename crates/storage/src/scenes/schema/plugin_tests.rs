//! Plugin sources in the scene file (ADR-0306).

use serde_json::{json, Value};

use super::*;
use crate::scenes::fixture::source_item;

#[test]
fn plugin_sources_round_trip_and_are_spelled_as_documented() {
    let clock = CaptureTarget {
        key: "org.example.clock".into(),
        label: "Clock é \"1\"".into(),
    };
    let set = std::collections::BTreeMap::from([("platform".to_owned(), "twitch".to_owned())]);
    let source = |id, plugin: Option<CaptureTarget>| {
        let settings = plugin.as_ref().map_or_default(|_| set.clone());
        Source::new(
            SourceId::from_raw(id),
            "Plugin",
            SourceKind::Plugin { plugin, settings },
        )
    };
    let collection = SceneCollection::from_parts(
        "Plugins".into(),
        vec![source(2, Some(clock)), source(3, None)],
        vec![Scene {
            id: SceneId::from_raw(1),
            name: "Main".into(),
            items: vec![source_item(4, 2), source_item(5, 3)],
            mobile_items: None,
        }],
    )
    .unwrap();
    let document = SceneDocument {
        collection,
        active: Some(SceneId::from_raw(1)),
        next_id: 6,
    };
    let bytes = encode(&document).unwrap();
    let back = decode(&bytes).unwrap();
    assert_eq!(back.migrated_from, None);
    assert_eq!(back.document, document);
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    let sources = &value["collection"]["sources"];
    assert_eq!(
        sources[0]["kind"],
        json!({
            "type": "plugin",
            "plugin": { "key": "org.example.clock", "label": "Clock é \"1\"" },
            "settings": { "platform": "twitch" }
        })
    );
    assert_eq!(
        sources[1]["kind"],
        json!({ "type": "plugin", "plugin": null, "settings": {} })
    );

    // Version 19 had no settings.
    let mut old = value;
    old["version"] = json!(19);
    for source in old["collection"]["sources"].as_array_mut().unwrap() {
        source["kind"].as_object_mut().unwrap().remove("settings");
    }
    let old = decode(&serde_json::to_vec(&old).unwrap()).unwrap();
    assert_eq!(old.migrated_from, Some(19));
    for source in old.document.collection.sources() {
        let SourceKind::Plugin { settings, .. } = &source.kind else {
            panic!("{source:?}");
        };
        assert_eq!(settings.len(), 0);
    }
}
