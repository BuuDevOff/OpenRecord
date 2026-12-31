//! Collections of other programs, made into ours (ADR-0425).
//!
//! Each program has a reader of its own ([`obs`], [`streamlabs`]) that
//! turns its file into a [`RawCollection`]; what follows is common to both,
//! since Streamlabs Desktop names its sources and their settings as OBS
//! Studio does. The format of OBS Studio was learnt from a file it wrote and
//! from its public documentation, never from its code; that of Streamlabs
//! is not documented and is untested ([`streamlabs`]).
//!
//! A file is untrusted and can be older or newer than what was seen: what
//! cannot be used is left out and noted, it never refuses the rest. Nothing
//! read here is logged: names, addresses and paths are the user's.
//!
//! Everything met has a line in the report, brought or not ([`lines`],
//! ADR-0457); what each kind becomes is in one table ([`table`]).

mod filters;
mod kinds;
mod lines;
mod obs;
#[cfg(test)]
mod report_tests;
mod streamlabs;
mod table;
#[cfg(test)]
mod tests;

use std::collections::HashMap;

use openrecord_application::ports::scene_import::{OtherProgram, OtherProgramDevices, SceneImport};
use openrecord_application::ports::scene_report::{
    ImportLine, ImportReason, ImportState, ImportedThing,
};
use openrecord_application::ports::scenes::SceneDocument;
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::limits::{
    MAX_EDGE, MAX_ITEMS_PER_SCENE, MAX_NAME_CHARS, MAX_POSITION, MAX_SCALE, MAX_SCENES,
};
use openrecord_domain::scene::{
    Alignment, BlendMode, Bounds, BoundsFit, Crop, ItemContent, ScaleFilter, Scene,
    SceneCollection, SceneError, SceneItem, Transform, Vec2,
};
use openrecord_domain::source::{Source, SourceKind};
use openrecord_domain::studio::StudioCanvas;
use serde_json::Value;

use filters::Filters;

/// What a program's file holds, before it is made into ours.
struct RawCollection {
    program: OtherProgram,
    name: String,
    /// The key of the scene that was shown.
    current: Option<String>,
    sources: Vec<RawSource>,
    /// In the order the program lists them.
    scenes: Vec<RawScene>,
    groups: Vec<RawGroup>,
    /// What the file holds and is never brought.
    extras: Vec<RawExtra>,
}

/// Something that is never brought: only told.
struct RawExtra {
    thing: ImportedThing,
    name: String,
    /// Its kind, as the program calls it; empty when it has none.
    id: String,
}

/// A source, or what a program makes one.
struct RawSource {
    /// What items name it by.
    key: String,
    /// The kind, as the program calls it.
    id: String,
    name: String,
    settings: Value,
    filters: Vec<RawFilter>,
    /// Whether its sound was changed: its volume, its delay, muted.
    own_volume: bool,
}

struct RawFilter {
    id: String,
    name: String,
    enabled: bool,
    settings: Value,
}

struct RawScene {
    key: String,
    name: String,
    /// The canvas its items are placed on, in pixels.
    canvas: (f64, f64),
    /// Back to front.
    items: Vec<RawItem>,
    filters: Vec<RawFilter>,
    /// What its reader already left out of it.
    lost: Vec<ImportReason>,
}

struct RawGroup {
    key: String,
    name: String,
    filters: Vec<RawFilter>,
}

#[allow(clippy::struct_excessive_bools)] // each is a field of the file
struct RawItem {
    shows: RawContent,
    visible: bool,
    locked: bool,
    position: (f64, f64),
    scale: (f64, f64),
    /// Clockwise, in degrees.
    rotation: f64,
    /// Bits: 1 left, 2 right, 4 top, 8 bottom, none for the middle.
    align: u64,
    bounds: Option<RawBounds>,
    /// Left, top, right, bottom.
    crop: [f64; 4],
    blend: String,
    /// Whether the blend is computed in a way of its own.
    blend_method: bool,
    scale_filter: String,
    /// Whether an effect plays when it appears or goes.
    animated: bool,
}

