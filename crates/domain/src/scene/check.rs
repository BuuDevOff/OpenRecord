//! Every invariant of a scene collection, in one place (ADR-0026).
//!
//! [`SceneCollection::from_parts`](super::SceneCollection::from_parts)
//! and every mutator go through these functions, and mutators call them
//! before they write, so a refused change leaves the collection as it
//! was. Error messages never repeat a name, a path, a text or a capture
//! label, so they can be logged and shown as they are.

use std::collections::{HashMap, HashSet};
use std::fmt;

use thiserror::Error;

use crate::canvas::Size;
use crate::errors::DomainError;
use crate::ids::{SceneId, SceneItemId, SourceId};
use crate::plugin::settings::may_be_kept;
use crate::source::{
    network_address, AlertWidgetProblem, BrowserProblem, CaptureTarget, ChatWidgetProblem,
    NetworkProblem, Slides, Slideshow, Source, SourceKind, SourceRegion, VideoModeChoice,
};

use super::effects::{BlendMode, ChromaKey, ColorCorrection, EffectProblem, SourceFilter};
use super::item::{walk, ItemContent, Scene, SceneItem};
use super::layers::LayerProblem;
use super::limits::{
    MAX_CAPTURE_KEY_BYTES, MAX_CAPTURE_LABEL_BYTES, MAX_DEVICE_FPS, MAX_EDGE, MAX_FILTERS,
    MAX_ITEMS, MAX_ITEMS_PER_SCENE, MAX_NAME_CHARS, MAX_NESTING_DEPTH, MAX_PATH_BYTES,
    MAX_PLAYLIST_FILES, MAX_POSITION, MAX_ROTATION_DEG, MAX_SCALE, MAX_SCENES, MAX_SLIDES,
    MAX_SOURCES, MAX_TEXT_CHARS, MAX_TEXT_OUTLINE_PX, MAX_TEXT_SIZE_PX,
};
use super::scale_filter::ScaleFilter;
use super::timeline::{self, TimelineProblem};
use super::transform::{Alignment, Transform, Vec2};

/// Why a name was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameProblem {
    /// Empty, or only whitespace.
    Empty,
    /// Longer than 100 characters.
    TooLong,
    /// Contains a control character.
    ControlCharacter,
    /// Starts or ends with whitespace (stored names are trimmed).
    Untrimmed,
}

impl fmt::Display for NameProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "the name is empty",
            Self::TooLong => "the name is longer than 100 characters",
            Self::ControlCharacter => "the name contains a control character",
            Self::Untrimmed => "the name starts or ends with whitespace",
        })
    }
}

/// Why a transform was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransformProblem {
    /// A value is infinite or not a number.
    NotFinite,
    /// A position is further than 100000 pixels from the origin.
    Position,
    /// A scale component is larger than 1000 in magnitude.
    Scale,
    /// A rotation is larger than 3600 degrees in magnitude.
    Rotation,
    /// A crop edge is larger than 16384 pixels.
    Crop,
    /// A bounds edge is not between 1 and 16384 pixels.
    Bounds,
    /// A group has a crop, bounds, or an anchor other than top-left.
    Group,
}

impl fmt::Display for TransformProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotFinite => "a value is not a finite number",
            Self::Position => "the position is further than 100000 pixels from the origin",
            Self::Scale => "the scale is larger than 1000",
            Self::Rotation => "the rotation is larger than 3600 degrees",
            Self::Crop => "a crop edge is larger than 16384 pixels",
            Self::Bounds => "the bounds are not between 1 and 16384 pixels",
            Self::Group => "a group has no crop, no bounds and a top-left anchor",
        })
    }
}

