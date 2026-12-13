//! On-disk format of the scene collection, version 1 (ADR-0026).
//!
//! ```json
//! {
//!   "format": "openrecord.scenes",
//!   "version": 1,
//!   "next_id": 6,
//!   "active_scene": 1,
//!   "collection": {
//!     "name": "Untitled",
//!     "sources": [
//!       { "id": 2, "name": "Screen",
//!         "kind": { "type": "display", "target": null, "cursor": true } },
//!       { "id": 3, "name": "Color",
//!         "kind": { "type": "color", "rgba": "#7c3aedff", "width": 1920, "height": 1080 } }
//!     ],
//!     "scenes": [
//!       { "id": 1, "name": "Main", "items": [
//!         { "id": 4, "name": null, "visible": true, "locked": false,
//!           "transform": {
//!             "position": { "x": 0.0, "y": 0.0 }, "alignment": "top_left",
//!             "scale": { "x": 1.0, "y": 1.0 }, "rotation_deg": 0.0,
//!             "crop": { "left": 0, "top": 0, "right": 0, "bottom": 0 },
//!             "bounds": null },
//!           "content": { "type": "source", "source": 3 } },
//!         { "id": 5, "name": "Top", "visible": true, "locked": false,
//!           "transform": { "…": "…" },
//!           "content": { "type": "group", "items": [] } }
//!       ] }
//!     ]
//!   }
//! }
//! ```
//!
//! - Source kinds are `display`, `window` (`target`, `cursor`),
//!   `video_device` (`device`), `image` (`file`), `color` (`rgba`, `width`,
//!   `height`) and `text` (`text`, `size_px`, `rgba`). A capture target is
//!   `{ "key", "label" }`; colours are `"#rrggbbaa"`.
//! - Item contents are `source` (`source`), `scene` (`scene`) and `group`
//!   (`items`, back to front, like a scene's `items`).
//! - Alignments are `top_left`, `top`, `top_right`, `left`, `center`,
//!   `right`, `bottom_left`, `bottom`, `bottom_right`. Bounds are `{
//!   "width", "height", "fit", "align" }`, with `fit` one of `stretch`,
//!   `contain`, `cover`, `width`, `height`.
//! - Floats are written as `f32` in their shortest exact form, so a value
//!   reads back bit for bit (`-0.0` included).
//!
//! Decoding builds the collection through
//! [`SceneCollection::from_parts`], which checks every invariant: a file
//! that breaks one is not valid. A dangling `active_scene` or a low
//! `next_id` is accepted here and repaired by the service
//! ([`SceneDocument::repaired`]).
//!
//! Unknown fields are ignored when reading and lost when the file is
//! written again, so any change that adds a field raises `version`. Older
//! versions are brought up to date by [`MIGRATIONS`], one step per
//! version, over the JSON value; version 1 has none. These types are
//! private so that the domain stays free of serde.

use openrecord_application::ports::scenes::SceneDocument;
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::{
    Alignment, Bounds, BoundsFit, Crop, ItemContent, Scene, SceneCollection, SceneError, SceneItem,
    Transform, Vec2,
};
use openrecord_domain::source::{CaptureTarget, Source, SourceKind};
use serde::{Deserialize, Serialize};

/// Value of the `format` field.
pub(super) const FORMAT: &str = "openrecord.scenes";

/// The version this build reads and writes.
pub(super) const VERSION: u64 = 1;

/// Largest file read or written, in bytes (16 MiB). A collection at the
/// domain limits can encode larger than this: such a collection is not
/// written, so that this build never writes a file it would refuse to
/// read.
pub(super) const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// One migration step: rewrites a file of version `from` into version
/// `from + 1`. The step changes the fields it needs; `version` is set by
/// the caller.
#[derive(Clone, Copy)]
pub(super) struct Migration {
    /// The version this step reads.
    pub(super) from: u64,
    /// Rewrite the file; `Err` when it cannot be migrated.
    pub(super) apply: fn(&mut serde_json::Value) -> Result<(), ()>,
}

