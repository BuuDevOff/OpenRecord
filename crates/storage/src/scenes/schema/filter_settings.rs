//! The settings of a plugin's filter in the scene file (version 22,
//! ADR-0467), and the step that gives the filters of older files none.

use super::Migration;

/// Version 21 to 22: no filter of a plugin, on either canvas, group members
/// included, has a setting, nor hides its source.
pub(in crate::scenes) const V21_TO_V22: Migration = Migration {
    from: 21,
    apply: v21_to_v22,
};

fn v21_to_v22(value: &mut serde_json::Value) -> Result<(), ()> {
    // serde_json parses at most 128 levels, which bounds this recursion.
    fn items(list: &mut serde_json::Value) -> Result<(), ()> {
        for item in list.as_array_mut().ok_or(())? {
            let filters = item.get_mut("filters").ok_or(())?;
            for filter in filters.as_array_mut().ok_or(())? {
                if filter.get("type").and_then(serde_json::Value::as_str) == Some("plugin") {
                    let filter = filter.as_object_mut().ok_or(())?;
                    filter.insert("settings".into(), serde_json::Map::new().into());
                    filter.insert("hides".into(), false.into());
                }
            }
            if let Some(members) = item
                .get_mut("content")
                .and_then(|content| content.get_mut("items"))
            {
                items(members)?;
            }
        }
        Ok(())
    }
    let scenes = value
        .get_mut("collection")
        .and_then(|collection| collection.get_mut("scenes"))
        .and_then(serde_json::Value::as_array_mut)
        .ok_or(())?;
    for scene in scenes {
        items(scene.get_mut("items").ok_or(())?)?;
        if let Some(own) = scene.get_mut("mobile_items").filter(|own| !own.is_null()) {
            items(own)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::scenes::SceneDocument;
    use openrecord_domain::ids::SceneItemId;
    use openrecord_domain::plugin::PluginId;
    use openrecord_domain::scene::{
        ItemContent, PluginFilter, SceneCollection, SceneItem, SourceFilter,
    };
    use serde_json::{json, Value};

    use super::super::{decode, encode, DecodeError, VERSION};
    use crate::scenes::fixture::{small_document, source_item};

    fn blurred(id: u64, strength: &str) -> SceneItem {
        let plugin = PluginId::parse("org.example.blur").unwrap();
        let settings = [("strength".to_owned(), strength.to_owned())].into();
        SceneItem {
            filters: vec![SourceFilter::Plugin(PluginFilter {
                plugin,
                settings,
                hides: strength == "30",
            })],
            ..source_item(id, 2)
        }
    }

    /// The small document with the same source blurred on both canvases,
    /// once in a group, each time with its own strength.
    fn document() -> SceneDocument {
        let mut document = small_document();
        let (name, sources, mut scenes) = document.collection.into_parts();
        scenes[0].items.push(blurred(70, "10"));
        let group = ItemContent::Group(vec![blurred(72, "30")]);
        scenes[0].mobile_items = Some(vec![
            blurred(71, "20"),
            SceneItem::new(SceneItemId::from_raw(73), group),
        ]);
        document.next_id = document.next_id.max(80);
        document.collection = SceneCollection::from_parts(name, sources, scenes).unwrap();
        document
    }

    /// Take the settings out of every plugin filter; how many there were.
    fn strip(items: &mut Value) -> usize {
        let mut found = 0;
        for item in items.as_array_mut().unwrap() {
            for filter in item["filters"].as_array_mut().unwrap() {
                found += usize::from(filter.as_object_mut().unwrap().remove("settings").is_some());
            }
            if let Some(members) = item["content"].get_mut("items") {
                found += strip(members);
            }
        }
        found
    }

    fn set_in(items: &[SceneItem]) -> usize {
        let own = |item: &SceneItem| {
            let of = |filter: &SourceFilter| match filter {
                SourceFilter::Plugin(made) => made.settings.len(),
                _ => 0,
            };
            item.filters.iter().map(of).sum::<usize>() + set_in(item.members())
        };
        items.iter().map(own).sum()
    }

    #[test]
    fn every_item_keeps_its_own_settings_and_a_version_21_file_has_none() {
        let document = document();
        let bytes = encode(&document).unwrap();
        assert_eq!(decode(&bytes).unwrap().document, document);

        let mut value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["version"], VERSION);
        value["version"] = json!(21);
        let scene = &mut value["collection"]["scenes"][0];
        assert_eq!(strip(&mut scene["items"]), 1);
        assert_eq!(strip(&mut scene["mobile_items"]), 2);
        let old = decode(&serde_json::to_vec(&value).unwrap()).unwrap();
        assert_eq!(old.migrated_from, Some(21));
        let scene = &old.document.collection.scenes()[0];
        assert_eq!(set_in(&scene.items), 0);
        let own = scene.mobile_items.as_ref().unwrap();
        assert_eq!(set_in(own), 0);
        assert_eq!(own[1].members()[0].filters.len(), 1, "the filter stays");
    }

    #[test]
    fn settings_no_plugin_can_have_are_not_a_file_of_ours() {
        let mut value: Value = serde_json::from_slice(&encode(&document()).unwrap()).unwrap();
        let own = &mut value["collection"]["scenes"][0]["mobile_items"];
        own[0]["filters"][0]["settings"] = json!({ "Not a key": "1" });
        let broken = decode(&serde_json::to_vec(&value).unwrap());
        assert!(matches!(broken, Err(DecodeError::Invalid(Some(_)))));
    }
}