/// Why the settings of a source were refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceProblem {
    /// The text is longer than 4096 characters.
    TextTooLong,
    /// The text contains a control character other than a line break.
    TextControlCharacter,
    /// The font size is not between 1 and 1024 pixels.
    TextSize,
    /// The text outline is not between 1 and 64 pixels wide.
    TextOutline,
    /// The path of an image, a slideshow, a video, a playlist or an audio
    /// file is empty.
    PathEmpty,
    /// The path of an image, a slideshow, a video, a playlist or an audio
    /// file is longer than 4096 bytes.
    PathTooLong,
    /// The path of an image, a slideshow, a video, a playlist or an audio
    /// file contains a control character.
    PathControlCharacter,
    /// The capture key is empty.
    CaptureKeyEmpty,
    /// The capture key is longer than 512 bytes.
    CaptureKeyTooLong,
    /// The capture label is longer than 256 bytes.
    CaptureLabelTooLong,
    /// The capture key or label contains a control character.
    CaptureControlCharacter,
    /// A colour size is not between 1 and 16384 pixels.
    Size,
    /// A slideshow lists more than 1000 images.
    SlideCount,
    /// A media playlist lists more than 1000 files (ADR-0274).
    PlaylistCount,
    /// The settings of a plugin source are too many, too long, or named as
    /// none can be.
    PluginSettings,
    /// A slideshow shows each image for less than half a second or more
    /// than an hour, or fades for longer than that or than 10 seconds.
    SlideTiming,
    /// A video device's chosen size is not between 1 and 16384 pixels, or
    /// its frame rate is not valid or above 1000 frames per second.
    VideoMode,
    /// A display region is empty, has an edge on an odd pixel or reaches
    /// past 16384 pixels (ADR-0196).
    Region,
    /// A source other than a display has a region (ADR-0196).
    RegionNotDisplay,
    /// A chat widget setting is out of range (ADR-0232).
    ChatWidget(ChatWidgetProblem),
    /// The settings of an alert widget are out of range (ADR-0239).
    AlertWidget(AlertWidgetProblem),
    /// The address of a network source cannot be read.
    NetworkAddress(NetworkProblem),
    /// The settings of a browser source are out of range (ADR-0313).
    Browser(BrowserProblem),
}

impl fmt::Display for SourceProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TextTooLong => "the text is longer than 4096 characters",
            Self::TextControlCharacter => {
                "the text contains a control character other than a line break"
            }
            Self::TextSize => "the font size is not between 1 and 1024 pixels",
            Self::TextOutline => "the text outline is not between 1 and 64 pixels wide",
            Self::PathEmpty => "the file path is empty",
            Self::PathTooLong => "the file path is longer than 4096 bytes",
            Self::PathControlCharacter => "the file path contains a control character",
            Self::CaptureKeyEmpty => "the capture target has no key",
            Self::CaptureKeyTooLong => "the capture key is longer than 512 bytes",
            Self::CaptureLabelTooLong => "the capture label is longer than 256 bytes",
            Self::CaptureControlCharacter => "the capture target contains a control character",
            Self::Size => "the size is not between 1 and 16384 pixels",
            Self::SlideCount => "the slideshow lists more than 1000 images",
            Self::PlaylistCount => "the media playlist lists more than 1000 files",
            Self::PluginSettings => "the settings of the plugin source are not ones it can keep",
            Self::SlideTiming => {
                "the slide duration is not between 0.5 seconds and an hour, or the fade is \
                 longer than it or than 10 seconds"
            }
            Self::VideoMode => {
                "the video mode is not 1 to 16384 pixels on each side at 1000 frames per \
                 second at most"
            }
            Self::Region => "the display region is empty, not on even pixels or past 16384 pixels",
            Self::RegionNotDisplay => "only a display source can keep a region",
            Self::ChatWidget(problem) => match problem {
                ChatWidgetProblem::Size => {
                    "the chat widget is not between 1 and 4096 pixels on each side"
                }
                ChatWidgetProblem::FontSize => {
                    "the chat widget's font size is not between 8 and 128 pixels"
                }
                ChatWidgetProblem::Opacity => "the chat widget's opacity is above 100 %",
                ChatWidgetProblem::Spacing => {
                    "the chat widget's spacing is above 128 pixels or its padding above 256"
                }
                ChatWidgetProblem::Lifetime => {
                    "the chat widget's message lifetime is not between 1 second and an hour"
                }
                ChatWidgetProblem::MessageCount => {
                    "the chat widget does not draw between 1 and 100 messages"
                }
                ChatWidgetProblem::Platforms => {
                    "the chat widget's filter lists more than 64 platforms or a malformed one"
                }
            },
            Self::NetworkAddress(problem) => return problem.fmt(f),
            Self::AlertWidget(problem) => match problem {
                AlertWidgetProblem::Size => {
                    "the alert widget is not between 1 and 4096 pixels on each side"
                }
                AlertWidgetProblem::FontSize => {
                    "the alert widget's font size is not between 8 and 160 pixels"
                }
                AlertWidgetProblem::Opacity => "the alert widget's opacity is above 100 %",
                AlertWidgetProblem::Padding => "the alert widget's padding is above 256 pixels",
                AlertWidgetProblem::Pacing => {
                    "the alert widget does not show an alert for 1 to 60 seconds, wait at most \
                     60 seconds between two, or start 1 to 60 a minute"
                }
                AlertWidgetProblem::Platforms => {
                    "the alert widget's filter lists more than 64 platforms or a malformed one"
                }
            },
            Self::Browser(problem) => match problem {
                BrowserProblem::Scheme => "only http and https addresses can be opened",
                BrowserProblem::Address => {
                    "the address names no site, or holds a space, a backslash or a user name"
                }
                BrowserProblem::AddressTooLong => "the address is longer than 2048 bytes",
                BrowserProblem::File => "the page's file path cannot be used",
                BrowserProblem::Size => {
                    "the browser source is not between 16 and 4096 pixels on each side"
                }
                BrowserProblem::FrameRate => {
                    "the browser source's frame rate is not between 1 and 60"
                }
                BrowserProblem::Css => {
                    "the style sheet is longer than 8192 bytes or holds a control character"
                }
            },
        })
    }
}

