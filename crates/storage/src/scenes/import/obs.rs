//! The collection files of OBS Studio (`basic/scenes/*.json`).
//!
//! What was seen in files it wrote: `sources` holds the scenes too, as
//! sources of kind `scene` whose settings list their `items`, back to
//! front; `groups` holds the groups the same way, and the members of a
//! group are repeated in its scene with `group_item_backup`. `scene_order`
//! gives the scenes of the main canvas by name; the others name one of
//! `canvases`. An item names its source by `source_uuid`, or by `name` in
//! older files. Positions are in pixels of the canvas, whose size is
//! `resolution`, or the `scale_ref` of the items on another canvas.

use std::collections::{HashMap, HashSet};

use openrecord_application::ports::scene_import::OtherProgram;
use serde_json::Value;

use super::{
    canvas, flag, list, number, pair, text, RawBounds, RawCollection, RawContent, RawFilter,
    RawItem, RawScene, RawSource,
};

const SCENE: &str = "scene";
const GROUP: &str = "group";

/// The collection in `file`, or `None` when it is not one of OBS Studio.
pub(super) fn read(file: &Value) -> Option<RawCollection> {
    let sources = file.get("sources")?.as_array()?;
    let order = file.get("scene_order")?.as_array()?;
    let groups = list(file, "groups");
    let main_canvas = canvas(pair(file, "resolution", 0.0));
    let others: HashSet<&str> = list(file, "canvases")
        .iter()
        .filter_map(|canvas| canvas.get("info"))
        .map(|info| text(info, "uuid"))
        .filter(|uuid| !uuid.is_empty())
        .collect();
    let by_key: HashMap<&str, &Value> = groups
        .iter()
        .chain(sources)
        .map(|source| (key(source), source))
        .collect();
    // Old files name sources by their name alone.
    let by_name: HashMap<&str, &Value> = groups
        .iter()
        .chain(sources)
        .map(|source| (text(source, "name"), source))
        .collect();
    let reader = Reader { by_key, by_name };

    let position: HashMap<&str, usize> = order
        .iter()
        .enumerate()
        .map(|(index, entry)| (text(entry, "name"), index))
        .collect();
    let mut scenes: Vec<(usize, RawScene)> = Vec::new();
    for source in sources.iter().filter(|source| is(source, SCENE)) {
        let elsewhere = others.contains(text(source, "canvas_uuid"));
        let raw_items = items_of(source);
        let size = if elsewhere {
            raw_items
                .first()
                .map_or(main_canvas, |item| canvas(pair(item, "scale_ref", 0.0)))
        } else {
            main_canvas
        };
        let index = position
            .get(text(source, "name"))
            .filter(|_| !elsewhere)
            .copied()
            .unwrap_or(usize::MAX);
        scenes.push((
            index,
            RawScene {
                key: key(source).to_owned(),
                name: text(source, "name").to_owned(),
                canvas: size,
                items: reader.items(raw_items, true),
            },
        ));
    }
    scenes.sort_by_key(|(index, _)| *index);
    let scenes: Vec<RawScene> = scenes.into_iter().map(|(_, scene)| scene).collect();
    let current = text(file, "current_scene");
    Some(RawCollection {
        program: OtherProgram::ObsStudio,
        name: text(file, "name").to_owned(),
        current: scenes
            .iter()
            .find(|scene| scene.name == current)
            .map(|scene| scene.key.clone()),
        sources: sources
            .iter()
            .filter(|source| !is(source, SCENE))
            .map(source)
            .collect(),
        scenes,
    })
}

fn is(source: &Value, kind: &str) -> bool {
    text(source, "id") == kind
}

/// What items name a source by.
fn key(source: &Value) -> &str {
    match text(source, "uuid") {
        "" => text(source, "name"),
        uuid => uuid,
    }
}

fn items_of(source: &Value) -> &[Value] {
    source
        .get("settings")
        .map_or(&[], |settings| list(settings, "items"))
}

fn source(value: &Value) -> RawSource {
    RawSource {
        key: key(value).to_owned(),
        id: text(value, "id").to_owned(),
        name: text(value, "name").to_owned(),
        settings: value.get("settings").cloned().unwrap_or_default(),
        filters: list(value, "filters")
            .iter()
            .map(|filter| RawFilter {
                id: text(filter, "id").to_owned(),
                enabled: flag(filter, "enabled", true),
                settings: filter.get("settings").cloned().unwrap_or_default(),
            })
            .collect(),
    }
}

struct Reader<'a> {
    by_key: HashMap<&'a str, &'a Value>,
    by_name: HashMap<&'a str, &'a Value>,
}

impl Reader<'_> {
    /// The items of a scene, or of a group when groups are not looked into
    /// again: one never holds another.
    fn items(&self, raw: &[Value], groups: bool) -> Vec<RawItem> {
        raw.iter()
            .filter(|item| !flag(item, "group_item_backup", false))
            .filter_map(|value| self.item(value, groups))
            .collect()
    }

    fn item(&self, value: &Value, groups: bool) -> Option<RawItem> {
        let source = self
            .by_key
            .get(text(value, "source_uuid"))
            .or_else(|| self.by_name.get(text(value, "name")))?;
        let shows = if is(source, GROUP) {
            if !groups {
                return None;
            }
            let settings = source.get("settings").unwrap_or(&Value::Null);
            RawContent::Group {
                name: text(source, "name").to_owned(),
                size: (number(settings, "cx", 0.0), number(settings, "cy", 0.0)),
                items: self.items(items_of(source), false),
            }
        } else {
            RawContent::Key(key(source).to_owned())
        };
        let kind = value.get("bounds_type").and_then(Value::as_u64);
        Some(RawItem {
            shows,
            visible: flag(value, "visible", true),
            locked: flag(value, "locked", false),
            position: pair(value, "pos", 0.0),
            scale: pair(value, "scale", 1.0),
            rotation: number(value, "rot", 0.0),
            align: value.get("align").and_then(Value::as_u64).unwrap_or(5),
            bounds: kind.filter(|kind| *kind > 0).map(|kind| RawBounds {
                kind,
                size: pair(value, "bounds", 0.0),
                align: value
                    .get("bounds_align")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
            }),
            crop: ["crop_left", "crop_top", "crop_right", "crop_bottom"]
                .map(|edge| number(value, edge, 0.0)),
            blend: text(value, "blend_type").to_owned(),
            scale_filter: text(value, "scale_filter").to_owned(),
        })
    }
}