enum RawContent {
    /// The source or the scene of this key.
    Key(String),
    /// The group of this key, with its size when the program says it.
    Group {
        key: String,
        size: (f64, f64),
        items: Vec<RawItem>,
    },
    /// Something of this name, which the file does not hold.
    Missing(String),
}

struct RawBounds {
    /// 1 to 6, in the order the program documents.
    kind: u64,
    size: (f64, f64),
    align: u64,
}

/// Why a file of another program gave nothing.
#[derive(Debug, PartialEq)]
pub(super) enum ImportProblem {
    /// Not a file of a program known here.
    NotOne,
    /// It is, and what it holds breaks a rule of ours even so.
    Invalid(SceneError),
}

/// The collection in `bytes`, a file of another program.
pub(super) fn read(
    bytes: &[u8],
    devices: &dyn OtherProgramDevices,
) -> Result<SceneImport, ImportProblem> {
    let value: Value = serde_json::from_slice(bytes).map_err(|_| ImportProblem::NotOne)?;
    let raw = obs::read(&value)
        .or_else(|| streamlabs::read(&value))
        .ok_or(ImportProblem::NotOne)?;
    convert(raw, devices).map_err(ImportProblem::Invalid)
}

/// How the canvas of a scene goes on the stage of ours: enlarged by
/// `factor`, then moved.
#[derive(Clone, Copy)]
struct Fit {
    factor: f64,
    offset: (f64, f64),
}

impl Fit {
    fn new((width, height): (f64, f64), stage: Size) -> Self {
        let (to_width, to_height) = (f64::from(stage.width), f64::from(stage.height));
        let factor = (to_width / width).min(to_height / height);
        Self {
            factor,
            offset: (
                (to_width - width * factor) / 2.0,
                (to_height - height * factor) / 2.0,
            ),
        }
    }

    /// The same inside a group, whose origin is its own.
    const fn inside(self) -> Self {
        Self {
            factor: self.factor,
            offset: (0.0, 0.0),
        }
    }
}

/// What a key names. `line` is its place in the report.
enum Known {
    Source {
        id: SourceId,
        line: usize,
        filters: Filters,
    },
    Scene {
        id: SceneId,
        line: usize,
    },
    /// Left out, and told.
    Nothing,
}

struct Converter<'a> {
    devices: &'a dyn OtherProgramDevices,
    raw_sources: HashMap<String, RawSource>,
    raw_groups: HashMap<String, RawGroup>,
    known: HashMap<String, Known>,
    /// The groups met, and their place in the report.
    groups: HashMap<String, usize>,
    sources: Vec<Source>,
    lines: Vec<ImportLine>,
    next_id: u64,
}

fn convert(
    raw: RawCollection,
    devices: &dyn OtherProgramDevices,
) -> Result<SceneImport, SceneError> {
    let keys: Vec<String> = raw
        .sources
        .iter()
        .map(|source| source.key.clone())
        .collect();
    let groups: Vec<String> = raw.groups.iter().map(|group| group.key.clone()).collect();
    let mut converter = Converter {
        devices,
        raw_sources: raw
            .sources
            .into_iter()
            .map(|source| (source.key.clone(), source))
            .collect(),
        raw_groups: raw
            .groups
            .into_iter()
            .map(|group| (group.key.clone(), group))
            .collect(),
        known: HashMap::new(),
        groups: HashMap::new(),
        sources: Vec::new(),
        lines: Vec::new(),
        next_id: 1,
    };
    let mut raw_scenes = raw.scenes;
    let beyond = raw_scenes.split_off(raw_scenes.len().min(MAX_SCENES));
    for scene in &beyond {
        // An item that shows one finds it left out, not missing.
        converter.known.insert(scene.key.clone(), Known::Nothing);
    }
    let scenes = converter.scenes(&raw_scenes);
    for scene in &beyond {
        converter.scene_left_out(scene);
    }
    let active = raw.current.and_then(|key| match converter.known.get(&key) {
        Some(Known::Scene { id, .. }) => Some(*id),
        _ => None,
    });
    converter.tell_unused(&keys, &groups);
    converter.tell_extras(&raw.extras);
    let name = clean_name(&raw.name, raw.program.name());
    let collection = converter.whole(name, scenes)?;
    Ok(SceneImport {
        document: SceneDocument {
            collection,
            active,
            next_id: converter.next_id,
        }
        .repaired(),
        program: Some(raw.program),
        notes: lines::notes(&converter.lines),
        lines: converter.lines,
    })
}

