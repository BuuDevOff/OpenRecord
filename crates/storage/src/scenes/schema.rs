//! On-disk format of the scene collection, version 24 (ADR-0026,
//! ADR-0127, ADR-0144, ADR-0139, ADR-0165, ADR-0164, ADR-0196, ADR-0193,
//! ADR-0232, ADR-0239, ADR-0274, ADR-0306, ADR-0293,
//! ADR-0313, ADR-0419, ADR-0458, ADR-0463, ADR-0464).
//!
//! ```json
//! {
//!   "format": "openrecord.scenes",
//!   "version": 24,
//!   "next_id": 6,
//!   "active_scene": 1,
//!   "collection": {
//!     "name": "Untitled",
//!     "sources": [
//!       { "id": 2, "name": "Screen",
//!         "kind": { "type": "display", "target": null, "cursor": true },
//!         "region": { "x": 0, "y": 0, "width": 1280, "height": 720 } },
//!       { "id": 3, "name": "Color",
//!         "kind": { "type": "color", "rgba": "#7c3aedff", "width": 1920, "height": 1080 },
//!         "region": null }
//!     ],
//!     "scenes": [
//!       { "id": 1, "name": "Main", "items": [
//!         { "id": 4, "name": null, "visible": true, "locked": false,
//!           "transform": {
//!             "position": { "x": 0.0, "y": 0.0 }, "alignment": "top_left",
//!             "scale": { "x": 1.0, "y": 1.0 }, "rotation_deg": 0.0,
//!             "crop": { "left": 0, "top": 0, "right": 0, "bottom": 0 },
//!             "bounds": null },
//!           "blend": "multiply", "scale_filter": "automatic",
//!           "blurred_background": false, "opacity": 1.0, "stands_for": null,
//!           "filters": [
//!             { "type": "color_correction", "enabled": true, "brightness": 0.1,
//!               "contrast": 1.0, "saturation": 1.2, "gamma": 1.0, "hue_shift_deg": 0.0,
//!               "opacity": 1.0 },
//!             { "type": "chroma_key", "enabled": false, "key": "#00ff00",
//!               "similarity": 0.4, "smoothness": 0.08, "spill": 0.1 },
//!             { "type": "image_mask", "enabled": true, "file": null, "channel": "luma",
//!               "invert": false }
//!           ],
//!           "content": { "type": "source", "source": 3 } },
//!         { "id": 5, "name": "Top", "visible": true, "locked": false,
//!           "transform": { "…": "…" }, "blend": "normal",
//!           "scale_filter": "bicubic",
//!           "blurred_background": false, "opacity": 1.0,
//!           "stands_for": null, "filters": [],
//!           "content": { "type": "group", "items": [] } }
//!       ], "mobile_items": null }
//!     ]
//!   }
//! }
//! ```
//!
//! - Source kinds are `display`, `window` (`target`, `cursor`),
//!   `video_device` (`device`, `mode` `null` for Automatic or `{ "width",
//!   "height", "fps_num", "fps_den" }`), `image` (`file`), `color` (`rgba`, `width`,
//!   `height`) and `text` (`text`, `size_px`, `rgba`, `align` one of
//!   `left`, `center` and `right`, `outline` `null` or `{ "width_px",
//!   "rgba" }`), and `slideshow` (`slides` either `{ "type": "files",
//!   "files": [paths] }` or `{ "type": "folder", "folder": path }`,
//!   `slide_ms`, `transition` either `{ "type": "cut" }` or `{ "type":
//!   "fade", "ms" }`, `end` one of `loop` and `stop`, `shuffle`), and
//!   `video_file` (`file`, `looping`, `restart_on_activate`, `paused`), and
//!   `chat_widget` (`width`, `height`, `font` one of `sans`, `serif` and
//!   `monospace`, `font_px`, `text_rgba`, `author_colors`,
//!   `background_rgba`, `opacity_percent`, `spacing_px`, `padding_px`,
//!   `badges`, `lifetime_secs` `null` or seconds, `max_messages`,
//!   `platforms` a list of platform identifiers, `links` one of `any`,
//!   `only_links` and `no_links`, `animation` one of `none`, `fade` and
//!   `slide`, `portrait`, its place on a canvas taller than wide, `null` or
//!   one of `top`, `middle` and `bottom`), and `media_playlist` (`files` a list
//!   of paths, `looping`, `order` either `{ "type": "in_order" }` or `{
//!   "type": "shuffled", "seed" }`, `restart_on_activate`, `paused`,
//!   `cue` `{ "position", "serial" }`), and `audio_file` (`file`,
//!   `looping`, `restart_on_activate`), and `plugin` (`plugin`, a target
//!   whose key is the plugin's identifier), and `browser` (`page` `null`,
//!   `{ "type": "address", "address" }` or `{ "type": "file", "file"
//!   }`, `width`, `height`, `fps`, `css`). Since version 17 also
//!   `network` (`address`, or `null`) (ADR-0304). A target is `{ "key", "label"
//!   }`; colours are `"#rrggbbaa"`.
//!   Every source has a `region`: `null`, or for a display source the
//!   part of the display it keeps, `{ "x", "y", "width", "height" }` in
//!   the display's pixels, on even pixels (ADR-0196).
//! - The collection's `layers` are the scenes shown over the others; their
//!   fields are in [`layers`] (ADR-0464).
//! - A scene's `items` are those of the PC canvas. `mobile_items` is `null`
//!   while the Mobile canvas follows them, or its own list, written the
//!   same way; an empty one shows nothing there (ADR-0419).
//! - Item contents are `source` (`source`), `scene` (`scene`) and `group`
//!   (`items`, back to front, like a scene's `items`).
//! - Alignments are `top_left`, `top`, `top_right`, `left`, `center`,
//!   `right`, `bottom_left`, `bottom`, `bottom_right`. Bounds are `{
//!   "width", "height", "fit", "align" }`, with `fit` one of `stretch`,
//!   `contain`, `cover`, `width`, `height`.
//! - Blend modes are `normal`, `additive`, `multiply` and `screen`.
//!   Filters are `color_correction` (`brightness`, `contrast`,
//!   `saturation`, `gamma`, `hue_shift_deg`, `opacity`), `chroma_key` (`key` as
//!   `"#rrggbb"`, `similarity`, `smoothness`, `spill`) and `image_mask`
//!   (`file`, `channel` one of `alpha` and `luma`, `invert`), and since
//!   version 20 `plugin` (`plugin`, its identifier; ADR-0451, and since
//!   version 22 `settings`, texts by key, and `hides`; ADR-0467), each with
//!   `enabled`, `false` for a filter switched off. Every item has both
//!   fields; a group or a nested scene has `normal` and `[]`.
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
//! version, over the JSON value: version 1 had no `blend` and `filters`,
//! and its step gives every item `normal` and `[]`; version 2 filters had
//! no `enabled`, and its step switches every filter on; version 3 text
//! sources had no `align` and `outline`, and its step aligns them left
//! without an outline; version 4 had no slideshow kind, so its step
//! changes nothing, and the new version only keeps an older build from
//! reading a slideshow as a damaged file; version 5 video devices had no
//! `mode`, and its step gives them `null`, Automatic; version 6 sources
//! had no `region`, and its step gives every source `null`, the whole
//! display; version 7 had no video file kind, so its step changes
//! nothing (ADR-0193), nor does version 8's, which had no chat widget
//! kind (ADR-0232), nor version 9's, which had no alert widget kind
//! (ADR-0239), nor version 10's, which had no media playlist and no audio
//! file kinds (ADR-0274); version 11 colour corrections had no `opacity`,
//! and its step gives them 1; version 12 had no plugin kind, so its step
//! changes nothing (ADR-0306);
//! version 13 items had no `scale_filter`, and its step gives them
//! `automatic` (ADR-0293); version 14
//! chat widgets had no `animation` and no `portrait`, and its step gives
//! them `none` and `null` (ADR-0305). Version 15 had no browser
//! kind, so its step changes nothing (ADR-0313), nor does version 16's,
//! which had no network kind (ADR-0304). Version 17 scenes had no
//! `mobile_items`, and its step gives them `null` (ADR-0419); version 18
//! items had no `blurred_background`, and its step gives them `false`
//! (ADR-0446); version 19 plugin sources had no `settings`, and its step
//! gives them none (ADR-0450), and had no `plugin` filter, which changes
//! nothing in a file (ADR-0451); version 20 items had no `opacity` and no
//! `stands_for`, and its step gives them 1 and `null` (ADR-0458); version 21
//! filters of plugins had no `settings`, and its step gives them none
//! (ADR-0467); version 22 items had no `timeline`, and its step gives them
//! `null` ([`timeline`], ADR-0463); version 23 collections had no `layers`,
//! and its step gives them none ([`layers`], ADR-0464). The types
//! keep the suffix of the version that introduced them. They are private so that the domain stays free of
//! serde.

