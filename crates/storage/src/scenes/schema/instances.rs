//! The opacity of an item and the item of the other canvas it stands for
//! in the scene file (version 21, ADR-0458), and the step that gives the
//! items of older files neither.

use super::Migration;

/// Version 20 to 21: every item, on either canvas, group members included,
/// is opaque, as those builds drew it, and has no link to the other canvas:
/// items without one pair as those builds matched them.
pub(in crate::scenes) const V20_TO_V21: Migration = Migration {
    from: 20,
    apply: v20_to_v21,
};

fn v20_to_v21(value: &mut serde_json::Value) -> Result<(), ()> {
    // serde_json parses at most 128 levels, which bounds this recursion.
    fn items(list: &mut serde_json::Value) -> Result<(), ()> {
        for item in list.as_array_mut().ok_or(())? {
            let object = item.as_object_mut().ok_or(())?;
            object.insert("opacity".into(), 1.0.into());
            object.insert("stands_for".into(), serde_json::Value::Null);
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
    use openrecord_application::ports::scenes::SceneDocument;
    use openrecord_domain::ids::SceneItemId;
    use openrecord_domain::scene::{EffectProblem, ItemContent, SceneError, SceneItem};
    use serde_json::{json, Value};

    use super::super::{decode, encode, DecodeError, VERSION};
    use crate::scenes::fixture::{rich_document, small_document, source_item};

    /// `items` and their members without the fields version 20 did not have.
    fn strip(items: &mut Value) {
        for item in items.as_array_mut().unwrap() {
            let object = item.as_object_mut().unwrap();
            object.remove("opacity").unwrap();
            object.remove("stands_for").unwrap();
            if let Some(members) = item["content"].get_mut("items") {
                strip(members);
            }
        }
    }

    /// `document` as version 20 wrote it.
    fn version_20(document: &SceneDocument) -> Vec<u8> {
        let mut value: Value = serde_json::from_slice(&encode(document).unwrap()).unwrap();
        assert_eq!(value["version"], VERSION);
        value["version"] = json!(20);
        for scene in value["collection"]["scenes"].as_array_mut().unwrap() {
            strip(&mut scene["items"]);
            if !scene["mobile_items"].is_null() {
                strip(&mut scene["mobile_items"]);
            }
        }
        serde_json::to_vec(&value).unwrap()
    }

    /// The small document whose first scene shows source 2 twice more on the
    /// Mobile canvas: once for its first item, once in a group.
    fn instances() -> SceneDocument {
        let mut document = small_document();
        let (name, sources, mut scenes) = document.collection.into_parts();
        let first = scenes[0].items[0].id;
        let linked = SceneItem {
            opacity: 0.35,
            stands_for: Some(first),
            ..source_item(70, 2)
        };
        let gone = SceneItem {
            opacity: 0.0,
            stands_for: Some(SceneItemId::from_raw(69)),
            ..source_item(72, 2)
        };
        let group = SceneItem::new(
            SceneItemId::from_raw(71),
            ItemContent::Group(vec![gone, source_item(73, 2)]),
        );
        scenes[0].mobile_items = Some(vec![linked, group]);
        document.next_id = document.next_id.max(80);
        document.collection =
            openrecord_domain::scene::SceneCollection::from_parts(name, sources, scenes).unwrap();
        document
    }

    #[test]
    fn the_opacity_and_the_link_round_trip() {
        let document = instances();
        let bytes = encode(&document).unwrap();
        let decoded = decode(&bytes).unwrap();
        assert_eq!(decoded.document, document);
        assert_eq!(decoded.migrated_from, None);
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        let scene = &value["collection"]["scenes"][0];
        assert_eq!(scene["mobile_items"][0]["opacity"], json!(0.35));
        assert_eq!(
            scene["mobile_items"][0]["stands_for"],
            scene["items"][0]["id"]
        );
        assert_eq!(scene["items"][0]["opacity"], json!(1.0));
        assert_eq!(scene["items"][0]["stands_for"], Value::Null);
    }

    #[test]
    fn a_version_20_file_opens_as_it_was_drawn() {
        // Neither has an opacity nor a link: nothing changes.
        for document in [small_document(), rich_document()] {
            let old = decode(&version_20(&document)).unwrap();
            assert_eq!(old.migrated_from, Some(20));
            assert_eq!(old.document, document);
        }
        // On both canvases and in a group, items come opaque, without a link.
        let old = decode(&version_20(&instances())).unwrap().document;
        for scene in old.collection.scenes() {
            for item in scene.walk() {
                assert_eq!(item.stands_for, None);
                assert!((item.opacity - 1.0).abs() < f32::EPSILON);
            }
        }
    }

    #[test]
    fn an_opacity_out_of_its_range_is_refused() {
        let bytes = encode(&instances()).unwrap();
        let mut value: Value = serde_json::from_slice(&bytes).unwrap();
        value["collection"]["scenes"][0]["items"][0]["opacity"] = json!(1.5);
        assert_eq!(
            decode(&serde_json::to_vec(&value).unwrap()).map(|decoded| decoded.document),
            Err(DecodeError::Invalid(Some(SceneError::InvalidEffect(
                EffectProblem::Opacity
            ))))
        );
    }
}