fn without_scenes(items: &mut Vec<SceneItem>) {
    items.retain_mut(|item| match &mut item.content {
        ItemContent::Scene(_) => false,
        ItemContent::Group(members) => {
            without_scenes(members);
            true
        }
        ItemContent::Source(_) => true,
    });
}

/// What the report calls the kind of a scene and of a group.
const SCENE_KIND: &str = "scene";
const GROUP_KIND: &str = "group";

impl Converter<'_> {
    fn id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Add `line` to the report. Returns its place.
    fn tell(&mut self, line: ImportLine) -> usize {
        self.lines.push(line);
        self.lines.len() - 1
    }

    /// The scenes, which may show each other: each has its identifier before
    /// the first is made.
    fn scenes(&mut self, raw_scenes: &[RawScene]) -> Vec<Scene> {
        let mut taken: Vec<String> = Vec::new();
        for raw in raw_scenes {
            // A key given twice in a broken file names one scene.
            if self.known.contains_key(&raw.key) {
                continue;
            }
            let id = SceneId::from_raw(self.id());
            let name = free_name(&clean_name(&raw.name, "Scene"), &taken);
            taken.push(name.to_lowercase());
            let line = self.scene_line(raw, &name);
            self.known
                .insert(raw.key.clone(), Known::Scene { id, line });
        }
        let mut scenes: Vec<Scene> = Vec::new();
        for raw in raw_scenes {
            let Some(Known::Scene { id, line }) = self.known.get(&raw.key) else {
                continue;
            };
            let (id, line) = (*id, *line);
            if !scenes.iter().any(|scene| scene.id == id) {
                scenes.push(self.scene(id, line, raw));
            }
        }
        scenes
    }

    /// The lines of a scene called `name` here and of its filters. Returns
    /// the place of the first.
    fn scene_line(&mut self, raw: &RawScene, name: &str) -> usize {
        let mut line = lines::line(name, SCENE_KIND, ImportedThing::Scene);
        if raw.stage() == StudioCanvas::Mobile {
            line.state = ImportState::Converted;
        }
        for reason in &raw.lost {
            line.lose(*reason);
        }
        let at = self.tell(line);
        let filters = lines::left_out(&raw.filters, name, ImportReason::NotOnSource);
        self.lines.extend(filters);
        at
    }

    /// Tell a scene past the most a collection holds.
    fn scene_left_out(&mut self, raw: &RawScene) {
        let name = clean_name(&raw.name, "Scene");
        let mut line = lines::line(&name, SCENE_KIND, ImportedThing::Scene);
        lines::leave_out(&mut line, Some(ImportReason::TooMany));
        self.tell(line);
        let filters = lines::left_out(&raw.filters, &name, ImportReason::OwnerLeftOut);
        self.lines.extend(filters);
    }

    /// Tell the sources and the groups that nothing brought shows.
    fn tell_unused(&mut self, sources: &[String], groups: &[String]) {
        for key in groups {
            let Some(group) = self.raw_groups.remove(key) else {
                continue;
            };
            let name = clean_name(&group.name, "Group");
            let mut line = lines::line(&name, GROUP_KIND, ImportedThing::Group);
            lines::leave_out(&mut line, Some(ImportReason::Unused));
            self.tell(line);
            let filters = lines::left_out(&group.filters, &name, ImportReason::OwnerLeftOut);
            self.lines.extend(filters);
        }
        for key in sources {
            let Some(source) = self.raw_sources.remove(key) else {
                continue;
            };
            // Something of a broken file that is no source.
            if source.id.is_empty() {
                continue;
            }
            let name = clean_name(&source.name, "Source");
            let mut line = lines::of_source(&source, &name);
            // A sound is shown by no scene, and says where it is set.
            if !line.reasons.contains(&ImportReason::Sound) {
                lines::leave_out(&mut line, Some(ImportReason::Unused));
            }
            self.tell(line);
            let filters = lines::left_out(&source.filters, &name, ImportReason::OwnerLeftOut);
            self.lines.extend(filters);
        }
    }

    /// Tell what is never brought.
    fn tell_extras(&mut self, extras: &[RawExtra]) {
        for extra in extras {
            let name = clean_name(&extra.name, "");
            let mut line = lines::line(&name, &extra.id, extra.thing);
            lines::leave_out(&mut line, Some(ImportReason::NeverBrought));
            self.tell(line);
        }
    }

    /// The collection, without the scenes shown inside others when those
    /// break a rule: a circle, or too many levels.
    fn whole(
        &mut self,
        name: String,
        mut scenes: Vec<Scene>,
    ) -> Result<SceneCollection, SceneError> {
        let first = SceneCollection::from_parts(name.clone(), self.sources.clone(), scenes.clone());
        if first.is_ok() {
            return first;
        }
        for scene in &mut scenes {
            let before = scene.item_count();
            without_scenes(&mut scene.items);
            if let Some(items) = &mut scene.mobile_items {
                without_scenes(items);
            }
            if scene.item_count() == before {
                continue;
            }
            let line = self.known.values().find_map(|known| match known {
                Known::Scene { id, line } if *id == scene.id => Some(*line),
                _ => None,
            });
            if let Some(line) = line {
                self.lines[line].lose(ImportReason::Nested);
            }
        }
        SceneCollection::from_parts(name, self.sources.clone(), scenes)
    }

    fn scene(&mut self, id: SceneId, line: usize, raw: &RawScene) -> Scene {
        let canvas = raw.stage();
        let mut left = MAX_ITEMS_PER_SCENE;
        let items = self.items(&raw.items, Fit::new(raw.canvas, canvas.stage()), &mut left);
        if left == 0 {
            self.lines[line].lose(ImportReason::TooMany);
        }
        let mut scene = Scene::new(id, self.lines[line].name.clone());
        match canvas {
            StudioCanvas::Pc => scene.items = items,
            // The program had it on a vertical canvas of its own: it has
            // nothing to show on the other one.
            StudioCanvas::Mobile => scene.mobile_items = Some(items),
        }
        scene
    }

    fn items(&mut self, raw: &[RawItem], fit: Fit, left: &mut usize) -> Vec<SceneItem> {
        let mut items = Vec::with_capacity(raw.len().min(*left));
        for item in raw {
            if *left == 0 {
                break;
            }
            if let Some(item) = self.item(item, fit, left) {
                items.push(item);
            }
        }
        items
    }

    fn item(&mut self, raw: &RawItem, fit: Fit, left: &mut usize) -> Option<SceneItem> {
        *left -= 1;
        let id = SceneItemId::from_raw(self.id());
        let mut item = match &raw.shows {
            RawContent::Missing(name) => {
                self.missing(name);
                return None;
            }
            RawContent::Group { key, size, items } => {
                let line = self.group(key);
                let members = self.items(items, fit.inside(), left);
                if raw.bounds.is_some() || raw.crop.iter().any(|edge| *edge > 0.0) {
                    self.lines[line].lose(ImportReason::GroupBox);
                }
                self.whole_only(raw, line);
                let mut item = SceneItem::new(id, ItemContent::Group(members));
                item.name = Some(self.lines[line].name.clone());
                item.transform = group_transform(raw, *size, fit);
                item
            }
            RawContent::Key(key) => {
                self.learn(key);
                match self.known.get(key)? {
                    Known::Nothing => return None,
                    Known::Scene { id: scene, line } => {
                        let mut item = SceneItem::new(id, ItemContent::Scene(*scene));
                        // A scene inside another is drawn on a whole stage,
                        // so its size is already ours.
                        item.transform = transform(raw, fit, 1.0, [0.0; 4]);
                        let line = *line;
                        self.whole_only(raw, line);
                        item
                    }
                    Known::Source {
                        id: source,
                        line,
                        filters,
                    } => {
                        let mut item = SceneItem::new(id, ItemContent::Source(*source));
                        item.transform = transform(raw, fit, fit.factor, filters.crop);
                        item.filters.clone_from(&filters.chain);
                        item.disabled_filters = filters.disabled;
                        item.scale_filter = scale_filter(&raw.scale_filter);
                        let (blend, exact) = blend(&raw.blend);
                        item.blend = blend;
                        let line = &mut self.lines[*line];
                        if !exact || raw.blend_method {
                            line.lose(ImportReason::Blend);
                        }
                        if raw.scale_filter == "lanczos" {
                            line.lose(ImportReason::Scaling);
                        }
                        of_any_item(raw, line);
                        item
                    }
                }
            }
        };
        item.visible = raw.visible;
        item.locked = raw.locked;
        Some(item)
    }

    /// What an item that shows a group or a scene cannot keep: only a source
    /// has a blend mode and a way to be scaled.
    fn whole_only(&mut self, raw: &RawItem, line: usize) {
        let line = &mut self.lines[line];
        if !matches!(raw.blend.as_str(), "" | "normal") || raw.blend_method {
            line.lose(ImportReason::Blend);
        }
        if !matches!(raw.scale_filter.as_str(), "" | "disable") {
            line.lose(ImportReason::Scaling);
        }
        of_any_item(raw, line);
    }

    /// The place in the report of the group of `key`, told the first time.
    fn group(&mut self, key: &str) -> usize {
        if let Some(line) = self.groups.get(key) {
            return *line;
        }
        let (name, filters) = self
            .raw_groups
            .remove(key)
            .map_or_default(|group| (group.name, group.filters));
        let name = clean_name(&name, "Group");
        let at = self.tell(lines::line(&name, GROUP_KIND, ImportedThing::Group));
        let filters = lines::left_out(&filters, &name, ImportReason::NotOnSource);
        self.lines.extend(filters);
        self.groups.insert(key.to_owned(), at);
        at
    }

    /// Tell, once, that an item shows `name` and the file does not hold it.
    fn missing(&mut self, name: &str) {
        let mut line = lines::line(&clean_name(name, "Source"), "", ImportedThing::Source);
        lines::leave_out(&mut line, Some(ImportReason::Missing));
        if !self.lines.contains(&line) {
            self.tell(line);
        }
    }

    /// Make the source of `key` the first time an item shows it.
    fn learn(&mut self, key: &str) {
        if self.known.contains_key(key) {
            return;
        }
        let Some(raw) = self.raw_sources.remove(key) else {
            // The key is no name to show.
            self.missing("");
            self.known.insert(key.to_owned(), Known::Nothing);
            return;
        };
        let name = clean_name(&raw.name, "Source");
        let mut line = lines::of_source(&raw, &name);
        let here = table::row(&raw.id).map_or(table::Here::Nothing, |row| row.here);
        let mapped = kinds::map(here, &raw.settings, self.devices);
        let Some(kind) = mapped.kind else {
            self.tell(line);
            let filters = lines::left_out(&raw.filters, &name, ImportReason::OwnerLeftOut);
            self.lines.extend(filters);
            self.known.insert(key.to_owned(), Known::Nothing);
            return;
        };
        if matches!(kind, SourceKind::Text { .. }) {
            line.lose(ImportReason::Font);
        }
        if let Some(loss) = mapped.loss {
            line.lose(loss);
        }
        if let Some(setting) = mapped.setting {
            lines::lose_setting(&mut line, setting);
        }
        let id = SourceId::from_raw(self.id());
        let mut source = Source::new(id, name.clone(), kind);
        if !is_valid(&source) {
            source.kind = source.kind.tag().default_kind();
            line.lose(ImportReason::Content);
        }
        self.sources.push(source);
        let line = self.tell(line);
        let (filters, told) = filters::map(&raw.filters, &name);
        self.lines.extend(told);
        self.known
            .insert(key.to_owned(), Known::Source { id, line, filters });
    }
}