use openrecord_application::ports::scenes::SceneDocument;
use openrecord_domain::alert::AlertKindTag;
use openrecord_domain::canvas::{FrameRate, Size};
use openrecord_domain::chat::LinkFilter;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::platform::PlatformId;
use openrecord_domain::plugin::settings::SettingValues;
use openrecord_domain::plugin::PluginId;
use openrecord_domain::scene::{
    Alignment, BlendMode, Bounds, BoundsFit, ChromaKey, ColorCorrection, Crop, DisabledFilters,
    ImageMask, ItemContent, MaskChannel, PluginFilter, Scene, SceneCollection, SceneError,
    SceneItem, SceneLayer, SourceFilter, Transform, Vec2,
};
use openrecord_domain::source::{
    AlertAnimation, AlertWidget, AudioFile, BrowserPage, BrowserSource, CaptureTarget,
    ChatAnimation, ChatFont, ChatWidget, ChatWidgetFilter, MediaPlaylist, NetworkSource,
    PlaylistCue, PlaylistOrder, PortraitPlace, SlideTransition, Slides, Slideshow, SlideshowEnd,
    Source, SourceKind, SourceRegion, TextAlign, TextOutline, VideoFile, VideoModeChoice,
};
use serde::{Deserialize, Serialize};

pub(super) use self::background::V18_TO_V19;
pub(super) use self::filter_settings::V21_TO_V22;
pub(super) use self::instances::V20_TO_V21;
use self::layers::SceneLayerFile;
pub(super) use self::layers::TO_LAYERS;
pub(super) use self::mobile_items::V17_TO_V18;
pub(super) use self::plugin_settings::V19_TO_V20;
use self::scale_filter::ScaleFilterV14;
pub(super) use self::scale_filter::V13_TO_V14;
use self::timeline::StoredTimeline;
pub(super) use self::timeline::TO_TIMELINES;

mod background;
mod filter_settings;
mod instances;
mod layers;
mod mobile_items;
mod plugin_settings;
mod scale_filter;
mod timeline;

/// Value of the `format` field.
pub(super) const FORMAT: &str = "openrecord.scenes";

/// The version this build reads and writes.
pub(super) const VERSION: u64 = 24;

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

/// Every migration step, oldest first. There is none from version 0: a
/// version 0 file is not valid.
pub(super) const MIGRATIONS: &[Migration] = &[
    V1_TO_V2,
    V2_TO_V3,
    V3_TO_V4,
    V4_TO_V5,
    V5_TO_V6,
    V6_TO_V7,
    V7_TO_V8,
    V8_TO_V9,
    V9_TO_V10,
    V10_TO_V11,
    V11_TO_V12,
    V12_TO_V13,
    V13_TO_V14,
    V14_TO_V15,
    V15_TO_V16,
    V16_TO_V17,
    V17_TO_V18,
    V18_TO_V19,
    V19_TO_V20,
    V20_TO_V21,
    V21_TO_V22,
    TO_TIMELINES,
    TO_LAYERS,
];

/// Version 1 to 2: every item, group members included, gets the blend
/// mode `normal` and no filter (ADR-0127).
pub(super) const V1_TO_V2: Migration = Migration {
    from: 1,
    apply: v1_to_v2,
};