/// A count limit of [`super::limits`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    /// More than 1000 scenes.
    Scenes,
    /// More than 5000 sources.
    Sources,
    /// More than 1000 items in one scene.
    ItemsInScene,
    /// More than 20000 items in the collection.
    Items,
}

impl fmt::Display for Limit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Scenes => "more than 1000 scenes",
            Self::Sources => "more than 5000 sources",
            Self::ItemsInScene => "more than 1000 items in one scene",
            Self::Items => "more than 20000 items in all",
        })
    }
}

/// Errors of the scene model. No message contains a name, a path, a text
/// or a capture label.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SceneError {
    /// No scene has this identifier.
    #[error("scene {} does not exist", .0.get())]
    UnknownScene(SceneId),
    /// No source has this identifier.
    #[error("source {} does not exist", .0.get())]
    UnknownSource(SourceId),
    /// The scene has no item with this identifier.
    #[error("item {} does not exist in this scene", .0.get())]
    UnknownItem(SceneItemId),
    /// Two sources, scenes or items share this identifier.
    #[error("identifier {0} is used more than once")]
    DuplicateId(u64),
    /// A scene would contain itself, directly or through other scenes.
    #[error("a scene cannot contain itself, directly or through other scenes")]
    Cycle,
    /// Scenes would be nested more than 8 levels deep.
    #[error("scenes cannot be nested more than 8 levels deep")]
    NestingTooDeep,
    /// A group would contain a group.
    #[error("a group cannot contain a group")]
    GroupInGroup,
    /// The item is not a group.
    #[error("the item is not a group")]
    NotAGroup,
    /// A name was refused.
    #[error("invalid name: {0}")]
    InvalidName(NameProblem),
    /// Another scene already has this name.
    #[error("another scene already has this name")]
    DuplicateSceneName,
    /// A transform was refused.
    #[error("invalid transform: {0}")]
    InvalidTransform(TransformProblem),
    /// The settings of a source were refused.
    #[error("invalid source settings: {0}")]
    InvalidSource(SourceProblem),
    /// A blend mode or a filter was refused (ADR-0127).
    #[error("invalid blend mode or filter: {0}")]
    InvalidEffect(EffectProblem),
    /// A count limit would be exceeded.
    #[error("too many items: {0}")]
    TooMany(Limit),
    /// The scene is still placed in another scene, or named by a layer.
    #[error("the scene is still placed in another scene")]
    SceneInUse,
    /// The source is still placed in a scene.
    #[error("the source is still placed in a scene")]
    SourceInUse,
    /// A source cannot change its kind, only its settings.
    #[error("a source cannot change its kind")]
    KindChanged,
    /// A list position is past the end of the list.
    #[error("the position is outside the list")]
    IndexOutOfRange,
    /// The item is locked: its transform cannot be changed by the user.
    #[error("the item is locked")]
    Locked,
    /// The action needs at least one item and none was given.
    #[error("no item is selected")]
    NothingSelected,
    /// The group is scaled unevenly or to zero, so its items cannot leave
    /// or enter it without moving.
    #[error(
        "the group is scaled unevenly or to zero, so items cannot move in or out of it in place"
    )]
    GroupNotUniform,
    /// The timeline of an item was refused (ADR-0463).
    #[error("invalid animation: {0}")]
    InvalidTimeline(TimelineProblem),
    /// The layers over all scenes were refused (ADR-0464).
    #[error("invalid layers: {0}")]
    InvalidLayer(LayerProblem),
}

