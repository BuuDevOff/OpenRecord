//! Recordings of one source, one group, one scene or one canvas, beside the
//! main recording (ADR-0465).
//!
//! - [`SourceTarget`] says what such a recording shows. Its identifiers are
//!   those of one scene collection (ADR-0129): whoever keeps a target keeps
//!   which collection it is of.
//! - [`SourceTarget::picture`] gives the scene that shows it alone, in a
//!   collection made for it: one item, with the source it had. The source
//!   keeps its identifier and its settings, so that its capture, its page or
//!   its camera is the one the other canvases show already.
//! - [`SourceVideo`] is how the picture is encoded: size, rate, codec, where
//!   the encoder runs, and its bitrate.

use crate::canvas::{check_frame_rate, check_size, FrameRate, Size};
use crate::ids::{CanvasId, SceneId, SceneItemId, SourceId};
use crate::scene::{
    Alignment, Bounds, BoundsFit, ItemContent, Scene, SceneCollection, SceneItem, Transform, Vec2,
};
use crate::stream::profile::StreamCodec;

#[cfg(test)]
mod tests;

/// The most recordings of sources kept at once. Each may run a pipeline of
/// its own, with its encoder and its taps of the mixer.
pub const MAX_SOURCE_RECORDINGS: usize = 8;

/// The lowest and the highest bitrate one may ask for, in kbit/s.
pub const SOURCE_KBPS: std::ops::RangeInclusive<u32> = 500..=200_000;

/// The scene and the item made to show a target alone. No collection gives
/// these out: it counts up from its largest identifier.
const ALONE: (SceneId, SceneItemId) = (
    SceneId::from_raw(u64::MAX),
    SceneItemId::from_raw(u64::MAX - 1),
);

/// Identifies one recording of a source among those the user keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SourceRecordingId(u64);

impl SourceRecordingId {
    /// Construct an identifier from a raw numeric value.
    #[must_use]
    pub const fn from_raw(value: u64) -> Self {
        Self(value)
    }

    /// The raw numeric value.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// What a recording of a source shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SourceTarget {
    /// What this canvas sends out: its Program, as the main recording of
    /// that canvas gets it.
    Canvas(CanvasId),
    /// This scene, on air or not.
    Scene(SceneId),
    /// A group of a scene, where it stands on the canvas, with nothing
    /// around it.
    Group {
        /// The scene that holds it.
        scene: SceneId,
        /// The group.
        item: SceneItemId,
    },
    /// A source as it is, whole, without a filter.
    Source(SourceId),
    /// A source, whole, with the filters it has at one place of a scene.
    FilteredSource {
        /// The scene that holds it.
        scene: SceneId,
        /// The item whose filters it gets.
        item: SceneItemId,
    },
}

impl SourceTarget {
    /// Whether it names something of a scene collection; a canvas does not.
    #[must_use]
    pub const fn is_of_a_collection(self) -> bool {
        !matches!(self, Self::Canvas(_))
    }

    /// The name the user gave what it shows in `collection`, or `None` when
    /// it is not there any more, and for a canvas.
    #[must_use]
    pub fn name_in(self, collection: &SceneCollection) -> Option<&str> {
        match self {
            Self::Canvas(_) => None,
            Self::Scene(scene) => Some(collection.scene(scene)?.name.as_str()),
            Self::Source(source) => Some(collection.source(source)?.name.as_str()),
            Self::Group { scene, item } => {
                let item = collection
                    .item(scene, item)
                    .filter(|item| item.is_group())?;
                item.name.as_deref().or(Some(""))
            }
            Self::FilteredSource { scene, item } => {
                let item = collection.item(scene, item)?;
                let ItemContent::Source(source) = item.content else {
                    return None;
                };
                Some(collection.source(source)?.name.as_str())
            }
        }
    }