fn v1_to_v2(value: &mut serde_json::Value) -> Result<(), ()> {
    // serde_json parses at most 128 levels, which bounds this recursion.
    fn items(list: &mut serde_json::Value) -> Result<(), ()> {
        for item in list.as_array_mut().ok_or(())? {
            let object = item.as_object_mut().ok_or(())?;
            object.insert("blend".into(), "normal".into());
            object.insert("filters".into(), serde_json::Value::Array(Vec::new()));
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

/// Version 2 to 3: every filter of every item, group members included,
/// is switched on (ADR-0144).
pub(super) const V2_TO_V3: Migration = Migration {
    from: 2,
    apply: v2_to_v3,
};

fn v2_to_v3(value: &mut serde_json::Value) -> Result<(), ()> {
    each_filter(value, |filter| {
        filter.insert("enabled".into(), true.into());
    })
}

/// Call `change` on every filter of every item, group members included.
fn each_filter(
    value: &mut serde_json::Value,
    change: fn(&mut serde_json::Map<String, serde_json::Value>),
) -> Result<(), ()> {
    // serde_json parses at most 128 levels, which bounds this recursion.
    fn items(
        list: &mut serde_json::Value,
        change: fn(&mut serde_json::Map<String, serde_json::Value>),
    ) -> Result<(), ()> {
        for item in list.as_array_mut().ok_or(())? {
            let object = item.as_object_mut().ok_or(())?;
            let filters = object
                .get_mut("filters")
                .and_then(serde_json::Value::as_array_mut)
                .ok_or(())?;
            for filter in filters {
                change(filter.as_object_mut().ok_or(())?);
            }
            if let Some(members) = object
                .get_mut("content")
                .and_then(|content| content.get_mut("items"))
            {
                items(members, change)?;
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
        items(scene.get_mut("items").ok_or(())?, change)?;
    }
    Ok(())
}

/// Version 3 to 4: every text source is aligned left, without an
/// outline (ADR-0139).
pub(super) const V3_TO_V4: Migration = Migration {
    from: 3,
    apply: v3_to_v4,
};

fn v3_to_v4(value: &mut serde_json::Value) -> Result<(), ()> {
    let sources = value
        .get_mut("collection")
        .and_then(|collection| collection.get_mut("sources"))
        .and_then(serde_json::Value::as_array_mut)
        .ok_or(())?;
    for source in sources {
        let kind = source
            .get_mut("kind")
            .and_then(serde_json::Value::as_object_mut)
            .ok_or(())?;
        if kind.get("type").and_then(serde_json::Value::as_str) == Some("text") {
            kind.insert("align".into(), "left".into());
            kind.insert("outline".into(), serde_json::Value::Null);
        }
    }
    Ok(())
}

/// Version 4 to 5: nothing to change, since version 4 had no slideshow
/// source (ADR-0165).
pub(super) const V4_TO_V5: Migration = Migration {
    from: 4,
    apply: v4_to_v5,
};

// The signature every step shares.
#[allow(clippy::unnecessary_wraps)]
fn v4_to_v5(_: &mut serde_json::Value) -> Result<(), ()> {
    Ok(())
}

/// Version 5 to 6: every video device source without a `mode` runs in
/// Automatic, `null` (ADR-0164).
pub(super) const V5_TO_V6: Migration = Migration {
    from: 5,
    apply: v5_to_v6,
};

fn v5_to_v6(value: &mut serde_json::Value) -> Result<(), ()> {
    let sources = value
        .get_mut("collection")
        .and_then(|collection| collection.get_mut("sources"))
        .and_then(serde_json::Value::as_array_mut)
        .ok_or(())?;
    for source in sources {
        let kind = source
            .get_mut("kind")
            .and_then(serde_json::Value::as_object_mut)
            .ok_or(())?;
        if kind.get("type").and_then(serde_json::Value::as_str) == Some("video_device") {
            kind.entry("mode").or_insert(serde_json::Value::Null);
        }
    }
    Ok(())
}

/// Version 6 to 7: every source keeps the whole display, `region`
/// `null` (ADR-0196).
pub(super) const V6_TO_V7: Migration = Migration {
    from: 6,
    apply: v6_to_v7,
};

fn v6_to_v7(value: &mut serde_json::Value) -> Result<(), ()> {
    let sources = value
        .get_mut("collection")
        .and_then(|collection| collection.get_mut("sources"))
        .and_then(serde_json::Value::as_array_mut)
        .ok_or(())?;
    for source in sources {
        source
            .as_object_mut()
            .ok_or(())?
            .entry("region")
            .or_insert(serde_json::Value::Null);
    }
    Ok(())
}

/// Version 7 to 8: nothing to change, since version 7 had no video file
/// source (ADR-0193).
pub(super) const V7_TO_V8: Migration = Migration {
    from: 7,
    apply: v7_to_v8,
};

// The signature every step shares.
#[allow(clippy::unnecessary_wraps)]
fn v7_to_v8(_: &mut serde_json::Value) -> Result<(), ()> {
    Ok(())
}

/// Version 8 to 9: nothing to change, since version 8 had no chat widget
/// source (ADR-0232).
pub(super) const V8_TO_V9: Migration = Migration {
    from: 8,
    apply: v8_to_v9,
};

// The signature every step shares.
#[allow(clippy::unnecessary_wraps)]
fn v8_to_v9(_: &mut serde_json::Value) -> Result<(), ()> {
    Ok(())
}

/// Version 9 to 10: nothing to change, since version 9 had no alert
/// widget source (ADR-0239).
pub(super) const V9_TO_V10: Migration = Migration {
    from: 9,
    apply: v9_to_v10,
};

// The signature every step shares.
#[allow(clippy::unnecessary_wraps)]
fn v9_to_v10(_: &mut serde_json::Value) -> Result<(), ()> {
    Ok(())
}

/// Version 10 to 11: nothing to change, since version 10 had no media
/// playlist and no audio file source (ADR-0274).
pub(super) const V10_TO_V11: Migration = Migration {
    from: 10,
    apply: v10_to_v11,
};

// The signature every step shares.
#[allow(clippy::unnecessary_wraps)]
fn v10_to_v11(_: &mut serde_json::Value) -> Result<(), ()> {
    Ok(())
}

/// Version 11 to 12: every colour correction shows the whole item.
pub(super) const V11_TO_V12: Migration = Migration {
    from: 11,
    apply: v11_to_v12,
};

fn v11_to_v12(value: &mut serde_json::Value) -> Result<(), ()> {
    each_filter(value, |filter| {
        if filter.get("type").and_then(serde_json::Value::as_str) == Some("color_correction") {
            filter.insert("opacity".into(), 1.0.into());
        }
    })
}

/// Version 12 to 13: nothing to change, since version 12 had no plugin
/// source (ADR-0306).
pub(super) const V12_TO_V13: Migration = Migration {
    from: 12,
    apply: v12_to_v13,
};

// The signature every step shares.
#[allow(clippy::unnecessary_wraps)]
fn v12_to_v13(_: &mut serde_json::Value) -> Result<(), ()> {
    Ok(())
}

/// Version 14 to 15: every chat widget is still and has no place of its
/// own on a tall canvas (ADR-0305).
pub(super) const V14_TO_V15: Migration = Migration {
    from: 14,
    apply: v14_to_v15,
};

fn v14_to_v15(value: &mut serde_json::Value) -> Result<(), ()> {
    let sources = value
        .get_mut("collection")
        .and_then(|collection| collection.get_mut("sources"))
        .and_then(serde_json::Value::as_array_mut)
        .ok_or(())?;
    for source in sources {
        let kind = source
            .get_mut("kind")
            .and_then(serde_json::Value::as_object_mut)
            .ok_or(())?;
        if kind.get("type").and_then(serde_json::Value::as_str) == Some("chat_widget") {
            kind.insert("animation".into(), "none".into());
            kind.insert("portrait".into(), serde_json::Value::Null);
        }
    }
    Ok(())
}

/// Version 15 to 16: nothing to change, since version 15 had no browser
/// source (ADR-0313).
pub(super) const V15_TO_V16: Migration = Migration {
    from: 15,
    apply: v15_to_v16,
};

// The signature every step shares.
#[allow(clippy::unnecessary_wraps)]
fn v15_to_v16(_: &mut serde_json::Value) -> Result<(), ()> {
    Ok(())
}

/// Version 16 to 17: nothing to change, since version 16 had no
/// network source (ADR-0304).
pub(super) const V16_TO_V17: Migration = Migration {
    from: 16,
    apply: v16_to_v17,
};

// The signature every step shares.
#[allow(clippy::unnecessary_wraps)]
fn v16_to_v17(_: &mut serde_json::Value) -> Result<(), ()> {
    Ok(())
}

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
    /// Since [`layers::SINCE`].
    layers: Vec<SceneLayerFile>,
}

#[derive(Serialize, Deserialize)]
struct SourceV1 {
    id: u64,
    name: String,
    kind: KindV1,
    region: Option<RegionV7>,
}

/// The part of a display a display source keeps (ADR-0196).
#[derive(Clone, Copy, Serialize, Deserialize)]
struct RegionV7 {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

impl From<RegionV7> for SourceRegion {
    fn from(region: RegionV7) -> Self {
        Self::new(region.x, region.y, region.width, region.height)
    }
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
        mode: Option<ModeV6>,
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
        align: AlignV4,
        outline: Option<OutlineV4>,
    },
    Slideshow {
        slides: SlidesV5,
        slide_ms: u32,
        transition: SlideTransitionV5,
        end: SlideshowEndV5,
        shuffle: bool,
    },
    /// Since version 8.
    VideoFile {
        file: Option<String>,
        looping: bool,
        restart_on_activate: bool,
        paused: bool,
    },
    /// Since version 17.
    Network {
        address: Option<String>,
    },
    /// Since version 9.
    ChatWidget(ChatWidgetV9),
    /// Since version 10.
    AlertWidget(AlertWidgetV10),
    /// Since version 11.
    MediaPlaylist(MediaPlaylistV11),
    /// Since version 11.
    AudioFile {
        file: Option<String>,
        looping: bool,
        restart_on_activate: bool,
    },
    /// Since version 13.
    Plugin {
        plugin: Option<TargetV1>,
        /// Since version 20.
        settings: SettingValues,
    },
    /// Since version 16.
    Browser(BrowserV16),
}

/// The settings of a browser source (ADR-0313).
#[derive(Serialize, Deserialize)]
struct BrowserV16 {
    page: Option<BrowserPageV16>,
    width: u32,
    height: u32,
    fps: u32,
    css: String,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum BrowserPageV16 {
    Address { address: String },
    File { file: String },
}

impl From<&BrowserSource> for BrowserV16 {
    fn from(browser: &BrowserSource) -> Self {
        Self {
            page: browser.page.as_ref().map(|page| match page {
                BrowserPage::Address(address) => BrowserPageV16::Address {
                    address: address.clone(),
                },
                BrowserPage::File(file) => BrowserPageV16::File { file: file.clone() },
            }),
            width: browser.size.width,
            height: browser.size.height,
            fps: browser.fps,
            css: browser.css.clone(),
        }
    }
}

impl From<BrowserV16> for BrowserSource {
    fn from(browser: BrowserV16) -> Self {
        Self {
            page: browser.page.map(|page| match page {
                BrowserPageV16::Address { address } => BrowserPage::Address(address),
                BrowserPageV16::File { file } => BrowserPage::File(file),
            }),
            size: Size::new(browser.width, browser.height),
            fps: browser.fps,
            css: browser.css,
        }
    }
}

/// The settings of a media playlist (ADR-0274).
#[derive(Serialize, Deserialize)]
struct MediaPlaylistV11 {
    files: Vec<String>,
    looping: bool,
    order: PlaylistOrderV11,
    restart_on_activate: bool,
    paused: bool,
    cue: PlaylistCueV11,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum PlaylistOrderV11 {
    InOrder,
    Shuffled { seed: u64 },
}

#[derive(Serialize, Deserialize)]
struct PlaylistCueV11 {
    position: u64,
    serial: u32,
}

impl From<&MediaPlaylist> for MediaPlaylistV11 {
    fn from(playlist: &MediaPlaylist) -> Self {
        Self {
            files: playlist.files.clone(),
            looping: playlist.looping,
            order: match playlist.order {
                PlaylistOrder::InOrder => PlaylistOrderV11::InOrder,
                PlaylistOrder::Shuffled { seed } => PlaylistOrderV11::Shuffled { seed },
            },
            restart_on_activate: playlist.restart_on_activate,
            paused: playlist.paused,
            cue: PlaylistCueV11 {
                position: playlist.cue.position,
                serial: playlist.cue.serial,
            },
        }
    }
}

impl From<MediaPlaylistV11> for MediaPlaylist {
    fn from(playlist: MediaPlaylistV11) -> Self {
        Self {
            files: playlist.files,
            looping: playlist.looping,
            order: match playlist.order {
                PlaylistOrderV11::InOrder => PlaylistOrder::InOrder,
                PlaylistOrderV11::Shuffled { seed } => PlaylistOrder::Shuffled { seed },
            },
            restart_on_activate: playlist.restart_on_activate,
            paused: playlist.paused,
            cue: PlaylistCue {
                position: playlist.cue.position,
                serial: playlist.cue.serial,
            },
        }
    }
}

/// The settings of an alert widget (ADR-0239).
#[derive(Serialize, Deserialize)]
struct AlertWidgetV10 {
    width: u32,
    height: u32,
    font: ChatFontV9,
    font_px: u32,
    text_rgba: String,
    accent_rgba: String,
    background_rgba: String,
    opacity_percent: u8,
    padding_px: u32,
    animation: AlertAnimationV10,
    shown_secs: u32,
    gap_secs: u32,
    max_per_minute: u32,
    kinds: Vec<AlertKindV10>,
    show_message: bool,
    platforms: Vec<String>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AlertAnimationV10 {
    None,
    Fade,
    Slide,
    Pop,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AlertKindV10 {
    Follow,
    Subscription,
    GiftedSubscriptions,
    Raid,
    Cheer,
    Donation,
}

impl From<&AlertWidget> for AlertWidgetV10 {
    fn from(widget: &AlertWidget) -> Self {
        Self {
            width: widget.size.width,
            height: widget.size.height,
            font: ChatFontV9::from(widget.font),
            font_px: widget.font_px,
            text_rgba: format_rgba(widget.text_rgba),
            accent_rgba: format_rgba(widget.accent_rgba),
            background_rgba: format_rgba(widget.background_rgba),
            opacity_percent: widget.opacity_percent,
            padding_px: widget.padding_px,
            animation: match widget.animation {
                AlertAnimation::None => AlertAnimationV10::None,
                AlertAnimation::Fade => AlertAnimationV10::Fade,
                AlertAnimation::Slide => AlertAnimationV10::Slide,
                AlertAnimation::Pop => AlertAnimationV10::Pop,
            },
            shown_secs: widget.shown_secs,
            gap_secs: widget.gap_secs,
            max_per_minute: widget.max_per_minute,
            kinds: widget
                .kinds
                .iter()
                .map(|kind| match kind {
                    AlertKindTag::Follow => AlertKindV10::Follow,
                    AlertKindTag::Subscription => AlertKindV10::Subscription,
                    AlertKindTag::GiftedSubscriptions => AlertKindV10::GiftedSubscriptions,
                    AlertKindTag::Raid => AlertKindV10::Raid,
                    AlertKindTag::Cheer => AlertKindV10::Cheer,
                    AlertKindTag::Donation => AlertKindV10::Donation,
                })
                .collect(),
            show_message: widget.show_message,
            platforms: widget
                .platforms
                .iter()
                .map(|platform| platform.as_str().to_owned())
                .collect(),
        }
    }
}

impl AlertWidgetV10 {
    /// The widget; its ranges are checked with the rest of the
    /// collection.
    fn into_widget(self) -> Result<AlertWidget, DecodeError> {
        Ok(AlertWidget {
            size: Size::new(self.width, self.height),
            font: self.font.into(),
            font_px: self.font_px,
            text_rgba: parse_rgba(&self.text_rgba)?,
            accent_rgba: parse_rgba(&self.accent_rgba)?,
            background_rgba: parse_rgba(&self.background_rgba)?,
            opacity_percent: self.opacity_percent,
            padding_px: self.padding_px,
            animation: match self.animation {
                AlertAnimationV10::None => AlertAnimation::None,
                AlertAnimationV10::Fade => AlertAnimation::Fade,
                AlertAnimationV10::Slide => AlertAnimation::Slide,
                AlertAnimationV10::Pop => AlertAnimation::Pop,
            },
            shown_secs: self.shown_secs,
            gap_secs: self.gap_secs,
            max_per_minute: self.max_per_minute,
            kinds: self
                .kinds
                .into_iter()
                .map(|kind| match kind {
                    AlertKindV10::Follow => AlertKindTag::Follow,
                    AlertKindV10::Subscription => AlertKindTag::Subscription,
                    AlertKindV10::GiftedSubscriptions => AlertKindTag::GiftedSubscriptions,
                    AlertKindV10::Raid => AlertKindTag::Raid,
                    AlertKindV10::Cheer => AlertKindTag::Cheer,
                    AlertKindV10::Donation => AlertKindTag::Donation,
                })
                .collect(),
            show_message: self.show_message,
            platforms: self.platforms.into_iter().map(PlatformId::new).collect(),
        })
    }
}

/// The settings of a chat widget (ADR-0232).
#[derive(Serialize, Deserialize)]
struct ChatWidgetV9 {
    width: u32,
    height: u32,
    font: ChatFontV9,
    font_px: u32,
    text_rgba: String,
    author_colors: bool,
    background_rgba: String,
    opacity_percent: u8,
    spacing_px: u32,
    padding_px: u32,
    badges: bool,
    lifetime_secs: Option<u32>,
    max_messages: u32,
    platforms: Vec<String>,
    links: LinksV9,
    /// Since version 15.
    animation: ChatAnimationV15,
    /// Since version 15.
    portrait: Option<PortraitPlaceV15>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ChatAnimationV15 {
    None,
    Fade,
    Slide,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PortraitPlaceV15 {
    Top,
    Middle,
    Bottom,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ChatFontV9 {
    Sans,
    Serif,
    Monospace,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum LinksV9 {
    Any,
    OnlyLinks,
    NoLinks,
}

impl From<ChatFont> for ChatFontV9 {
    fn from(font: ChatFont) -> Self {
        match font {
            ChatFont::Sans => Self::Sans,
            ChatFont::Serif => Self::Serif,
            ChatFont::Monospace => Self::Monospace,
        }
    }
}

impl From<ChatFontV9> for ChatFont {
    fn from(font: ChatFontV9) -> Self {
        match font {
            ChatFontV9::Sans => Self::Sans,
            ChatFontV9::Serif => Self::Serif,
            ChatFontV9::Monospace => Self::Monospace,
        }
    }
}

impl From<&ChatWidget> for ChatWidgetV9 {
    fn from(widget: &ChatWidget) -> Self {
        Self {
            width: widget.size.width,
            height: widget.size.height,
            font: ChatFontV9::from(widget.font),
            font_px: widget.font_px,
            text_rgba: format_rgba(widget.text_rgba),
            author_colors: widget.author_colors,
            background_rgba: format_rgba(widget.background_rgba),
            opacity_percent: widget.opacity_percent,
            spacing_px: widget.spacing_px,
            padding_px: widget.padding_px,
            badges: widget.badges,
            lifetime_secs: widget.lifetime_secs,
            max_messages: widget.max_messages,
            platforms: widget
                .filter
                .platforms
                .iter()
                .map(|platform| platform.as_str().to_owned())
                .collect(),
            links: match widget.filter.links {
                LinkFilter::Any => LinksV9::Any,
                LinkFilter::OnlyLinks => LinksV9::OnlyLinks,
                LinkFilter::NoLinks => LinksV9::NoLinks,
            },
            animation: match widget.animation {
                ChatAnimation::None => ChatAnimationV15::None,
                ChatAnimation::Fade => ChatAnimationV15::Fade,
                ChatAnimation::Slide => ChatAnimationV15::Slide,
            },
            portrait: widget.portrait.map(|place| match place {
                PortraitPlace::Top => PortraitPlaceV15::Top,
                PortraitPlace::Middle => PortraitPlaceV15::Middle,
                PortraitPlace::Bottom => PortraitPlaceV15::Bottom,
            }),
        }
    }
}

impl ChatWidgetV9 {
    /// The widget; its ranges are checked with the rest of the
    /// collection.
    fn into_widget(self) -> Result<ChatWidget, DecodeError> {
        Ok(ChatWidget {
            size: Size::new(self.width, self.height),
            font: self.font.into(),
            font_px: self.font_px,
            text_rgba: parse_rgba(&self.text_rgba)?,
            author_colors: self.author_colors,
            background_rgba: parse_rgba(&self.background_rgba)?,
            opacity_percent: self.opacity_percent,
            spacing_px: self.spacing_px,
            padding_px: self.padding_px,
            badges: self.badges,
            lifetime_secs: self.lifetime_secs,
            max_messages: self.max_messages,
            animation: match self.animation {
                ChatAnimationV15::None => ChatAnimation::None,
                ChatAnimationV15::Fade => ChatAnimation::Fade,
                ChatAnimationV15::Slide => ChatAnimation::Slide,
            },
            portrait: self.portrait.map(|place| match place {
                PortraitPlaceV15::Top => PortraitPlace::Top,
                PortraitPlaceV15::Middle => PortraitPlace::Middle,
                PortraitPlaceV15::Bottom => PortraitPlace::Bottom,
            }),
            filter: ChatWidgetFilter {
                platforms: self.platforms.into_iter().map(PlatformId::new).collect(),
                links: match self.links {
                    LinksV9::Any => LinkFilter::Any,
                    LinksV9::OnlyLinks => LinkFilter::OnlyLinks,
                    LinksV9::NoLinks => LinkFilter::NoLinks,
                },
            },
        })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum SlidesV5 {
    Files { files: Vec<String> },
    Folder { folder: String },
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum SlideTransitionV5 {
    Cut,
    Fade { ms: u32 },
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SlideshowEndV5 {
    Loop,
    Stop,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AlignV4 {
    Left,
    Center,
    Right,
}

#[derive(Serialize, Deserialize)]
struct OutlineV4 {
    width_px: u32,
    rgba: String,
}

/// A video device's chosen size and frame rate.
#[derive(Serialize, Deserialize)]
struct ModeV6 {
    width: u32,
    height: u32,
    fps_num: u32,
    fps_den: u32,
}

impl ModeV6 {
    const fn new(mode: VideoModeChoice) -> Self {
        Self {
            width: mode.width,
            height: mode.height,
            fps_num: mode.frame_rate.num,
            fps_den: mode.frame_rate.den,
        }
    }

    const fn into_choice(self) -> VideoModeChoice {
        VideoModeChoice {
            width: self.width,
            height: self.height,
            frame_rate: FrameRate {
                num: self.fps_num,
                den: self.fps_den,
            },
        }
    }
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
    /// Since version 18.
    mobile_items: Option<Vec<ItemV1>>,
}

#[derive(Serialize, Deserialize)]
struct ItemV1 {
    id: u64,
    name: Option<String>,
    visible: bool,
    locked: bool,
    transform: TransformV1,
    blend: BlendV2,
    /// Since version 14.
    scale_filter: ScaleFilterV14,
    /// Since version 19.
    blurred_background: bool,
    /// Since version 21.
    opacity: f32,
    /// The item of the other canvas it was made for. Since version 21.
    stands_for: Option<u64>,
    /// The places it goes through when it is played. Since version 23.
    timeline: Option<StoredTimeline>,
    filters: Vec<FilterV3>,
    content: ContentV1,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum BlendV2 {
    Normal,
    Additive,
    Multiply,
    Screen,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum FilterV3 {
    ColorCorrection {
        enabled: bool,
        brightness: f32,
        contrast: f32,
        saturation: f32,
        gamma: f32,
        hue_shift_deg: f32,
        /// Since version 12.
        opacity: f32,
    },
    ChromaKey {
        enabled: bool,
        key: String,
        similarity: f32,
        smoothness: f32,
        spill: f32,
    },
    ImageMask {
        enabled: bool,
        file: Option<String>,
        channel: ChannelV2,
        invert: bool,
    },
    /// Since version 20.
    Plugin {
        enabled: bool,
        plugin: String,
        /// Since version 22.
        settings: std::collections::BTreeMap<String, String>,
        /// Since version 22. Files written by builds before it came have
        /// none.
        #[serde(default)]
        hides: bool,
    },
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ChannelV2 {
    Alpha,
    Luma,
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
                layers: collection
                    .layers()
                    .iter()
                    .map(SceneLayerFile::from)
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
            region: source.region.map(|region| RegionV7 {
                x: region.x,
                y: region.y,
                width: region.width,
                height: region.height,
            }),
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
            SourceKind::VideoDevice { device, mode } => Self::VideoDevice {
                device: device.as_ref().map(TargetV1::from),
                mode: mode.map(ModeV6::new),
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
                align,
                outline,
            } => Self::Text {
                text: text.clone(),
                size_px: *size_px,
                rgba: format_rgba(*rgba),
                align: match align {
                    TextAlign::Left => AlignV4::Left,
                    TextAlign::Center => AlignV4::Center,
                    TextAlign::Right => AlignV4::Right,
                },
                outline: outline.map(|line| OutlineV4 {
                    width_px: line.width_px,
                    rgba: format_rgba(line.rgba),
                }),
            },
            SourceKind::Network(network) => Self::Network {
                address: network.address.clone(),
            },
            SourceKind::Slideshow(show) => Self::Slideshow {
                slides: match &show.slides {
                    Slides::Files(files) => SlidesV5::Files {
                        files: files.clone(),
                    },
                    Slides::Folder(folder) => SlidesV5::Folder {
                        folder: folder.clone(),
                    },
                },
                slide_ms: show.slide_ms,
                transition: match show.transition {
                    SlideTransition::Cut => SlideTransitionV5::Cut,
                    SlideTransition::Fade { ms } => SlideTransitionV5::Fade { ms },
                },
                end: match show.end {
                    SlideshowEnd::Loop => SlideshowEndV5::Loop,
                    SlideshowEnd::Stop => SlideshowEndV5::Stop,
                },
                shuffle: show.shuffle,
            },
            SourceKind::VideoFile(video) => Self::VideoFile {
                file: video.file.clone(),
                looping: video.looping,
                restart_on_activate: video.restart_on_activate,
                paused: video.paused,
            },
            SourceKind::ChatWidget(widget) => Self::ChatWidget(ChatWidgetV9::from(widget)),
            SourceKind::AlertWidget(widget) => Self::AlertWidget(AlertWidgetV10::from(widget)),
            SourceKind::MediaPlaylist(playlist) => {
                Self::MediaPlaylist(MediaPlaylistV11::from(playlist))
            }
            SourceKind::AudioFile(audio) => Self::AudioFile {
                file: audio.file.clone(),
                looping: audio.looping,
                restart_on_activate: audio.restart_on_activate,
            },
            SourceKind::Plugin { plugin, settings } => Self::Plugin {
                plugin: plugin.as_ref().map(TargetV1::from),
                settings: settings.clone(),
            },
            SourceKind::Browser(browser) => Self::Browser(BrowserV16::from(browser)),
        }
    }
}

impl From<&Scene> for SceneV1 {
    fn from(scene: &Scene) -> Self {
        Self {
            id: scene.id.get(),
            name: scene.name.clone(),
            items: scene.items.iter().map(ItemV1::from).collect(),
            mobile_items: scene
                .mobile_items
                .as_ref()
                .map(|items| items.iter().map(ItemV1::from).collect()),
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
            blend: BlendV2::from(item.blend),
            scale_filter: ScaleFilterV14::from(item.scale_filter),
            blurred_background: item.blurred_background,
            opacity: item.opacity,
            stands_for: item.stands_for.map(SceneItemId::get),
            timeline: item.timeline.as_ref().map(StoredTimeline::from),
            filters: item
                .filters
                .iter()
                .enumerate()
                .map(|(index, filter)| {
                    FilterV3::new(filter, !item.disabled_filters.contains(index))
                })
                .collect(),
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

impl From<BlendMode> for BlendV2 {
    fn from(mode: BlendMode) -> Self {
        match mode {
            BlendMode::Normal => Self::Normal,
            BlendMode::Additive => Self::Additive,
            BlendMode::Multiply => Self::Multiply,
            BlendMode::Screen => Self::Screen,
        }
    }
}

impl FilterV3 {
    fn new(filter: &SourceFilter, enabled: bool) -> Self {
        match filter {
            SourceFilter::ColorCorrection(c) => Self::ColorCorrection {
                enabled,
                brightness: c.brightness,
                contrast: c.contrast,
                saturation: c.saturation,
                gamma: c.gamma,
                hue_shift_deg: c.hue_shift_degrees,
                opacity: c.opacity,
            },
            SourceFilter::ChromaKey(k) => Self::ChromaKey {
                enabled,
                key: format_rgb(k.key),
                similarity: k.similarity,
                smoothness: k.smoothness,
                spill: k.spill,
            },
            SourceFilter::ImageMask(m) => Self::ImageMask {
                enabled,
                file: m.file.clone(),
                channel: match m.channel {
                    MaskChannel::Alpha => ChannelV2::Alpha,
                    MaskChannel::Luma => ChannelV2::Luma,
                },
                invert: m.invert,
            },
            SourceFilter::Plugin(made) => Self::Plugin {
                enabled,
                plugin: made.plugin.to_string(),
                settings: made.settings.clone(),
                hides: made.hides,
            },
        }
    }
}

/// `filter` as a scene file of this version writes it, switched on: how
/// other files keep the settings of a filter (ADR-0466).
pub(crate) fn filter_value(filter: &SourceFilter) -> serde_json::Result<serde_json::Value> {
    serde_json::to_value(FilterV3::new(filter, true))
}

/// The filter [`filter_value`] wrote.
pub(crate) fn filter_of(value: serde_json::Value) -> Option<SourceFilter> {
    let stored: FilterV3 = serde_json::from_value(value).ok()?;
    stored.into_filter().ok().map(|(filter, _)| filter)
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

/// R, G, B codes as `#rrggbb`.
fn format_rgb([red, green, blue]: [u8; 3]) -> String {
    format!("#{red:02x}{green:02x}{blue:02x}")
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
            layers,
        } = self.collection;
        let sources = sources
            .into_iter()
            .map(SourceV1::into_source)
            .collect::<Result<Vec<_>, _>>()?;
        let items = |items: Vec<ItemV1>| {
            items
                .into_iter()
                .map(ItemV1::into_item)
                .collect::<Result<Vec<_>, _>>()
        };
        let scenes = scenes
            .into_iter()
            .map(|scene| {
                Ok(Scene {
                    id: SceneId::from_raw(scene.id),
                    name: scene.name,
                    items: items(scene.items)?,
                    mobile_items: scene.mobile_items.map(items).transpose()?,
                })
            })
            .collect::<Result<Vec<_>, DecodeError>>()?;
        let invalid = |error| DecodeError::Invalid(Some(error));
        let mut collection = SceneCollection::from_parts(name, sources, scenes).map_err(invalid)?;
        collection
            .set_layers(layers.into_iter().map(SceneLayer::from).collect())
            .map_err(invalid)?;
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
            KindV1::VideoDevice { device, mode } => SourceKind::VideoDevice {
                device: device.map(TargetV1::into_target),
                mode: mode.map(ModeV6::into_choice),
            },
            KindV1::Plugin { plugin, settings } => plugin_settings::kind(plugin, settings),
            KindV1::Browser(browser) => SourceKind::Browser(browser.into()),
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
                align,
                outline,
            } => SourceKind::Text {
                text,
                size_px,
                rgba: parse_rgba(&rgba)?,
                align: match align {
                    AlignV4::Left => TextAlign::Left,
                    AlignV4::Center => TextAlign::Center,
                    AlignV4::Right => TextAlign::Right,
                },
                outline: outline
                    .map(|line| {
                        Ok::<_, DecodeError>(TextOutline {
                            width_px: line.width_px,
                            rgba: parse_rgba(&line.rgba)?,
                        })
                    })
                    .transpose()?,
            },
            KindV1::Network { address } => SourceKind::Network(NetworkSource { address }),
            KindV1::Slideshow {
                slides,
                slide_ms,
                transition,
                end,
                shuffle,
            } => SourceKind::Slideshow(Slideshow {
                slides: match slides {
                    SlidesV5::Files { files } => Slides::Files(files),
                    SlidesV5::Folder { folder } => Slides::Folder(folder),
                },
                slide_ms,
                transition: match transition {
                    SlideTransitionV5::Cut => SlideTransition::Cut,
                    SlideTransitionV5::Fade { ms } => SlideTransition::Fade { ms },
                },
                end: match end {
                    SlideshowEndV5::Loop => SlideshowEnd::Loop,
                    SlideshowEndV5::Stop => SlideshowEnd::Stop,
                },
                shuffle,
            }),
            KindV1::VideoFile {
                file,
                looping,
                restart_on_activate,
                paused,
            } => SourceKind::VideoFile(VideoFile {
                file,
                looping,
                restart_on_activate,
                paused,
            }),
            KindV1::ChatWidget(widget) => SourceKind::ChatWidget(widget.into_widget()?),
            KindV1::AlertWidget(widget) => SourceKind::AlertWidget(widget.into_widget()?),
            KindV1::MediaPlaylist(playlist) => SourceKind::MediaPlaylist(playlist.into()),
            KindV1::AudioFile {
                file,
                looping,
                restart_on_activate,
            } => SourceKind::AudioFile(AudioFile {
                file,
                looping,
                restart_on_activate,
            }),
        };
        let mut source = Source::new(SourceId::from_raw(self.id), self.name, kind);
        source.region = self.region.map(SourceRegion::from);
        Ok(source)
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
    fn into_item(self) -> Result<SceneItem, DecodeError> {
        let mut disabled_filters = DisabledFilters::NONE;
        let mut filters = Vec::with_capacity(self.filters.len());
        for (index, filter) in self.filters.into_iter().enumerate() {
            let (filter, enabled) = filter.into_filter()?;
            disabled_filters = disabled_filters.with(index, !enabled);
            filters.push(filter);
        }
        Ok(SceneItem {
            id: SceneItemId::from_raw(self.id),
            name: self.name,
            content: match self.content {
                ContentV1::Source { source } => ItemContent::Source(SourceId::from_raw(source)),
                ContentV1::Scene { scene } => ItemContent::Scene(SceneId::from_raw(scene)),
                ContentV1::Group { items } => ItemContent::Group(
                    items
                        .into_iter()
                        .map(Self::into_item)
                        .collect::<Result<_, _>>()?,
                ),
            },
            transform: self.transform.into_transform(),
            visible: self.visible,
            locked: self.locked,
            blend: self.blend.into_blend(),
            filters,
            disabled_filters,
            scale_filter: self.scale_filter.into(),
            blurred_background: self.blurred_background,
            opacity: self.opacity,
            stands_for: self.stands_for.map(SceneItemId::from_raw),
            timeline: self
                .timeline
                .map(|line| line.into_domain().ok_or(DecodeError::Invalid(None)))
                .transpose()?,
        })
    }
}

impl BlendV2 {
    const fn into_blend(self) -> BlendMode {
        match self {
            Self::Normal => BlendMode::Normal,
            Self::Additive => BlendMode::Additive,
            Self::Multiply => BlendMode::Multiply,
            Self::Screen => BlendMode::Screen,
        }
    }
}

impl FilterV3 {
    /// The filter, and whether it is switched on.
    fn into_filter(self) -> Result<(SourceFilter, bool), DecodeError> {
        Ok(match self {
            Self::ColorCorrection {
                enabled,
                brightness,
                contrast,
                saturation,
                gamma,
                hue_shift_deg,
                opacity,
            } => (
                SourceFilter::ColorCorrection(ColorCorrection {
                    brightness,
                    contrast,
                    saturation,
                    gamma,
                    hue_shift_degrees: hue_shift_deg,
                    opacity,
                }),
                enabled,
            ),
            Self::ChromaKey {
                enabled,
                key,
                similarity,
                smoothness,
                spill,
            } => (
                SourceFilter::ChromaKey(ChromaKey {
                    key: parse_rgb(&key)?,
                    similarity,
                    smoothness,
                    spill,
                }),
                enabled,
            ),
            Self::ImageMask {
                enabled,
                file,
                channel,
                invert,
            } => (
                SourceFilter::ImageMask(ImageMask {
                    file,
                    channel: match channel {
                        ChannelV2::Alpha => MaskChannel::Alpha,
                        ChannelV2::Luma => MaskChannel::Luma,
                    },
                    invert,
                }),
                enabled,
            ),
            Self::Plugin {
                enabled,
                plugin,
                settings,
                hides,
            } => (
                SourceFilter::Plugin(PluginFilter {
                    plugin: PluginId::parse(&plugin).map_err(|_| DecodeError::Invalid(None))?,
                    settings,
                    hides,
                }),
                enabled,
            ),
        })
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

/// `#rrggbb` (either case) as R, G, B codes.
fn parse_rgb(text: &str) -> Result<[u8; 3], DecodeError> {
    let value = text
        .strip_prefix('#')
        .filter(|hex| hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
        .ok_or(DecodeError::Invalid(None))?;
    let [_, red, green, blue] = value.to_be_bytes();
    Ok([red, green, blue])
}

/// `#rrggbbaa` (either case) as `0xRRGGBBAA`.
fn parse_rgba(text: &str) -> Result<u32, DecodeError> {
    text.strip_prefix('#')
        .filter(|hex| hex.len() == 8 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
        .ok_or(DecodeError::Invalid(None))
}

#[cfg(test)]
mod alert_widget_tests;
#[cfg(test)]
mod browser_tests;
#[cfg(test)]
mod chat_widget_tests;
#[cfg(test)]
mod effects_tests;
#[cfg(test)]
mod media_tests;
#[cfg(test)]
mod network_tests;
#[cfg(test)]
mod plugin_tests;
#[cfg(test)]
mod region_tests;
#[cfg(test)]
mod slideshow_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod video_file_tests;