/// What no item keeps, whatever it shows.
fn of_any_item(raw: &RawItem, line: &mut ImportLine) {
    // "Never larger than the source" has no equal.
    let grows = raw.bounds.as_ref().is_some_and(|bounds| bounds.kind > 5);
    if grows && line.thing != ImportedThing::Group {
        line.lose(ImportReason::Bounds);
    }
    if raw.animated {
        line.lose(ImportReason::ItemTransition);
    }
}

impl RawScene {
    /// The canvas of ours its own becomes.
    fn stage(&self) -> StudioCanvas {
        let (width, height) = self.canvas;
        if height > width {
            StudioCanvas::Mobile
        } else {
            StudioCanvas::Pc
        }
    }
}

/// Whether a collection takes this source.
fn is_valid(source: &Source) -> bool {
    SceneCollection::from_parts("One".to_owned(), vec![source.clone()], Vec::new()).is_ok()
}

/// A name the rules accept: no control character, no space around it, 100
/// characters at most.
fn clean_name(raw: &str, otherwise: &str) -> String {
    let name: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let name: String = name.trim().chars().take(MAX_NAME_CHARS).collect();
    match name.trim_end() {
        "" => otherwise.to_owned(),
        name => name.to_owned(),
    }
}

/// `name`, or with the first number that makes it one no other scene has.
fn free_name(name: &str, taken: &[String]) -> String {
    let free = |name: &str| !taken.contains(&name.to_lowercase());
    if free(name) {
        return name.to_owned();
    }
    // One more number than there are names: one of them is free.
    (2..=taken.len() + 2)
        .map(|number| {
            let end = format!(" {number}");
            let room = MAX_NAME_CHARS - end.chars().count();
            let start: String = name.chars().take(room).collect();
            format!("{}{end}", start.trim_end())
        })
        .find(|name| free(name))
        .unwrap_or_else(|| name.to_owned())
}

