//! The timeline of an item in the scene file (ADR-0463), and the step that
//! gives the items of older files none.
//!
//! `"timeline": null`, or:
//!
//! ```json
//! { "length_ms": 1000, "easing": "in_out", "on_start": true,
//!   "repeats": false, "keys": [
//!     { "at_ms": 0, "x": -400.0, "y": 0.0, "turn_deg": 0.0, "size": 1.0,
//!       "opacity": 0.0 } ] }
//! ```
//!
//! `easing` is one of `linear`, `in`, `out`, `in_out`, or the four points of
//! a curve in thousandths.

use openrecord_domain::scene::{Keyframe, Timeline, Vec2};
use openrecord_domain::studio::{Bezier, Easing};
use serde::{Deserialize, Serialize};

use super::Migration;

/// The version before the timelines. To give this step another place among
/// the versions, change this number, `VERSION` and the tables of steps.
const BEFORE: u64 = 22;

/// Every item, on either canvas, group members included, has no timeline.
pub(in crate::scenes) const TO_TIMELINES: Migration = Migration {
    from: BEFORE,
    apply: add_timelines,
};

fn add_timelines(value: &mut serde_json::Value) -> Result<(), ()> {
    // serde_json parses at most 128 levels, which bounds this recursion.
    fn items(list: &mut serde_json::Value) -> Result<(), ()> {
        for item in list.as_array_mut().ok_or(())? {
            let object = item.as_object_mut().ok_or(())?;
            object.insert("timeline".into(), serde_json::Value::Null);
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

#[derive(Serialize, Deserialize)]
pub(super) struct StoredTimeline {
    length_ms: u32,
    easing: StoredEasing,
    on_start: bool,
    repeats: bool,
    keys: Vec<StoredKey>,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum StoredEasing {
    Named(NamedEasing),
    Curve([i16; 4]),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum NamedEasing {
    Linear,
    In,
    Out,
    InOut,
}

#[derive(Serialize, Deserialize)]
struct StoredKey {
    at_ms: u32,
    x: f32,
    y: f32,
    turn_deg: f32,
    size: f32,
    opacity: f32,
}

impl From<&Timeline> for StoredTimeline {
    fn from(line: &Timeline) -> Self {
        Self {
            length_ms: line.length_ms,
            easing: match line.easing {
                Easing::Linear => StoredEasing::Named(NamedEasing::Linear),
                Easing::In => StoredEasing::Named(NamedEasing::In),
                Easing::Out => StoredEasing::Named(NamedEasing::Out),
                Easing::InOut => StoredEasing::Named(NamedEasing::InOut),
                Easing::Curve(curve) => StoredEasing::Curve(curve.points()),
            },
            on_start: line.on_start,
            repeats: line.repeats,
            keys: line
                .keys
                .iter()
                .map(|key| StoredKey {
                    at_ms: key.at_ms,
                    x: key.offset.x,
                    y: key.offset.y,
                    turn_deg: key.turn_deg,
                    size: key.size,
                    opacity: key.opacity,
                })
                .collect(),
        }
    }
}

impl StoredTimeline {
    /// The timeline; `None` for a curve that is none. Its values are checked
    /// with the collection.
    pub(super) fn into_domain(self) -> Option<Timeline> {
        Some(Timeline {
            length_ms: self.length_ms,
            easing: match self.easing {
                StoredEasing::Named(NamedEasing::Linear) => Easing::Linear,
                StoredEasing::Named(NamedEasing::In) => Easing::In,
                StoredEasing::Named(NamedEasing::Out) => Easing::Out,
                StoredEasing::Named(NamedEasing::InOut) => Easing::InOut,
                StoredEasing::Curve(points) => Easing::Curve(Bezier::new(points).ok()?),
            },
            on_start: self.on_start,
            repeats: self.repeats,
            keys: self
                .keys
                .into_iter()
                .map(|key| Keyframe {
                    at_ms: key.at_ms,
                    offset: Vec2::new(key.x, key.y),
                    turn_deg: key.turn_deg,
                    size: key.size,
                    opacity: key.opacity,
                })
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::scenes::SceneDocument;
    use openrecord_domain::scene::{SceneError, TimelineProblem};
    use serde_json::{json, Value};

    use super::super::{decode, encode, DecodeError, VERSION};
    use super::*;
    use crate::scenes::fixture::{rich_document, small_document};

    /// `items` and their members without a timeline field.
    fn strip(items: &mut Value) {
        for item in items.as_array_mut().unwrap() {
            item.as_object_mut().unwrap().remove("timeline").unwrap();
            if let Some(members) = item["content"].get_mut("items") {
                strip(members);
            }
        }
    }

    /// `document` as the version before wrote it.
    fn before(document: &SceneDocument) -> Vec<u8> {
        let mut value: Value = serde_json::from_slice(&encode(document).unwrap()).unwrap();
        assert_eq!(value["version"], VERSION);
        value["version"] = json!(BEFORE);
        for scene in value["collection"]["scenes"].as_array_mut().unwrap() {
            strip(&mut scene["items"]);
            if !scene["mobile_items"].is_null() {
                strip(&mut scene["mobile_items"]);
            }
        }
        serde_json::to_vec(&value).unwrap()
    }

    /// The small document whose first item has the timeline `line`.
    fn with(line: Timeline) -> SceneDocument {
        let mut document = small_document();
        let (scene, item) = {
            let first = &document.collection.scenes()[0];
            (first.id, first.items[0].id)
        };
        document
            .collection
            .set_item_timeline(scene, item, Some(line))
            .unwrap();
        document
    }

    fn line(easing: Easing) -> Timeline {
        Timeline {
            easing,
            repeats: true,
            on_start: false,
            keys: vec![
                Keyframe {
                    offset: Vec2::new(-400.0, 12.5),
                    turn_deg: 360.0,
                    size: 0.5,
                    opacity: 0.25,
                    ..Keyframe::at_rest(0)
                },
                Keyframe::at_rest(500),
            ],
            ..Timeline::new()
        }
    }

    #[test]
    fn a_timeline_round_trips_with_every_easing() {
        for easing in [
            Easing::Linear,
            Easing::In,
            Easing::Out,
            Easing::InOut,
            Easing::Curve(Bezier::PAST_THE_END),
        ] {
            let document = with(line(easing));
            let decoded = decode(&encode(&document).unwrap()).unwrap();
            assert_eq!(decoded.document, document);
            assert_eq!(decoded.migrated_from, None);
        }
    }

    #[test]
    fn a_file_of_the_version_before_has_none() {
        for document in [small_document(), rich_document()] {
            let old = decode(&before(&document)).unwrap();
            assert_eq!(old.migrated_from, Some(BEFORE));
            assert_eq!(old.document, document);
        }
    }

    #[test]
    fn a_timeline_that_is_none_is_refused() {
        let bytes = encode(&with(line(Easing::Linear))).unwrap();
        let edited = |edit: fn(&mut Value)| {
            let mut value: Value = serde_json::from_slice(&bytes).unwrap();
            edit(&mut value["collection"]["scenes"][0]["items"][0]["timeline"]);
            decode(&serde_json::to_vec(&value).unwrap()).map(|decoded| decoded.document)
        };
        assert_eq!(
            edited(|line| line["length_ms"] = json!(500)),
            Err(DecodeError::Invalid(Some(SceneError::InvalidTimeline(
                TimelineProblem::Order
            ))))
        );
        assert_eq!(
            edited(|line| line["easing"] = json!([2000, 0, 0, 0])),
            Err(DecodeError::Invalid(None))
        );
    }
}
