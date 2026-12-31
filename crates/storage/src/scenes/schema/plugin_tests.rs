//! Plugin sources (ADR-0306) and plugin filters (ADR-0451) in the scene
//! file.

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

#[test]
fn plugin_filters_round_trip_and_are_spelled_as_documented() {
    let gray = PluginId::parse("org.example.gray").unwrap();
    let item = SceneItem {
        filters: vec![
            SourceFilter::Plugin(PluginFilter::new(gray.clone())),
            SourceFilter::Plugin(PluginFilter {
                plugin: PluginId::parse("org.example.blur").unwrap(),
                settings: [("strength".to_owned(), "20".to_owned())].into(),
                hides: true,
            }),
        ],
        disabled_filters: DisabledFilters::NONE.with(1, true),
        ..source_item(4, 2)
    };
    let picture = SourceKind::Image { file: None };
    let collection = SceneCollection::from_parts(
        "Filters".into(),
        vec![Source::new(SourceId::from_raw(2), "Picture", picture)],
        vec![Scene {
            id: SceneId::from_raw(1),
            name: "Main".into(),
            items: vec![item],
            mobile_items: None,
        }],
    );
    let document = SceneDocument {
        collection: collection.unwrap(),
        active: Some(SceneId::from_raw(1)),
        next_id: 5,
    };
    let bytes = encode(&document).unwrap();
    assert_eq!(decode(&bytes).unwrap().document, document);
    let mut value: Value = serde_json::from_slice(&bytes).unwrap();
    let filters = &mut value["collection"]["scenes"][0]["items"][0]["filters"];
    assert_eq!(
        *filters,
        json!([
            { "type": "plugin", "enabled": true, "plugin": "org.example.gray", "settings": {},
              "hides": false },
            { "type": "plugin", "enabled": false, "plugin": "org.example.blur",
              "settings": { "strength": "20" }, "hides": true }
        ])
    );
    // What is not an identifier is not a file of ours.
    filters[0]["plugin"] = json!("not an identifier");
    let broken = decode(&serde_json::to_vec(&value).unwrap());
    assert!(matches!(broken, Err(DecodeError::Invalid(None))));
}
