//! The items of the Mobile canvas in the scene file (version 18,
//! ADR-0419), and the step that makes the Mobile canvas of older files
//! follow the PC one.

use super::Migration;

/// Version 17 to 18: no scene has items of its own for the Mobile canvas,
/// which shows those of the PC canvas, as those builds drew it.
pub(in crate::scenes) const V17_TO_V18: Migration = Migration {
    from: 17,
    apply: v17_to_v18,
};

fn v17_to_v18(value: &mut serde_json::Value) -> Result<(), ()> {
    let scenes = value
        .get_mut("collection")
        .and_then(|collection| collection.get_mut("scenes"))
        .and_then(serde_json::Value::as_array_mut)
        .ok_or(())?;
    for scene in scenes {
        scene
            .as_object_mut()
            .ok_or(())?
            .insert("mobile_items".into(), serde_json::Value::Null);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::scenes::SceneDocument;
    use openrecord_domain::ids::SceneItemId;
    use openrecord_domain::scene::{
        ItemContent, SceneCollection, SceneError, SceneItem, Transform, Vec2,
    };
    use openrecord_domain::studio::StudioCanvas;
    use serde_json::{json, Value};

    use super::super::{decode, encode, DecodeError, VERSION};
    use crate::scenes::fixture::{rich_document, small_document, source_item};

    /// The rich document: its first scene with a list for the Mobile canvas
    /// (a group in it), its second with an empty one, its third following.
    fn document() -> SceneDocument {
        let rich = rich_document();
        let (name, sources, mut scenes) = rich.collection.into_parts();
        let mut hidden = source_item(51, 11);
        hidden.visible = false;
        hidden.locked = true;
        hidden.transform = Transform {
            position: Vec2::new(-0.0, 1200.5),
            ..Transform::fitted_to_width(StudioCanvas::Mobile.stage())
        };
        scenes[0].mobile_items = Some(vec![
            hidden,
            SceneItem {
                name: Some("Both".into()),
                ..SceneItem::new(
                    SceneItemId::from_raw(52),
                    ItemContent::Group(vec![source_item(53, 12)]),
                )
            },
        ]);
        scenes[1].mobile_items = Some(Vec::new());
        assert!(!scenes[2].has_own_mobile_items());
        SceneDocument {
            collection: SceneCollection::from_parts(name, sources, scenes).unwrap(),
            ..rich
        }
    }

    fn to_value(document: &SceneDocument) -> Value {
        serde_json::from_slice(&encode(document).unwrap()).unwrap()
    }

    fn read(value: &Value) -> Result<SceneDocument, DecodeError> {
        decode(&serde_json::to_vec(value).unwrap()).map(|decoded| decoded.document)
    }

    #[test]
    fn a_list_an_empty_list_and_none_round_trip_apart() {
        let document = document();
        let decoded = decode(&encode(&document).unwrap()).unwrap();
        assert_eq!(decoded.document, document);
        assert_eq!(decoded.migrated_from, None);
        let value = to_value(&document);
        let scenes = &value["collection"]["scenes"];
        assert_eq!(scenes[0]["mobile_items"][0]["id"], 51);
        assert_eq!(scenes[0]["mobile_items"][1]["content"]["type"], "group");
        assert_eq!(scenes[1]["mobile_items"], json!([]));
        let following = scenes[2].as_object().unwrap();
        assert_eq!(following.get("mobile_items"), Some(&Value::Null));
    }

    #[test]
    fn a_version_17_file_opens_with_every_mobile_canvas_following() {
        for document in [small_document(), rich_document()] {
            let mut value = to_value(&document);
            value["version"] = json!(17);
            for scene in value["collection"]["scenes"].as_array_mut().unwrap() {
                let removed = scene.as_object_mut().unwrap().remove("mobile_items");
                assert_eq!(removed, Some(Value::Null));
            }
            let decoded = decode(&serde_json::to_vec(&value).unwrap()).unwrap();
            assert_eq!(decoded.migrated_from, Some(17));
            assert_eq!(decoded.document, document);
            assert_eq!(to_value(&decoded.document)["version"], VERSION);
        }
        let value = json!({
            "format": "openrecord.scenes", "version": 17,
            "next_id": 1, "active_scene": null,
            "collection": { "name": "A", "sources": [], "scenes": [3] }
        });
        assert_eq!(read(&value), Err(DecodeError::Invalid(None)));
    }

    #[test]
    fn a_mobile_list_that_breaks_a_rule_is_refused() {
        let mut value = to_value(&document());
        value["collection"]["scenes"][0]["mobile_items"][0]["id"] = json!(53);
        assert_eq!(
            read(&value),
            Err(DecodeError::Invalid(Some(SceneError::DuplicateId(53))))
        );
        let mut value = to_value(&document());
        value["collection"]["scenes"][0]["mobile_items"] = json!(7);
        assert_eq!(read(&value), Err(DecodeError::Invalid(None)));
    }
}