/// `value` as the scene keeps it, within `limit`; `otherwise` when it is no
/// number.
#[allow(clippy::cast_possible_truncation)] // clamped far below what f32 holds
fn within(value: f64, limit: f32, otherwise: f32) -> f32 {
    if value.is_finite() {
        value.clamp(-f64::from(limit), f64::from(limit)) as f32
    } else {
        otherwise
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped to 0..=MAX_EDGE
fn edge(value: f64) -> u32 {
    if value.is_finite() {
        value.round().clamp(0.0, f64::from(MAX_EDGE)) as u32
    } else {
        0
    }
}

fn placed((x, y): (f64, f64), fit: Fit) -> Vec2 {
    Vec2::new(
        within(x * fit.factor + fit.offset.0, MAX_POSITION, 0.0),
        within(y * fit.factor + fit.offset.1, MAX_POSITION, 0.0),
    )
}

/// The transform of an item whose own scale is multiplied by `enlarge`,
/// cropped by `more` on top of its own crop.
fn transform(raw: &RawItem, fit: Fit, enlarge: f64, more: [f64; 4]) -> Transform {
    let crop = |index: usize| edge(raw.crop[index].max(0.0) + more[index].max(0.0));
    Transform {
        position: placed(raw.position, fit),
        alignment: alignment(raw.align),
        scale: Vec2::new(
            within(raw.scale.0 * enlarge, MAX_SCALE, 1.0),
            within(raw.scale.1 * enlarge, MAX_SCALE, 1.0),
        ),
        rotation_deg: within(raw.rotation % 360.0, 360.0, 0.0),
        crop: Crop {
            left: crop(0),
            top: crop(1),
            right: crop(2),
            bottom: crop(3),
        },
        bounds: raw.bounds.as_ref().and_then(|raw| bounds(raw, fit.factor)),
    }
}

fn bounds(raw: &RawBounds, factor: f64) -> Option<Bounds> {
    let fit = match raw.kind {
        1 => BoundsFit::Stretch,
        3 => BoundsFit::Cover,
        4 => BoundsFit::Width,
        5 => BoundsFit::Height,
        2 | 6 => BoundsFit::Contain,
        _ => return None,
    };
    let side = |value: f64| {
        let value = value * factor;
        #[allow(clippy::cast_possible_truncation)] // clamped to 1..=MAX_EDGE
        (value.is_finite() && value > 0.0).then(|| value.clamp(1.0, f64::from(MAX_EDGE)) as f32)
    };
    Some(Bounds {
        size: Vec2::new(side(raw.size.0)?, side(raw.size.1)?),
        fit,
        align: alignment(raw.align),
    })
}

/// A group is placed by its own origin here, whatever corner the program
/// placed it by.
fn group_transform(raw: &RawItem, size: (f64, f64), fit: Fit) -> Transform {
    let (across, down) = alignment(raw.align).fractions();
    let from_origin = (-across * size.0 * raw.scale.0, -down * size.1 * raw.scale.1);
    let (sin, cos) = raw.rotation.to_radians().sin_cos();
    let origin = (
        raw.position.0 + from_origin.0 * cos - from_origin.1 * sin,
        raw.position.1 + from_origin.0 * sin + from_origin.1 * cos,
    );
    Transform {
        position: placed(origin, fit),
        scale: Vec2::new(
            within(raw.scale.0, MAX_SCALE, 1.0),
            within(raw.scale.1, MAX_SCALE, 1.0),
        ),
        rotation_deg: within(raw.rotation % 360.0, 360.0, 0.0),
        ..Transform::IDENTITY
    }
}

const fn alignment(bits: u64) -> Alignment {
    match (bits & 0b0011, bits & 0b1100) {
        (1, 4) => Alignment::TopLeft,
        (2, 4) => Alignment::TopRight,
        (_, 4) => Alignment::Top,
        (1, 8) => Alignment::BottomLeft,
        (2, 8) => Alignment::BottomRight,
        (_, 8) => Alignment::Bottom,
        (1, _) => Alignment::Left,
        (2, _) => Alignment::Right,
        _ => Alignment::Center,
    }
}

/// The blend mode, and whether it is the same one.
fn blend(name: &str) -> (BlendMode, bool) {
    match name {
        "" | "normal" => (BlendMode::Normal, true),
        "additive" => (BlendMode::Additive, true),
        "multiply" => (BlendMode::Multiply, true),
        "screen" => (BlendMode::Screen, true),
        _ => (BlendMode::Normal, false),
    }
}

fn scale_filter(name: &str) -> ScaleFilter {
    match name {
        "point" => ScaleFilter::Nearest,
        "bilinear" => ScaleFilter::Bilinear,
        "bicubic" | "lanczos" => ScaleFilter::Bicubic,
        "area" => ScaleFilter::Area,
        _ => ScaleFilter::Automatic,
    }
}

// ----------------------------------------------------------------------
// Reading values
// ----------------------------------------------------------------------

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn flag(value: &Value, key: &str, otherwise: bool) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(otherwise)
}

fn number(value: &Value, key: &str, otherwise: f64) -> f64 {
    value.get(key).and_then(Value::as_f64).unwrap_or(otherwise)
}

/// A pair `{ "x", "y" }`.
fn pair(value: &Value, key: &str, otherwise: f64) -> (f64, f64) {
    value.get(key).map_or((otherwise, otherwise), |pair| {
        (number(pair, "x", otherwise), number(pair, "y", otherwise))
    })
}

/// A canvas a scene can have, or 1920 × 1080.
fn canvas((width, height): (f64, f64)) -> (f64, f64) {
    let side = 1.0..=f64::from(MAX_EDGE);
    if side.contains(&width) && side.contains(&height) {
        (width, height)
    } else {
        (1920.0, 1080.0)
    }
}

fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}