impl From<SceneError> for DomainError {
    fn from(error: SceneError) -> Self {
        match error {
            SceneError::UnknownScene(_)
            | SceneError::UnknownSource(_)
            | SceneError::UnknownItem(_) => Self::NotFound(error.to_string()),
            other => Self::InvariantViolated(other.to_string()),
        }
    }
}

/// Trim `raw` and check it as a name.
pub fn normalize_name(raw: &str) -> Result<String, NameProblem> {
    let name = raw.trim();
    check_trimmed_name(name)?;
    Ok(name.to_owned())
}

fn check_trimmed_name(name: &str) -> Result<(), NameProblem> {
    if name.is_empty() {
        return Err(NameProblem::Empty);
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(NameProblem::TooLong);
    }
    if name.chars().any(char::is_control) {
        return Err(NameProblem::ControlCharacter);
    }
    Ok(())
}

/// Check a stored name: already trimmed, and valid.
pub(crate) fn stored_name(name: &str) -> Result<(), SceneError> {
    if name.trim() != name {
        return Err(SceneError::InvalidName(NameProblem::Untrimmed));
    }
    check_trimmed_name(name).map_err(SceneError::InvalidName)
}

fn finite(values: &[f32]) -> Result<(), SceneError> {
    if values.iter().all(|value| value.is_finite()) {
        Ok(())
    } else {
        Err(SceneError::InvalidTransform(TransformProblem::NotFinite))
    }
}

fn within(value: f32, limit: f32, problem: TransformProblem) -> Result<(), SceneError> {
    if value.abs() <= limit {
        Ok(())
    } else {
        Err(SceneError::InvalidTransform(problem))
    }
}

fn edge_in_range(value: f32) -> bool {
    // MAX_EDGE fits in an f32 exactly.
    (1.0..=16_384.0).contains(&value)
}

/// Check the transform of an item that is not a group.
pub(crate) fn transform(transform: &Transform) -> Result<(), SceneError> {
    let Transform {
        position,
        scale,
        rotation_deg,
        crop,
        bounds,
        alignment: _,
    } = transform;
    finite(&[position.x, position.y, scale.x, scale.y, *rotation_deg])?;
    within(position.x, MAX_POSITION, TransformProblem::Position)?;
    within(position.y, MAX_POSITION, TransformProblem::Position)?;
    within(scale.x, MAX_SCALE, TransformProblem::Scale)?;
    within(scale.y, MAX_SCALE, TransformProblem::Scale)?;
    within(*rotation_deg, MAX_ROTATION_DEG, TransformProblem::Rotation)?;
    if [crop.left, crop.top, crop.right, crop.bottom]
        .into_iter()
        .any(|edge| edge > MAX_EDGE)
    {
        return Err(SceneError::InvalidTransform(TransformProblem::Crop));
    }
    if let Some(bounds) = bounds {
        let Vec2 { x, y } = bounds.size;
        finite(&[x, y])?;
        if !edge_in_range(x) || !edge_in_range(y) {
            return Err(SceneError::InvalidTransform(TransformProblem::Bounds));
        }
    }
    Ok(())
}

/// Check the transform of a group: the item rules, plus no crop, no bounds
/// and a top-left anchor.
pub(crate) fn group_transform(value: &Transform) -> Result<(), SceneError> {
    transform(value)?;
    if !value.crop.is_none() || value.bounds.is_some() || value.alignment != Alignment::TopLeft {
        return Err(SceneError::InvalidTransform(TransformProblem::Group));
    }
    Ok(())
}

fn size_in_range(size: Size) -> bool {
    (1..=MAX_EDGE).contains(&size.width) && (1..=MAX_EDGE).contains(&size.height)
}

fn video_mode(mode: VideoModeChoice) -> Result<(), SourceProblem> {
    let rate = mode.frame_rate;
    let rate_ok =
        rate.is_valid() && u64::from(rate.num) <= u64::from(MAX_DEVICE_FPS) * u64::from(rate.den);
    if rate_ok && size_in_range(Size::new(mode.width, mode.height)) {
        Ok(())
    } else {
        Err(SourceProblem::VideoMode)
    }
}

fn capture_target(target: Option<&CaptureTarget>) -> Result<(), SourceProblem> {
    let Some(target) = target else {
        return Ok(());
    };
    if target.key.is_empty() {
        return Err(SourceProblem::CaptureKeyEmpty);
    }
    if target.key.len() > MAX_CAPTURE_KEY_BYTES {
        return Err(SourceProblem::CaptureKeyTooLong);
    }
    if target.label.len() > MAX_CAPTURE_LABEL_BYTES {
        return Err(SourceProblem::CaptureLabelTooLong);
    }
    if target
        .key
        .chars()
        .chain(target.label.chars())
        .any(char::is_control)
    {
        return Err(SourceProblem::CaptureControlCharacter);
    }
    Ok(())
}

