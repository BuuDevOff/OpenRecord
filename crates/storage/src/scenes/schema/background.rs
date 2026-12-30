//! The blurred background of an item in the scene file (version 19,
//! ADR-0446), and the step that gives the items of older files none.

use super::Migration;

/// Version 18 to 19: no item, on either canvas, group members included,
/// has a blurred background, as those builds drew it.
pub(in crate::scenes) const V18_TO_V19: Migration = Migration {
    from: 18,
    apply: v18_to_v19,
};

fn v18_to_v19(value: &mut serde_json::Value) -> Result<(), ()> {
    // serde_json parses at most 128 levels, which bounds this recursion.
    fn items(list: &mut serde_json::Value) -> Result<(), ()> {
        for item in list.as_array_mut().ok_or(())? {
            let object = item.as_object_mut().ok_or(())?;
            object.insert("blurred_background".into(), false.into());
            if let Some(members) = object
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
    use openrecord_domain::ids::{SceneId, SceneItemId};
    use openrecord_domain::scene::{ItemContent, SceneItem};
    use serde_json::{json, Value};

    use super::super::{decode, encode, VERSION};
    use crate::scenes::fixture::{small_document, source_item};

    /// `items` and their members without the field version 18 did not have.
    fn strip(items: &mut Value) {
        for item in items.as_array_mut().unwrap() {
            let object = item.as_object_mut().unwrap();
            object.remove("blurred_background").unwrap();
            if let Some(members) = item["content"].get_mut("items") {
                strip(members);
            }
        }
    }

    #[test]
    fn the_background_round_trips_and_a_version_18_file_has_none() {
        let mut document = small_document();
        let (name, sources, mut scenes) = document.collection.into_parts();
        let blurred = |id| SceneItem {
            blurred_background: true,
            ..source_item(id, 2)
        };
        let group = SceneItem::new(
            SceneItemId::from_raw(71),
            ItemContent::Group(vec![blurred(72)]),
        );
        scenes[0].mobile_items = Some(vec![blurred(70), group]);
        let main: SceneId = scenes[0].id;
        document.next_id = document.next_id.max(80);
        document.collection =
            openrecord_domain::scene::SceneCollection::from_parts(name, sources, scenes).unwrap();
        let bytes = encode(&document).unwrap();
        assert_eq!(decode(&bytes).unwrap().document, document);

        let mut value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["version"], VERSION);
        value["version"] = json!(18);
        for scene in value["collection"]["scenes"].as_array_mut().unwrap() {
            strip(&mut scene["items"]);
            if !scene["mobile_items"].is_null() {
                strip(&mut scene["mobile_items"]);
            }
        }
        let old = decode(&serde_json::to_vec(&value).unwrap()).unwrap();
        assert_eq!(old.migrated_from, Some(18));
        let own = old.document.collection.scene(main).unwrap();
        let own = own.mobile_items.as_ref().unwrap();
        assert!(!own[0].blurred_background);
        assert!(!own[1].members()[0].blurred_background);
    }
}