/// Every migration step, oldest first. Empty in version 1: a version 0
/// file is not valid.
pub(super) const MIGRATIONS: &[Migration] = &[];

/// A valid file.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Decoded {
    /// The document, not yet repaired.
    pub(super) document: SceneDocument,
    /// The version the file was written in, when it was older than
    /// [`VERSION`] and was migrated.
    pub(super) migrated_from: Option<u64>,
}

/// Why a file could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum DecodeError {
    /// Larger than [`MAX_FILE_BYTES`].
    TooLarge,
    /// Not JSON, or not marked as an Open Record scene collection.
    NotSceneFile,
    /// Written by a newer build, in this format version.
    Newer(u64),
    /// A scene collection this build cannot use: a field is missing or
    /// malformed, the version is older than every migration, or the
    /// collection breaks an invariant (then given, without user content).
    Invalid(Option<SceneError>),
}

/// Why a collection could not be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EncodeError {
    /// The file would be larger than [`MAX_FILE_BYTES`].
    TooLarge,
    /// The serialiser failed.
    Failed,
}

/// The fields read first, to decide how to read the rest.
#[derive(Deserialize)]
struct Envelope {
    format: String,
    version: u64,
}

#[derive(Serialize, Deserialize)]
struct FileV1 {
    format: String,
    version: u64,
    next_id: u64,
    active_scene: Option<u64>,
    collection: CollectionV1,
}

#[derive(Serialize, Deserialize)]
struct CollectionV1 {
    name: String,
    sources: Vec<SourceV1>,
    scenes: Vec<SceneV1>,
}

