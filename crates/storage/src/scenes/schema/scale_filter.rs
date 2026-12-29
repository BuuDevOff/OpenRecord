//! The scale filter of an item in the scene file (version 14, ADR-0293),
//! and the step that gives the items of older files Automatic.

use openrecord_domain::scene::ScaleFilter;
use serde::{Deserialize, Serialize};

use super::Migration;

/// Version 13 to 14: every item, group members included, is scaled by the
/// `automatic` filter, as those builds drew it.
pub(in crate::scenes) const V13_TO_V14: Migration = Migration {
    from: 13,
    apply: v13_to_v14,
};

fn v13_to_v14(value: &mut serde_json::Value) -> Result<(), ()> {
    // serde_json parses at most 128 levels, which bounds this recursion.
    fn items(list: &mut serde_json::Value) -> Result<(), ()> {
        for item in list.as_array_mut().ok_or(())? {
            let object = item.as_object_mut().ok_or(())?;
            object.insert("scale_filter".into(), "automatic".into());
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
    }
    Ok(())
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ScaleFilterV14 {
    Automatic,
    Nearest,
    Bilinear,
    Bicubic,
    Area,
}

impl From<ScaleFilter> for ScaleFilterV14 {
    fn from(filter: ScaleFilter) -> Self {
        match filter {
            ScaleFilter::Automatic => Self::Automatic,
            ScaleFilter::Nearest => Self::Nearest,
            ScaleFilter::Bilinear => Self::Bilinear,
            ScaleFilter::Bicubic => Self::Bicubic,
            ScaleFilter::Area => Self::Area,
        }
    }
}

impl From<ScaleFilterV14> for ScaleFilter {
    fn from(filter: ScaleFilterV14) -> Self {
        match filter {
            ScaleFilterV14::Automatic => Self::Automatic,
            ScaleFilterV14::Nearest => Self::Nearest,
            ScaleFilterV14::Bilinear => Self::Bilinear,
            ScaleFilterV14::Bicubic => Self::Bicubic,
            ScaleFilterV14::Area => Self::Area,
        }
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::scenes::SceneDocument;
    use openrecord_domain::ids::{SceneId, SceneItemId};
    use openrecord_domain::scene::{
        EffectProblem, ItemContent, Scene, SceneCollection, SceneError, SceneItem,
    };
    use serde_json::{json, Value};

    use super::super::{decode, encode, DecodeError, VERSION};
    use super::*;
    use crate::scenes::fixture::{rich_document, small_document, source_item};

    /// One item per filter, the last one in a group.
    fn document() -> SceneDocument {
        let (_, sources, _) = small_document().collection.into_parts();
        let mut items: Vec<SceneItem> = ScaleFilter::ALL
            .into_iter()
            .zip(10..)
            .map(|(scale_filter, id)| SceneItem {
                scale_filter,
                ..source_item(id, 2)
            })
            .collect();
        let member = items.pop().unwrap();
        items.push(SceneItem::new(
            SceneItemId::from_raw(20),
            ItemContent::Group(vec![member]),
        ));
        SceneDocument {
            collection: SceneCollection::from_parts(
                "Scaled".into(),
                sources,
                vec![Scene {
                    id: SceneId::from_raw(1),
                    name: "Main".into(),
                    items,
                    mobile_items: None,
                }],
            )
            .unwrap(),
            active: Some(SceneId::from_raw(1)),
            next_id: 21,
        }
    }

    fn to_value(document: &SceneDocument) -> Value {
        serde_json::from_slice(&encode(document).unwrap()).unwrap()
    }

    fn read(value: &Value) -> Result<SceneDocument, DecodeError> {
        decode(&serde_json::to_vec(value).unwrap()).map(|decoded| decoded.document)
    }

    #[test]
    fn every_filter_round_trips_and_is_spelled_as_documented() {
        let document = document();
        assert_eq!(
            decode(&encode(&document).unwrap()).unwrap().document,
            document
        );
        let value = to_value(&document);
        let items = &value["collection"]["scenes"][0]["items"];
        let spelled: Vec<&Value> = (0..4).map(|index| &items[index]["scale_filter"]).collect();
        assert_eq!(spelled, ["automatic", "nearest", "bilinear", "bicubic"]);
        assert_eq!(items[4]["scale_filter"], "automatic");
        assert_eq!(items[4]["content"]["items"][0]["scale_filter"], "area");
    }

    /// `items` and their members without the field version 13 did not have.
    fn strip(items: &mut Value) {
        for item in items.as_array_mut().unwrap() {
            item.as_object_mut()
                .unwrap()
                .remove("scale_filter")
                .unwrap();
            if let Some(members) = item["content"].get_mut("items") {
                strip(members);
            }
        }
    }

    #[test]
    fn a_version_13_file_loads_with_every_item_automatic() {
        for document in [small_document(), rich_document()] {
            let mut value = to_value(&document);
            value["version"] = json!(13);
            for scene in value["collection"]["scenes"].as_array_mut().unwrap() {
                strip(&mut scene["items"]);
            }
            let decoded = decode(&serde_json::to_vec(&value).unwrap()).unwrap();
            assert_eq!(decoded.migrated_from, Some(13));
            // The documents' own items are all Automatic.
            assert_eq!(decoded.document, document);
            assert_eq!(to_value(&decoded.document)["version"], VERSION);
        }
        let value = json!({
            "format": "openrecord.scenes", "version": 13,
            "next_id": 1, "active_scene": null,
            "collection": { "name": "A", "sources": [], "scenes": [{ "id": 1, "name": "B", "items": [3] }] }
        });
        assert_eq!(read(&value), Err(DecodeError::Invalid(None)));
    }

    #[test]
    fn a_filter_the_scene_cannot_hold_is_refused() {
        let mut value = to_value(&document());
        value["collection"]["scenes"][0]["items"][4]["scale_filter"] = json!("area");
        assert_eq!(
            read(&value),
            Err(DecodeError::Invalid(Some(SceneError::InvalidEffect(
                EffectProblem::NotASource
            ))))
        );
        for change in [Some(json!("lanczos")), None] {
            let mut value = to_value(&document());
            let item = value["collection"]["scenes"][0]["items"][0]
                .as_object_mut()
                .unwrap();
            match change {
                Some(change) => item.insert("scale_filter".into(), change),
                None => item.remove("scale_filter"),
            };
            assert_eq!(read(&value), Err(DecodeError::Invalid(None)));
        }
    }
}