fn image_path(file: &str) -> Result<(), SourceProblem> {
    if file.is_empty() {
        Err(SourceProblem::PathEmpty)
    } else if file.len() > MAX_PATH_BYTES {
        Err(SourceProblem::PathTooLong)
    } else if file.chars().any(char::is_control) {
        Err(SourceProblem::PathControlCharacter)
    } else {
        Ok(())
    }
}

fn slideshow(show: &Slideshow) -> Result<(), SourceProblem> {
    match &show.slides {
        Slides::Files(files) => {
            if files.len() > MAX_SLIDES {
                return Err(SourceProblem::SlideCount);
            }
            files.iter().try_for_each(|file| image_path(file))?;
        }
        Slides::Folder(folder) => image_path(folder)?,
    }
    if show.timing_is_valid() {
        Ok(())
    } else {
        Err(SourceProblem::SlideTiming)
    }
}

/// Check the settings of a source.
pub(crate) fn source_kind(kind: &SourceKind) -> Result<(), SceneError> {
    let checked = match kind {
        SourceKind::Display { target, .. } | SourceKind::Window { target, .. } => {
            capture_target(target.as_ref())
        }
        SourceKind::VideoDevice { device, mode } => {
            capture_target(device.as_ref()).and_then(|()| mode.map_or(Ok(()), video_mode))
        }
        SourceKind::Plugin { plugin, settings } => capture_target(plugin.as_ref()).and_then(|()| {
            if may_be_kept(settings) {
                Ok(())
            } else {
                Err(SourceProblem::PluginSettings)
            }
        }),
        SourceKind::Image { file } => file.as_deref().map_or(Ok(()), image_path),
        SourceKind::Slideshow(show) => slideshow(show),
        SourceKind::VideoFile(video) => video.file.as_deref().map_or(Ok(()), image_path),
        SourceKind::AudioFile(audio) => audio.file.as_deref().map_or(Ok(()), image_path),
        SourceKind::Network(network) => match network.address.as_deref().map(network_address) {
            Some(Err(problem)) => Err(SourceProblem::NetworkAddress(problem)),
            Some(Ok(_)) | None => Ok(()),
        },
        SourceKind::MediaPlaylist(playlist) => {
            if playlist.files.len() > MAX_PLAYLIST_FILES {
                Err(SourceProblem::PlaylistCount)
            } else {
                playlist.files.iter().try_for_each(|file| image_path(file))
            }
        }
        SourceKind::ChatWidget(widget) => widget
            .problem()
            .map_or(Ok(()), |problem| Err(SourceProblem::ChatWidget(problem))),
        SourceKind::AlertWidget(widget) => widget
            .problem()
            .map_or(Ok(()), |problem| Err(SourceProblem::AlertWidget(problem))),
        SourceKind::Browser(browser) => browser
            .problem()
            .map_or(Ok(()), |problem| Err(SourceProblem::Browser(problem))),
        SourceKind::Color { size, .. } => {
            if size_in_range(*size) {
                Ok(())
            } else {
                Err(SourceProblem::Size)
            }
        }
        SourceKind::Text {
            text,
            size_px,
            outline,
            ..
        } => {
            if text.chars().count() > MAX_TEXT_CHARS {
                Err(SourceProblem::TextTooLong)
            } else if text.chars().any(|c| c.is_control() && c != '\n') {
                Err(SourceProblem::TextControlCharacter)
            } else if !(1..=MAX_TEXT_SIZE_PX).contains(size_px) {
                Err(SourceProblem::TextSize)
            } else if outline
                .is_some_and(|line| !(1..=MAX_TEXT_OUTLINE_PX).contains(&line.width_px))
            {
                Err(SourceProblem::TextOutline)
            } else {
                Ok(())
            }
        }
    };
    checked.map_err(SceneError::InvalidSource)
}

/// Check the region of a source of `kind` (ADR-0196).
pub(crate) fn source_region(
    kind: &SourceKind,
    region: Option<SourceRegion>,
) -> Result<(), SceneError> {
    let Some(region) = region else {
        return Ok(());
    };
    if !matches!(kind, SourceKind::Display { .. }) {
        return Err(SceneError::InvalidSource(SourceProblem::RegionNotDisplay));
    }
    match region.problem() {
        None => Ok(()),
        Some(_) => Err(SceneError::InvalidSource(SourceProblem::Region)),
    }
}