#[derive(Serialize, Deserialize)]
struct SourceV1 {
    id: u64,
    name: String,
    kind: KindV1,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum KindV1 {
    Display {
        target: Option<TargetV1>,
        cursor: bool,
    },
    Window {
        target: Option<TargetV1>,
        cursor: bool,
    },
    VideoDevice {
        device: Option<TargetV1>,
    },
    Image {
        file: Option<String>,
    },
    Color {
        rgba: String,
        width: u32,
        height: u32,
    },
    Text {
        text: String,
        size_px: u32,
        rgba: String,
    },
}

#[derive(Serialize, Deserialize)]
struct TargetV1 {
    key: String,
    label: String,
}

#[derive(Serialize, Deserialize)]
struct SceneV1 {
    id: u64,
    name: String,
    items: Vec<ItemV1>,
}

#[derive(Serialize, Deserialize)]
struct ItemV1 {
    id: u64,
    name: Option<String>,
    visible: bool,
    locked: bool,
    transform: TransformV1,
    content: ContentV1,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ContentV1 {
    Source { source: u64 },
    Scene { scene: u64 },
    Group { items: Vec<ItemV1> },
}

#[derive(Serialize, Deserialize)]
struct TransformV1 {
    position: Vec2V1,
    alignment: AlignmentV1,
    scale: Vec2V1,
    rotation_deg: f32,
    crop: CropV1,
    bounds: Option<BoundsV1>,
}

#[derive(Serialize, Deserialize)]
struct Vec2V1 {
    x: f32,
    y: f32,
}

#[derive(Serialize, Deserialize)]
struct CropV1 {
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
}

#[derive(Serialize, Deserialize)]
struct BoundsV1 {
    width: f32,
    height: f32,
    fit: FitV1,
    align: AlignmentV1,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AlignmentV1 {
    TopLeft,
    Top,
    TopRight,
    Left,
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum FitV1 {
    Stretch,
    Contain,
    Cover,
    Width,
    Height,
}

/// Parse a scene file with the migrations of this build.
pub(super) fn decode(bytes: &[u8]) -> Result<Decoded, DecodeError> {
    decode_with(bytes, MIGRATIONS)
}

/// Parse a scene file, bringing an older version up to date with
/// `migrations`. Tests pass their own table; [`decode`] passes
/// [`MIGRATIONS`].
pub(super) fn decode_with(bytes: &[u8], migrations: &[Migration]) -> Result<Decoded, DecodeError> {
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(DecodeError::TooLarge);
    }
    // serde_json's messages quote what they could not parse, so they are
    // never passed on.
    let envelope: Envelope =
        serde_json::from_slice(bytes).map_err(|_| DecodeError::NotSceneFile)?;
    if envelope.format != FORMAT {
        return Err(DecodeError::NotSceneFile);
    }
    let (file, migrated_from) = match envelope.version {
        VERSION => (parse::<FileV1>(bytes)?, None),
        newer if newer > VERSION => return Err(DecodeError::Newer(newer)),
        older => (migrate(bytes, older, migrations)?, Some(older)),
    };
    Ok(Decoded {
        document: file.into_document()?,
        migrated_from,
    })
}

fn parse<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, DecodeError> {
    serde_json::from_slice(bytes).map_err(|_| DecodeError::Invalid(None))
}

/// Bring a file of version `from` up to [`VERSION`], one step at a time.
fn migrate(bytes: &[u8], from: u64, migrations: &[Migration]) -> Result<FileV1, DecodeError> {
    let mut value: serde_json::Value = parse(bytes)?;
    for version in from..VERSION {
        let step = migrations
            .iter()
            .find(|step| step.from == version)
            .ok_or(DecodeError::Invalid(None))?;
        (step.apply)(&mut value).map_err(|()| DecodeError::Invalid(None))?;
        let object = value.as_object_mut().ok_or(DecodeError::Invalid(None))?;
        object.insert("version".into(), (version + 1).into());
    }
    serde_json::from_value(value).map_err(|_| DecodeError::Invalid(None))
}

/// Serialise a document: pretty-printed, with a final newline, at most
/// [`MAX_FILE_BYTES`].
pub(super) fn encode(document: &SceneDocument) -> Result<Vec<u8>, EncodeError> {
    let mut bytes = serde_json::to_vec_pretty(&FileV1::from_document(document))
        .map_err(|_| EncodeError::Failed)?;
    bytes.push(b'\n');
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(EncodeError::TooLarge);
    }
    Ok(bytes)
}

// --------------------------------------------------------------------
// Domain to file
// --------------------------------------------------------------------

impl FileV1 {
    fn from_document(document: &SceneDocument) -> Self {
        let collection = &document.collection;
        Self {
            format: FORMAT.to_owned(),
            version: VERSION,
            next_id: document.next_id,
            active_scene: document.active.map(SceneId::get),
            collection: CollectionV1 {
                name: collection.name().to_owned(),
                sources: collection.sources().iter().map(SourceV1::from).collect(),
                scenes: collection
                    .scenes()
                    .iter()
                    .map(|scene| SceneV1::from(scene.as_ref()))
                    .collect(),
            },
        }
    }
}

impl From<&Source> for SourceV1 {
    fn from(source: &Source) -> Self {
        Self {
            id: source.id.get(),
            name: source.name.clone(),
            kind: KindV1::from(&source.kind),
        }
    }
}

impl From<&CaptureTarget> for TargetV1 {
    fn from(target: &CaptureTarget) -> Self {
        Self {
            key: target.key.clone(),
            label: target.label.clone(),
        }
    }
}

impl From<&SourceKind> for KindV1 {
    fn from(kind: &SourceKind) -> Self {
        match kind {
            SourceKind::Display { target, cursor } => Self::Display {
                target: target.as_ref().map(TargetV1::from),
                cursor: *cursor,
            },
            SourceKind::Window { target, cursor } => Self::Window {
                target: target.as_ref().map(TargetV1::from),
                cursor: *cursor,
            },
            SourceKind::VideoDevice { device } => Self::VideoDevice {
                device: device.as_ref().map(TargetV1::from),
            },
            SourceKind::Image { file } => Self::Image { file: file.clone() },
            SourceKind::Color { rgba, size } => Self::Color {
                rgba: format_rgba(*rgba),
                width: size.width,
                height: size.height,
            },
            SourceKind::Text {
                text,
                size_px,
                rgba,
            } => Self::Text {
                text: text.clone(),
                size_px: *size_px,
                rgba: format_rgba(*rgba),
            },
        }
    }
}

impl From<&Scene> for SceneV1 {
    fn from(scene: &Scene) -> Self {
        Self {
            id: scene.id.get(),
            name: scene.name.clone(),
            items: scene.items.iter().map(ItemV1::from).collect(),
        }
    }
}

impl From<&SceneItem> for ItemV1 {
    fn from(item: &SceneItem) -> Self {
        Self {
            id: item.id.get(),
            name: item.name.clone(),
            visible: item.visible,
            locked: item.locked,
            transform: TransformV1::from(&item.transform),
            content: match &item.content {
                ItemContent::Source(id) => ContentV1::Source { source: id.get() },
                ItemContent::Scene(id) => ContentV1::Scene { scene: id.get() },
                ItemContent::Group(items) => ContentV1::Group {
                    items: items.iter().map(Self::from).collect(),
                },
            },
        }
    }
}

impl From<&Transform> for TransformV1 {
    fn from(transform: &Transform) -> Self {
        Self {
            position: Vec2V1::from(transform.position),
            alignment: AlignmentV1::from(transform.alignment),
            scale: Vec2V1::from(transform.scale),
            rotation_deg: transform.rotation_deg,
            crop: CropV1 {
                left: transform.crop.left,
                top: transform.crop.top,
                right: transform.crop.right,
                bottom: transform.crop.bottom,
            },
            bounds: transform.bounds.map(|bounds| BoundsV1 {
                width: bounds.size.x,
                height: bounds.size.y,
                fit: FitV1::from(bounds.fit),
                align: AlignmentV1::from(bounds.align),
            }),
        }
    }
}

impl From<Vec2> for Vec2V1 {
    fn from(value: Vec2) -> Self {
        Self {
            x: value.x,
            y: value.y,
        }
    }
}

impl From<Alignment> for AlignmentV1 {
    fn from(alignment: Alignment) -> Self {
        match alignment {
            Alignment::TopLeft => Self::TopLeft,
            Alignment::Top => Self::Top,
            Alignment::TopRight => Self::TopRight,
            Alignment::Left => Self::Left,
            Alignment::Center => Self::Center,
            Alignment::Right => Self::Right,
            Alignment::BottomLeft => Self::BottomLeft,
            Alignment::Bottom => Self::Bottom,
            Alignment::BottomRight => Self::BottomRight,
        }
    }
}

impl From<BoundsFit> for FitV1 {
    fn from(fit: BoundsFit) -> Self {
        match fit {
            BoundsFit::Stretch => Self::Stretch,
            BoundsFit::Contain => Self::Contain,
            BoundsFit::Cover => Self::Cover,
            BoundsFit::Width => Self::Width,
            BoundsFit::Height => Self::Height,
        }
    }
}

/// `0xRRGGBBAA` as `#rrggbbaa`.
fn format_rgba(rgba: u32) -> String {
    format!("#{rgba:08x}")
}

// --------------------------------------------------------------------
// File to domain
// --------------------------------------------------------------------

impl FileV1 {
    fn into_document(self) -> Result<SceneDocument, DecodeError> {
        if self.format != FORMAT || self.version != VERSION {
            return Err(DecodeError::Invalid(None));
        }
        let CollectionV1 {
            name,
            sources,
            scenes,
        } = self.collection;
        let sources = sources
            .into_iter()
            .map(SourceV1::into_source)
            .collect::<Result<Vec<_>, _>>()?;
        let scenes = scenes
            .into_iter()
            .map(|scene| Scene {
                id: SceneId::from_raw(scene.id),
                name: scene.name,
                items: scene.items.into_iter().map(ItemV1::into_item).collect(),
            })
            .collect();
        let collection = SceneCollection::from_parts(name, sources, scenes)
            .map_err(|error| DecodeError::Invalid(Some(error)))?;
        Ok(SceneDocument {
            collection,
            active: self.active_scene.map(SceneId::from_raw),
            next_id: self.next_id,
        })
    }
}

impl SourceV1 {
    fn into_source(self) -> Result<Source, DecodeError> {
        let kind = match self.kind {
            KindV1::Display { target, cursor } => SourceKind::Display {
                target: target.map(TargetV1::into_target),
                cursor,
            },
            KindV1::Window { target, cursor } => SourceKind::Window {
                target: target.map(TargetV1::into_target),
                cursor,
            },
            KindV1::VideoDevice { device } => SourceKind::VideoDevice {
                device: device.map(TargetV1::into_target),
            },
            KindV1::Image { file } => SourceKind::Image { file },
            KindV1::Color {
                rgba,
                width,
                height,
            } => SourceKind::Color {
                rgba: parse_rgba(&rgba)?,
                size: Size::new(width, height),
            },
            KindV1::Text {
                text,
                size_px,
                rgba,
            } => SourceKind::Text {
                text,
                size_px,
                rgba: parse_rgba(&rgba)?,
            },
        };
        Ok(Source::new(SourceId::from_raw(self.id), self.name, kind))
    }
}

impl TargetV1 {
    fn into_target(self) -> CaptureTarget {
        CaptureTarget {
            key: self.key,
            label: self.label,
        }
    }
}

impl ItemV1 {
    fn into_item(self) -> SceneItem {
        SceneItem {
            id: SceneItemId::from_raw(self.id),
            name: self.name,
            content: match self.content {
                ContentV1::Source { source } => ItemContent::Source(SourceId::from_raw(source)),
                ContentV1::Scene { scene } => ItemContent::Scene(SceneId::from_raw(scene)),
                ContentV1::Group { items } => {
                    ItemContent::Group(items.into_iter().map(Self::into_item).collect())
                }
            },
            transform: self.transform.into_transform(),
            visible: self.visible,
            locked: self.locked,
        }
    }
}

impl TransformV1 {
    fn into_transform(self) -> Transform {
        Transform {
            position: Vec2::new(self.position.x, self.position.y),
            alignment: self.alignment.into_alignment(),
            scale: Vec2::new(self.scale.x, self.scale.y),
            rotation_deg: self.rotation_deg,
            crop: Crop {
                left: self.crop.left,
                top: self.crop.top,
                right: self.crop.right,
                bottom: self.crop.bottom,
            },
            bounds: self.bounds.map(|bounds| Bounds {
                size: Vec2::new(bounds.width, bounds.height),
                fit: bounds.fit.into_fit(),
                align: bounds.align.into_alignment(),
            }),
        }
    }
}

impl AlignmentV1 {
    const fn into_alignment(self) -> Alignment {
        match self {
            Self::TopLeft => Alignment::TopLeft,
            Self::Top => Alignment::Top,
            Self::TopRight => Alignment::TopRight,
            Self::Left => Alignment::Left,
            Self::Center => Alignment::Center,
            Self::Right => Alignment::Right,
            Self::BottomLeft => Alignment::BottomLeft,
            Self::Bottom => Alignment::Bottom,
            Self::BottomRight => Alignment::BottomRight,
        }
    }
}

impl FitV1 {
    const fn into_fit(self) -> BoundsFit {
        match self {
            Self::Stretch => BoundsFit::Stretch,
            Self::Contain => BoundsFit::Contain,
            Self::Cover => BoundsFit::Cover,
            Self::Width => BoundsFit::Width,
            Self::Height => BoundsFit::Height,
        }
    }
}

/// `#rrggbbaa` (either case) as `0xRRGGBBAA`.
fn parse_rgba(text: &str) -> Result<u32, DecodeError> {
    text.strip_prefix('#')
        .filter(|hex| hex.len() == 8 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
        .ok_or(DecodeError::Invalid(None))
}

#[cfg(test)]
mod tests;
