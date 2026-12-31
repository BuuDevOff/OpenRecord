//! The collection files of Streamlabs Desktop
//! (`slobs-client/SceneCollections/*.json`).
//!
//! No public page describes them and no file of a user was at hand: what is
//! read here was never compared with a real one. So the shape is checked
//! before anything is taken, and a file that differs is refused whole. The
//! kinds of sources and their settings are named as OBS Studio names them.
//!
//! A file is a tree of nodes: `scenes` and `sources` each hold `items`. A
//! scene lists its items back to front, those of a folder among them at
//! their place on the canvas, so folders are left out and nothing moves.
//! With two outputs, an item says which `display` it is on.

use openrecord_application::ports::scene_import::OtherProgram;
use openrecord_application::ports::scene_report::ImportReason;
use serde_json::Value;

use super::{
    canvas, flag, list, number, text, RawCollection, RawContent, RawFilter, RawItem, RawScene,
    RawSource,
};

const VERTICAL: &str = "vertical";

/// The collection in `file`, or `None` when it is not one of Streamlabs.
pub(super) fn read(file: &Value) -> Option<RawCollection> {
    // Older files have the tree itself at the top, newer ones under `data`.
    let root = file
        .get("data")
        .filter(|data| data.is_object())
        .unwrap_or(file);
    let scenes = nodes(root.get("scenes")?)?;
    let sources = nodes(root.get("sources")?)?;
    let whole = scenes
        .iter()
        .all(|scene| has_id(scene) && scene.get("sceneItems").and_then(nodes).is_some())
        && sources
            .iter()
            .all(|source| has_id(source) && !text(source, "type").is_empty());
    if scenes.is_empty() || !whole {
        return None;
    }

    let sizes = root.get("baseResolutions");
    let size = |display: &str, otherwise: Option<&Value>| {
        let found = sizes.and_then(|sizes| sizes.get(display)).or(otherwise);
        found.map(|size| {
            (
                number(size, "baseWidth", 0.0),
                number(size, "baseHeight", 0.0),
            )
        })
    };
    let horizontal = canvas(size("horizontal", root.get("baseResolution")).unwrap_or_default());
    let vertical = size(VERTICAL, None)
        .filter(|(width, height)| *width >= 1.0 && height > width)
        .map_or((1080.0, 1920.0), canvas);

    let mut raw_scenes = Vec::new();
    for scene in scenes {
        let items = scene.get("sceneItems").and_then(nodes).unwrap_or_default();
        let (tall, wide): (Vec<&Value>, Vec<&Value>) = items
            .iter()
            .filter(|item| text(item, "sceneNodeType") != "folder")
            .partition(|item| text(item, "display") == VERTICAL);
        let folders = items
            .iter()
            .any(|item| text(item, "sceneNodeType") == "folder");
        let name = text(scene, "name");
        raw_scenes.push(RawScene {
            key: text(scene, "id").to_owned(),
            name: name.to_owned(),
            canvas: horizontal,
            items: wide.into_iter().map(item).collect(),
            filters: Vec::new(),
            lost: folders
                .then_some(ImportReason::Folders)
                .into_iter()
                .collect(),
        });
        if !tall.is_empty() {
            raw_scenes.push(RawScene {
                key: format!("{}:{VERTICAL}", text(scene, "id")),
                name: format!("{name} (vertical)"),
                canvas: vertical,
                items: tall.into_iter().map(item).collect(),
                filters: Vec::new(),
                lost: Vec::new(),
            });
        }
    }
    Some(RawCollection {
        program: OtherProgram::Streamlabs,
        // The name is in another file.
        name: String::new(),
        current: scenes
            .iter()
            .find(|scene| flag(scene, "active", false))
            .map(|scene| text(scene, "id").to_owned()),
        sources: sources.iter().map(source).collect(),
        scenes: raw_scenes,
        groups: Vec::new(),
        // Whether a file holds shortcuts or transitions is not known.
        extras: Vec::new(),
    })
}

/// The `items` of a node.
fn nodes(node: &Value) -> Option<&[Value]> {
    node.get("items")?.as_array().map(Vec::as_slice)
}

fn has_id(node: &Value) -> bool {
    !text(node, "id").is_empty()
}

fn source(value: &Value) -> RawSource {
    let filters = value
        .get("filters")
        .map_or(&[][..], |filters| list(filters, "items"));
    RawSource {
        key: text(value, "id").to_owned(),
        id: text(value, "type").to_owned(),
        name: text(value, "name").to_owned(),
        settings: value.get("settings").cloned().unwrap_or_default(),
        filters: filters
            .iter()
            .map(|filter| RawFilter {
                id: text(filter, "type").to_owned(),
                name: text(filter, "name").to_owned(),
                enabled: flag(filter, "enabled", true),
                settings: filter.get("settings").cloned().unwrap_or_default(),
            })
            .collect(),
        // How it says them is not known.
        own_volume: false,
    }
}

fn item(value: &Value) -> RawItem {
    let crop = value.get("crop").unwrap_or(&Value::Null);
    RawItem {
        shows: RawContent::Key(text(value, "sourceId").to_owned()),
        visible: flag(value, "visible", true),
        locked: flag(value, "locked", false),
        position: (number(value, "x", 0.0), number(value, "y", 0.0)),
        scale: (number(value, "scaleX", 1.0), number(value, "scaleY", 1.0)),
        rotation: number(value, "rotation", 0.0),
        align: 5,
        bounds: None,
        crop: ["left", "top", "right", "bottom"].map(|edge| number(crop, edge, 0.0)),
        blend: blend(text(value, "blendingMode")),
        blend_method: false,
        scale_filter: String::new(),
        animated: false,
    }
}

/// `OBS_BLEND_MULTIPLY` as the other files write it, `multiply`.
fn blend(name: &str) -> String {
    name.trim_start_matches("OBS_BLEND_").to_lowercase()
}