/// Check a source on its own.
pub(crate) fn source(source: &Source) -> Result<(), SceneError> {
    stored_name(&source.name)?;
    source_kind(&source.kind)?;
    source_region(&source.kind, source.region)
}

/// What the item checks need to know about the rest of the collection.
struct Context<'a> {
    sources: &'a HashSet<SourceId>,
    scenes: &'a HashSet<SceneId>,
}

fn effect_range(
    value: f32,
    range: std::ops::RangeInclusive<f32>,
    problem: EffectProblem,
) -> Result<(), EffectProblem> {
    if !value.is_finite() {
        Err(EffectProblem::NotFinite)
    } else if range.contains(&value) {
        Ok(())
    } else {
        Err(problem)
    }
}

fn color_correction(value: &ColorCorrection) -> Result<(), EffectProblem> {
    effect_range(value.brightness, -1.0..=1.0, EffectProblem::Brightness)?;
    effect_range(value.contrast, 0.0..=4.0, EffectProblem::Contrast)?;
    effect_range(value.saturation, 0.0..=4.0, EffectProblem::Saturation)?;
    effect_range(value.gamma, 0.1..=10.0, EffectProblem::Gamma)?;
    effect_range(
        value.hue_shift_degrees,
        -180.0..=180.0,
        EffectProblem::HueShift,
    )?;
    effect_range(value.opacity, 0.0..=1.0, EffectProblem::Opacity)
}

fn chroma_key(value: &ChromaKey) -> Result<(), EffectProblem> {
    effect_range(value.similarity, 0.0..=1.0, EffectProblem::Similarity)?;
    effect_range(value.smoothness, 0.0..=1.0, EffectProblem::Smoothness)?;
    effect_range(value.spill, 0.0..=1.0, EffectProblem::Spill)
}

fn filter(value: &SourceFilter) -> Result<(), EffectProblem> {
    match value {
        SourceFilter::ColorCorrection(correction) => color_correction(correction),
        SourceFilter::ChromaKey(key) => chroma_key(key),
        // An identifier is valid once made.
        SourceFilter::Plugin(made) if may_be_kept(&made.settings) => Ok(()),
        SourceFilter::Plugin(_) => Err(EffectProblem::PluginSettings),
        SourceFilter::ImageMask(mask) => {
            mask.file
                .as_deref()
                .map_or(Ok(()), |file| match image_path(file) {
                    Ok(()) => Ok(()),
                    Err(SourceProblem::PathEmpty) => Err(EffectProblem::MaskPathEmpty),
                    Err(SourceProblem::PathTooLong) => Err(EffectProblem::MaskPathTooLong),
                    Err(_) => Err(EffectProblem::MaskPathControlCharacter),
                })
        }
    }
}

impl SourceFilter {
    /// Whether its parameters are in their ranges.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        filter(self).is_ok()
    }
}

/// Check a filter chain, as an item showing a source may hold it.
pub(crate) fn filters(chain: &[SourceFilter]) -> Result<(), SceneError> {
    if chain.len() > MAX_FILTERS {
        return Err(SceneError::InvalidEffect(EffectProblem::TooManyFilters));
    }
    chain
        .iter()
        .try_for_each(filter)
        .map_err(SceneError::InvalidEffect)
}

/// Check the opacity of an item.
pub(crate) fn opacity(value: f32) -> Result<(), SceneError> {
    effect_range(value, 0.0..=1.0, EffectProblem::Opacity).map_err(SceneError::InvalidEffect)
}

/// Check the blend mode, filters, scale filter and opacity of `item`: any
/// valid chain on an item showing a source; Normal, no filter, Automatic and
/// opaque on a group or a nested scene; no switch past the chain on any item.
pub(crate) fn effects(item: &SceneItem) -> Result<(), SceneError> {
    if !item.disabled_filters.fits(item.filters.len()) {
        return Err(SceneError::InvalidEffect(EffectProblem::SwitchPastChain));
    }
    opacity(item.opacity)?;
    if let Some(line) = &item.timeline {
        timeline::check(line, &item.content).map_err(SceneError::InvalidTimeline)?;
    }
    match item.content {
        ItemContent::Source(_) => filters(&item.filters),
        ItemContent::Scene(_) | ItemContent::Group(_) => {
            if item.blend == BlendMode::Normal
                && item.opacity >= 1.0
                && item.filters.is_empty()
                && item.scale_filter == ScaleFilter::Automatic
                && !item.blurred_background
            {
                Ok(())
            } else {
                Err(SceneError::InvalidEffect(EffectProblem::NotASource))
            }
        }
    }
}

