//! The layers over all scenes in the scene file (ADR-0464), and the step
//! that gives older files none.
//!
//! The collection has `layers`, a list from back to front of `{ "scene",
//! "visible", "transition", "duration_ms", "excluded", "on_pc",
//! "on_mobile", "in_recording", "in_stream" }`: the scene shown, whether it
//! is on, one of `cut`, `fade`, `slide_left`, `slide_right`, `slide_top` and
//! `slide_bottom`, and the scenes it is not drawn over.
//!
//! The version is said in one place, [`SINCE`].

use openrecord_domain::ids::SceneId;
use openrecord_domain::scene::{LayerTransitionKind, SceneLayer};
use serde::{Deserialize, Serialize};

use super::Migration;

/// The first version whose files have layers.
const SINCE: u64 = 24;

/// The step to version [`SINCE`]: no layer over the scenes, as those builds
/// drew them.
pub(in crate::scenes) const TO_LAYERS: Migration = Migration {
    from: SINCE - 1,
    apply: without_layers,
};

fn without_layers(value: &mut serde_json::Value) -> Result<(), ()> {
    value
        .get_mut("collection")
        .and_then(serde_json::Value::as_object_mut)
        .ok_or(())?
        .insert("layers".into(), serde_json::Value::Array(Vec::new()));
    Ok(())
}

// Four places it shows in, as the domain has them.
#[allow(clippy::struct_excessive_bools)]
#[derive(Serialize, Deserialize)]
pub(super) struct SceneLayerFile {
    scene: u64,
    visible: bool,
    transition: LayerTransitionFile,
    duration_ms: u32,
    excluded: Vec<u64>,
    on_pc: bool,
    on_mobile: bool,
    in_recording: bool,
    in_stream: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum LayerTransitionFile {
    Cut,
    Fade,
    SlideLeft,
    SlideRight,
    SlideTop,
    SlideBottom,
}

impl From<&SceneLayer> for SceneLayerFile {
    fn from(layer: &SceneLayer) -> Self {
        Self {
            scene: layer.scene.get(),
            visible: layer.visible,
            transition: match layer.transition {
                LayerTransitionKind::Cut => LayerTransitionFile::Cut,
                LayerTransitionKind::Fade => LayerTransitionFile::Fade,
                LayerTransitionKind::SlideLeft => LayerTransitionFile::SlideLeft,
                LayerTransitionKind::SlideRight => LayerTransitionFile::SlideRight,
                LayerTransitionKind::SlideTop => LayerTransitionFile::SlideTop,
                LayerTransitionKind::SlideBottom => LayerTransitionFile::SlideBottom,
            },
            duration_ms: layer.duration_ms,
            excluded: layer.excluded.iter().map(|scene| scene.get()).collect(),
            on_pc: layer.on_pc,
            on_mobile: layer.on_mobile,
            in_recording: layer.in_recording,
            in_stream: layer.in_stream,
        }
    }
}

impl From<SceneLayerFile> for SceneLayer {
    fn from(layer: SceneLayerFile) -> Self {
        Self {
            scene: SceneId::from_raw(layer.scene),
            visible: layer.visible,
            transition: match layer.transition {
                LayerTransitionFile::Cut => LayerTransitionKind::Cut,
                LayerTransitionFile::Fade => LayerTransitionKind::Fade,
                LayerTransitionFile::SlideLeft => LayerTransitionKind::SlideLeft,
                LayerTransitionFile::SlideRight => LayerTransitionKind::SlideRight,
                LayerTransitionFile::SlideTop => LayerTransitionKind::SlideTop,
                LayerTransitionFile::SlideBottom => LayerTransitionKind::SlideBottom,
            },
            duration_ms: layer.duration_ms,
            excluded: layer.excluded.into_iter().map(SceneId::from_raw).collect(),
            on_pc: layer.on_pc,
            on_mobile: layer.on_mobile,
            in_recording: layer.in_recording,
            in_stream: layer.in_stream,
        }
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::scenes::SceneDocument;
    use openrecord_domain::scene::{LayerProblem, SceneError};
    use serde_json::{json, Value};

    use super::super::{decode, encode, DecodeError};
    use super::*;
    use crate::scenes::fixture::rich_document;

    /// The rich document with a layer of each transition kind on its first
    /// scenes, no two alike.
    fn layered(kinds: &[LayerTransitionKind]) -> SceneDocument {
        let mut document = rich_document();
        let ids: Vec<SceneId> = document
            .collection
            .scenes()
            .iter()
            .map(|scene| scene.id)
            .collect();
        let layers = kinds.iter().zip(&ids).enumerate().map(|(at, (kind, id))| {
            let others = ids.iter().copied().filter(|other| other != id);
            SceneLayer {
                visible: at == 0,
                transition: *kind,
                duration_ms: 50 + u32::try_from(at).unwrap(),
                excluded: others.take(at).collect(),
                on_pc: at != 1,
                on_mobile: at != 2,
                in_recording: at != 0,
                in_stream: at != 1,
                ..SceneLayer::new(*id)
            }
        });
        document.collection.set_layers(layers.collect()).unwrap();
        document
    }

    #[test]
    fn every_setting_of_a_layer_round_trips() {
        for kinds in LayerTransitionKind::ALL.chunks(3) {
            let document = layered(kinds);
            assert_eq!(document.collection.layers().len(), 3);
            let decoded = decode(&encode(&document).unwrap()).unwrap();
            assert_eq!(decoded.document, document);
            assert_eq!(decoded.migrated_from, None);
        }
    }

    #[test]
    fn a_file_from_before_the_layers_opens_without_any() {
        let document = layered(&LayerTransitionKind::ALL[..3]);
        let mut value: Value = serde_json::from_slice(&encode(&document).unwrap()).unwrap();
        value["version"] = json!(SINCE - 1);
        let collection = value["collection"].as_object_mut().unwrap();
        collection.remove("layers").unwrap();
        let old = decode(&serde_json::to_vec(&value).unwrap()).unwrap();
        assert_eq!(old.migrated_from, Some(SINCE - 1));
        assert_eq!(old.document, rich_document());
    }

    #[test]
    fn layers_that_break_a_rule_are_refused() {
        let bytes = encode(&layered(&LayerTransitionKind::ALL[..3])).unwrap();
        let refused = |change: fn(&mut Value)| {
            let mut value: Value = serde_json::from_slice(&bytes).unwrap();
            change(&mut value["collection"]["layers"]);
            decode(&serde_json::to_vec(&value).unwrap()).map(|decoded| decoded.document)
        };
        assert_eq!(
            refused(|layers| layers[0]["duration_ms"] = json!(5)),
            Err(DecodeError::Invalid(Some(SceneError::InvalidLayer(
                LayerProblem::Duration
            ))))
        );
        assert_eq!(
            refused(|layers| layers[0]["scene"] = json!(9_999)),
            Err(DecodeError::Invalid(Some(SceneError::UnknownScene(
                SceneId::from_raw(9_999)
            ))))
        );
        assert_eq!(
            refused(|layers| layers[0]["transition"] = json!("spin")),
            Err(DecodeError::Invalid(None))
        );
    }
}
