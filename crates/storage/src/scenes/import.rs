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

mod filters;
mod kinds;
mod obs;
mod streamlabs;
#[cfg(test)]
mod tests;

use std::collections::HashMap;

use openrecord_application::ports::scene_import::{
    ImportLoss, ImportNote, OtherProgram, OtherProgramDevices, SceneImport,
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
use openrecord_domain::source::Source;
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
}

struct RawFilter {
    id: String,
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
}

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
    scale_filter: String,
}

enum RawContent {
    /// The source or the scene of this key.
    Key(String),
    /// A group, with its size when the program says it.
    Group {
        name: String,
        size: (f64, f64),
        items: Vec<RawItem>,
    },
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

/// What a key names.
enum Known {
    Source {
        id: SourceId,
        name: String,
        filters: Filters,
    },
    Scene(SceneId),
    /// Left out, and noted.
    Nothing,
}

struct Converter<'a> {
    devices: &'a dyn OtherProgramDevices,
    raw_sources: HashMap<String, RawSource>,
    known: HashMap<String, Known>,
    sources: Vec<Source>,
    notes: Vec<ImportNote>,
    next_id: u64,
}

fn convert(
    raw: RawCollection,
    devices: &dyn OtherProgramDevices,
) -> Result<SceneImport, SceneError> {
    let mut converter = Converter {
        devices,
        raw_sources: raw
            .sources
            .into_iter()
            .map(|source| (source.key.clone(), source))
            .collect(),
        known: HashMap::new(),
        sources: Vec::new(),
        notes: Vec::new(),
        next_id: 1,
    };
    let mut raw_scenes = raw.scenes;
    raw_scenes.truncate(MAX_SCENES);
    for scene in &raw_scenes {
        let id = SceneId::from_raw(converter.id());
        converter.known.insert(scene.key.clone(), Known::Scene(id));
    }
    let mut taken: Vec<String> = Vec::new();
    let mut scenes: Vec<Scene> = Vec::new();
    for raw_scene in &raw_scenes {
        let Some(Known::Scene(id)) = converter.known.get(&raw_scene.key) else {
            continue;
        };
        let id = *id;
        // A key given twice in a broken file names one scene.
        if scenes.iter().any(|scene| scene.id == id) {
            continue;
        }
        let name = free_name(&clean_name(&raw_scene.name, "Scene"), &taken);
        taken.push(name.to_lowercase());
        scenes.push(converter.scene(id, name, raw_scene));
    }
    let active = raw.current.and_then(|key| match converter.known.get(&key) {
        Some(Known::Scene(id)) => Some(*id),
        _ => None,
    });
    let name = clean_name(&raw.name, raw.program.name());
    let collection = whole(name, &converter.sources, scenes, &mut converter.notes)?;
    Ok(SceneImport {
        document: SceneDocument {
            collection,
            active,
            next_id: converter.next_id,
        }
        .repaired(),
        program: Some(raw.program),
        notes: converter.notes,
    })
}

/// The collection, without the scenes shown inside others when those break
/// a rule: a circle, or too many levels.
fn whole(
    name: String,
    sources: &[Source],
    mut scenes: Vec<Scene>,
    notes: &mut Vec<ImportNote>,
) -> Result<SceneCollection, SceneError> {
    let first = SceneCollection::from_parts(name.clone(), sources.to_vec(), scenes.clone());
    if first.is_ok() {
        return first;
    }
    for scene in &mut scenes {
        let before = scene.item_count();
        without_scenes(&mut scene.items);
        if let Some(items) = &mut scene.mobile_items {
            without_scenes(items);
        }
        if scene.item_count() != before {
            note(notes, &scene.name, ImportLoss::Look);
        }
    }
    SceneCollection::from_parts(name, sources.to_vec(), scenes)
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

fn note(notes: &mut Vec<ImportNote>, name: &str, loss: ImportLoss) {
    let note = ImportNote {
        name: name.to_owned(),
        loss,
    };
    if !notes.contains(&note) {
        notes.push(note);
    }
}

impl Converter<'_> {
    fn id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn scene(&mut self, id: SceneId, name: String, raw: &RawScene) -> Scene {
        let (width, height) = raw.canvas;
        let canvas = if height > width {
            StudioCanvas::Mobile
        } else {
            StudioCanvas::Pc
        };
        let mut left = MAX_ITEMS_PER_SCENE;
        let items = self.items(&raw.items, Fit::new(raw.canvas, canvas.stage()), &mut left);
        if left == 0 {
            note(&mut self.notes, &name, ImportLoss::Look);
        }
        let mut scene = Scene::new(id, name);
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
            RawContent::Group { name, size, items } => {
                let members = self.items(items, fit.inside(), left);
                let name = clean_name(name, "Group");
                if raw.bounds.is_some() || raw.crop.iter().any(|edge| *edge > 0.0) {
                    note(&mut self.notes, &name, ImportLoss::Look);
                }
                let mut item = SceneItem::new(id, ItemContent::Group(members));
                item.name = Some(name);
                item.transform = group_transform(raw, *size, fit);
                item
            }
            RawContent::Key(key) => {
                self.learn(key);
                match self.known.get(key)? {
                    Known::Nothing => return None,
                    Known::Scene(scene) => {
                        let mut item = SceneItem::new(id, ItemContent::Scene(*scene));
                        // A scene inside another is drawn on a whole stage,
                        // so its size is already ours.
                        item.transform = transform(raw, fit, 1.0, [0.0; 4]);
                        item
                    }
                    Known::Source {
                        id: source,
                        name,
                        filters,
                    } => {
                        let mut item = SceneItem::new(id, ItemContent::Source(*source));
                        item.transform = transform(raw, fit, fit.factor, filters.crop);
                        item.filters.clone_from(&filters.chain);
                        item.disabled_filters = filters.disabled;
                        item.scale_filter = scale_filter(&raw.scale_filter);
                        let (blend, exact) = blend(&raw.blend);
                        item.blend = blend;
                        // "Never larger than the source" has no equal.
                        if !exact || raw.bounds.as_ref().is_some_and(|bounds| bounds.kind > 5) {
                            note(&mut self.notes, name, ImportLoss::Look);
                        }
                        item
                    }
                }
            }
        };
        item.visible = raw.visible;
        item.locked = raw.locked;
        Some(item)
    }

    /// Make the source of `key` the first time an item shows it.
    fn learn(&mut self, key: &str) {
        if self.known.contains_key(key) {
            return;
        }
        let Some(raw) = self.raw_sources.remove(key) else {
            self.known.insert(key.to_owned(), Known::Nothing);
            return;
        };
        let name = clean_name(&raw.name, "Source");
        let mapped = kinds::map(&raw.id, &raw.settings, self.devices);
        if let Some(loss) = mapped.loss {
            note(&mut self.notes, &name, loss);
        }
        let known = match mapped.kind {
            None => Known::Nothing,
            Some(kind) => {
                let id = SourceId::from_raw(self.id());
                let mut source = Source::new(id, name.clone(), kind);
                if !is_valid(&source) {
                    source.kind = source.kind.tag().default_kind();
                    note(&mut self.notes, &name, ImportLoss::Content);
                }
                self.sources.push(source);
                let filters = filters::map(&raw.filters);
                if filters.lost {
                    note(&mut self.notes, &name, ImportLoss::Filters);
                }
                Known::Source { id, name, filters }
            }
        };
        self.known.insert(key.to_owned(), known);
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