fn item(item: &SceneItem, in_group: bool, context: &Context<'_>) -> Result<(), SceneError> {
    if let Some(name) = &item.name {
        stored_name(name)?;
    }
    effects(item)?;
    match &item.content {
        ItemContent::Source(id) => {
            transform(&item.transform)?;
            if !context.sources.contains(id) {
                return Err(SceneError::UnknownSource(*id));
            }
        }
        ItemContent::Scene(id) => {
            transform(&item.transform)?;
            if !context.scenes.contains(id) {
                return Err(SceneError::UnknownScene(*id));
            }
        }
        ItemContent::Group(members) => {
            if in_group {
                return Err(SceneError::GroupInGroup);
            }
            group_transform(&item.transform)?;
            for member in members {
                self::item(member, true, context)?;
            }
        }
    }
    Ok(())
}

/// The lists of items `scene` holds: the PC canvas's, and the Mobile
/// canvas's when it has its own.
fn lists(scene: &Scene) -> impl Iterator<Item = &[SceneItem]> {
    std::iter::once(scene.items.as_slice()).chain(scene.mobile_items.as_deref())
}

/// Check every invariant of a collection made of these parts.
pub(crate) fn collection(
    name: &str,
    sources: &[Source],
    scenes: &[&Scene],
) -> Result<(), SceneError> {
    stored_name(name)?;
    if scenes.len() > MAX_SCENES {
        return Err(SceneError::TooMany(Limit::Scenes));
    }
    if sources.len() > MAX_SOURCES {
        return Err(SceneError::TooMany(Limit::Sources));
    }
    let mut total = 0usize;
    for scene in scenes {
        // Each canvas has its own limit; the collection's counts both.
        for items in lists(scene) {
            let count = walk(items).count();
            if count > MAX_ITEMS_PER_SCENE {
                return Err(SceneError::TooMany(Limit::ItemsInScene));
            }
            total += count;
        }
    }
    if total > MAX_ITEMS {
        return Err(SceneError::TooMany(Limit::Items));
    }

    let mut ids = HashSet::with_capacity(sources.len() + scenes.len() + total);
    let mut unique = |id: u64| {
        if ids.insert(id) {
            Ok(())
        } else {
            Err(SceneError::DuplicateId(id))
        }
    };
    for source in sources {
        unique(source.id.get())?;
    }
    for scene in scenes {
        unique(scene.id.get())?;
        for item in scene.walk() {
            unique(item.id.get())?;
        }
    }

    for source in sources {
        self::source(source)?;
    }
    let source_ids: HashSet<SourceId> = sources.iter().map(|source| source.id).collect();
    let scene_ids: HashSet<SceneId> = scenes.iter().map(|scene| scene.id).collect();
    let context = Context {
        sources: &source_ids,
        scenes: &scene_ids,
    };
    for scene in scenes {
        stored_name(&scene.name)?;
        for root in lists(scene).flatten() {
            item(root, false, &context)?;
        }
    }
    nesting(scenes, None)
}

/// Check that nested scenes form no cycle and are at most
/// [`MAX_NESTING_DEPTH`] levels deep, with `extra` (a host and the scene
/// it would place) added to the graph. Every referenced scene must exist.
pub(crate) fn nesting(
    scenes: &[&Scene],
    extra: Option<(SceneId, SceneId)>,
) -> Result<(), SceneError> {
    let index: HashMap<SceneId, usize> = scenes
        .iter()
        .enumerate()
        .map(|(position, scene)| (scene.id, position))
        .collect();
    let lookup = |id: SceneId| index.get(&id).copied().ok_or(SceneError::UnknownScene(id));
    let mut edges: Vec<Vec<usize>> = Vec::with_capacity(scenes.len());
    for scene in scenes {
        let mut targets = Vec::new();
        for nested in scene.nested_scenes() {
            let target = lookup(nested)?;
            if !targets.contains(&target) {
                targets.push(target);
            }
        }
        edges.push(targets);
    }
    if let Some((host, nested)) = extra {
        let host = lookup(host)?;
        let nested = lookup(nested)?;
        if !edges[host].contains(&nested) {
            edges[host].push(nested);
        }
    }
    heights(&edges).map(|_| ())
}