    /// The scene that shows it alone on a stage of `stage`, and the
    /// collection it is one of; `None` when `collection` does not have it any
    /// more, and for a canvas, which shows its Program.
    ///
    /// A scene is shown as it is. A group keeps its place on the canvas. A
    /// source is as large as the stage lets it be whole, in its middle:
    /// where the scene puts it, how much of it shows and how it is mixed
    /// belong to the scene. What is hidden in the scene is shown here.
    #[must_use]
    pub fn picture(
        self,
        collection: &SceneCollection,
        stage: Size,
    ) -> Option<(SceneId, SceneCollection)> {
        let item = match self {
            Self::Canvas(_) => return None,
            Self::Scene(scene) => {
                collection.scene(scene)?;
                return Some((scene, collection.clone()));
            }
            Self::Group { scene, item } => SceneItem {
                visible: true,
                ..collection
                    .item(scene, item)
                    .filter(|item| item.is_group())?
                    .clone()
            },
            Self::Source(source) => {
                collection.source(source)?;
                whole(SceneItem::new(ALONE.1, ItemContent::Source(source)), stage)
            }
            Self::FilteredSource { scene, item } => {
                let item = collection.item(scene, item)?;
                if !matches!(item.content, ItemContent::Source(_)) {
                    return None;
                }
                whole(
                    SceneItem {
                        filters: item.filters.clone(),
                        disabled_filters: item.disabled_filters,
                        scale_filter: item.scale_filter,
                        ..SceneItem::new(item.id, item.content.clone())
                    },
                    stage,
                )
            }
        };
        alone(collection, item)
    }
}

/// `item` as large as it goes whole on `stage`, in its middle.
#[allow(clippy::cast_precision_loss)] // a canvas edge is far below 2^24
fn whole(item: SceneItem, stage: Size) -> SceneItem {
    SceneItem {
        transform: Transform {
            bounds: Some(Bounds {
                size: Vec2::new(stage.width as f32, stage.height as f32),
                fit: BoundsFit::Contain,
                align: Alignment::Center,
            }),
            ..Transform::IDENTITY
        },
        ..item
    }
}

/// A collection whose first scene holds `item` alone, with the sources of
/// `collection` and the scenes `item` nests.
fn alone(collection: &SceneCollection, item: SceneItem) -> Option<(SceneId, SceneCollection)> {
    let mut scene = Scene::new(ALONE.0, "Recorded alone");
    scene.items = vec![SceneItem {
        // Of a list that is not here.
        stands_for: None,
        ..item
    }];
    let mut nested: Vec<SceneId> = scene.nested_scenes().collect();
    let mut scenes = vec![scene];
    let mut at = 0;
    while let Some(&id) = nested.get(at) {
        let found = collection.scene(id)?;
        for inner in found.nested_scenes() {
            if !nested.contains(&inner) {
                nested.push(inner);
            }
        }
        if !scenes.iter().any(|scene| scene.id == id) {
            scenes.push(found.clone());
        }
        at += 1;
    }
    let sources = collection.sources().to_vec();
    SceneCollection::from_parts(collection.name().to_owned(), sources, scenes)
        .ok()
        .map(|alone| (ALONE.0, alone))
}

/// Where the encoder of a recording of a source runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum EncoderPlace {
    /// Where the program's runs: the graphics card when it has one.
    #[default]
    Automatic,
    /// The processor, which leaves the encoders of the graphics card to the
    /// other outputs.
    Processor,
}

impl EncoderPlace {
    /// Every place, in the order they are listed.
    pub const ALL: [Self; 2] = [Self::Automatic, Self::Processor];
}

/// How many bits a recording of a source takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum SourceRate {
    /// What the picture needs for the quality recordings have.
    #[default]
    Quality,
    /// This average, in kbit/s.
    Kbps(u32),
}

/// How the picture of a recording of a source is encoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SourceVideo {
    /// Its size.
    pub size: Size,
    /// Its pictures a second.
    pub frame_rate: FrameRate,
    /// Its codec.
    pub codec: StreamCodec,
    /// Where its encoder runs.
    pub encoder: EncoderPlace,
    /// Its bitrate.
    pub rate: SourceRate,
}

impl Default for SourceVideo {
    fn default() -> Self {
        Self {
            size: Size::new(1920, 1080),
            frame_rate: FrameRate::FPS_60,
            codec: StreamCodec::H264,
            encoder: EncoderPlace::Automatic,
            rate: SourceRate::Quality,
        }
    }
}

impl SourceVideo {
    /// Whether every value is one an encoder may be asked for. HEVC is not
    /// made on the processor.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let rate = match self.rate {
            SourceRate::Quality => true,
            SourceRate::Kbps(kbps) => SOURCE_KBPS.contains(&kbps),
        };
        let made = !(self.encoder == EncoderPlace::Processor && self.codec == StreamCodec::Hevc);
        rate && made && check_size(self.size).is_ok() && check_frame_rate(self.frame_rate).is_ok()
    }
}