/// Longest chain of edges below each node of a graph, refusing cycles
/// and chains longer than [`MAX_NESTING_DEPTH`]. Iterative, so a long
/// chain in a hand-edited file cannot overflow the stack.
fn heights(edges: &[Vec<usize>]) -> Result<Vec<usize>, SceneError> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum State {
        New,
        Open,
        Done,
    }
    let mut state = vec![State::New; edges.len()];
    let mut height = vec![0usize; edges.len()];
    for start in 0..edges.len() {
        if state[start] != State::New {
            continue;
        }
        state[start] = State::Open;
        let mut stack = vec![(start, 0usize)];
        while let Some(top) = stack.last_mut() {
            let node = top.0;
            if let Some(&child) = edges[node].get(top.1) {
                top.1 += 1;
                match state[child] {
                    State::Open => return Err(SceneError::Cycle),
                    State::Done => {}
                    State::New => {
                        state[child] = State::Open;
                        stack.push((child, 0));
                    }
                }
            } else {
                let below = edges[node]
                    .iter()
                    .map(|&child| height[child] + 1)
                    .max()
                    .unwrap_or(0);
                if below > MAX_NESTING_DEPTH {
                    return Err(SceneError::NestingTooDeep);
                }
                height[node] = below;
                state[node] = State::Done;
                stack.pop();
            }
        }
    }
    Ok(height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_trimmed_and_checked() {
        assert_eq!(normalize_name("  Intro \t").as_deref(), Ok("Intro"));
        assert_eq!(normalize_name("   "), Err(NameProblem::Empty));
        assert_eq!(
            normalize_name("a\u{7}b"),
            Err(NameProblem::ControlCharacter)
        );
        assert_eq!(
            normalize_name(&"é".repeat(100)).map(|n| n.chars().count()),
            Ok(100)
        );
        assert_eq!(normalize_name(&"é".repeat(101)), Err(NameProblem::TooLong));
        assert_eq!(
            stored_name(" Intro"),
            Err(SceneError::InvalidName(NameProblem::Untrimmed))
        );
    }

    #[test]
    fn heights_refuse_cycles_and_deep_chains() {
        assert_eq!(heights(&[vec![1], vec![2], vec![]]), Ok(vec![2, 1, 0]));
        assert_eq!(heights(&[vec![1], vec![0]]), Err(SceneError::Cycle));
        assert_eq!(heights(&[vec![0]]), Err(SceneError::Cycle));
        let chain = |length: usize| -> Vec<Vec<usize>> {
            (0..=length)
                .map(|node| {
                    if node < length {
                        vec![node + 1]
                    } else {
                        vec![]
                    }
                })
                .collect()
        };
        assert!(heights(&chain(MAX_NESTING_DEPTH)).is_ok());
        assert_eq!(
            heights(&chain(MAX_NESTING_DEPTH + 1)),
            Err(SceneError::NestingTooDeep)
        );
    }

    #[test]
    fn transforms_must_be_finite_and_in_range() {
        let ok = Transform::IDENTITY;
        assert!(transform(&ok).is_ok());
        let cases = [
            (
                Transform {
                    rotation_deg: f32::NAN,
                    ..ok
                },
                TransformProblem::NotFinite,
            ),
            (
                Transform {
                    position: Vec2::new(f32::INFINITY, 0.0),
                    ..ok
                },
                TransformProblem::NotFinite,
            ),
            (
                Transform {
                    position: Vec2::new(0.0, -100_001.0),
                    ..ok
                },
                TransformProblem::Position,
            ),
            (
                Transform {
                    scale: Vec2::new(1000.5, 1.0),
                    ..ok
                },
                TransformProblem::Scale,
            ),
            (
                Transform {
                    rotation_deg: -3601.0,
                    ..ok
                },
                TransformProblem::Rotation,
            ),
        ];
        for (value, problem) in cases {
            assert_eq!(
                transform(&value),
                Err(SceneError::InvalidTransform(problem))
            );
        }
    }

    #[test]
    fn errors_never_print_user_content() {
        let secret = "My secret window title";
        for error in [
            SceneError::InvalidName(NameProblem::TooLong),
            SceneError::InvalidSource(SourceProblem::CaptureLabelTooLong),
            SceneError::DuplicateSceneName,
        ] {
            assert!(!error.to_string().contains(secret));
        }
        let domain: DomainError = SceneError::UnknownScene(SceneId::from_raw(4)).into();
        assert_eq!(
            domain,
            DomainError::NotFound("scene 4 does not exist".into())
        );
    }
}
