//! Blend modes and source filters of scene items (ADR-0127).
//!
//! An item that shows a source may mix with what lies under it in one of
//! four [`BlendMode`]s (ADR-0103) and pass its source through a chain of
//! [`SourceFilter`]s before it is drawn: colour correction, chroma key and
//! image mask, in the order listed. Groups and nested scenes keep
//! [`BlendMode::Normal`] and no filter: the render list is flat, with no
//! intermediate canvas a group could be blended or filtered as one.
//!
//! The parameters are plain values with the ranges the compositor accepts
//! (`crates/compositor/src/filters`), checked by the collection like every
//! other invariant, so the compositor never refuses the parameters of a
//! valid document.

use std::fmt;

/// How an item is mixed with the items under it (ADR-0103).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BlendMode {
    /// The item covers what lies under it by its alpha.
    #[default]
    Normal,
    /// The item's colour is added to what lies under it (linear dodge).
    Additive,
    /// What lies under the item is multiplied by its colour: white keeps
    /// it, black makes it black.
    Multiply,
    /// The inverse of multiplying the inverses: black keeps what lies
    /// under the item, white makes it white.
    Screen,
}

impl BlendMode {
    /// Every mode.
    pub const ALL: [Self; 4] = [Self::Normal, Self::Additive, Self::Multiply, Self::Screen];
}

/// Colour correction. [`Default`] changes nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorCorrection {
    /// Added to every channel, −1 to 1.
    pub brightness: f32,
    /// Multiplies the distance from mid-gray, 0 (flat gray) to 4.
    pub contrast: f32,
    /// 0 (luma only) to 4; 1 keeps the colours.
    pub saturation: f32,
    /// 0.1 to 10; the channels are raised to `1 / gamma`.
    pub gamma: f32,
    /// Hue rotation in degrees, −180 to 180.
    pub hue_shift_degrees: f32,
}

impl Default for ColorCorrection {
    fn default() -> Self {
        Self {
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            gamma: 1.0,
            hue_shift_degrees: 0.0,
        }
    }
}

/// Chroma key: pixels near a key colour become transparent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChromaKey {
    /// The key colour: R', G', B' codes.
    pub key: [u8; 3],
    /// Colour-difference distance at or below which pixels are removed,
    /// 0 to 1.
    pub similarity: f32,
    /// Width of the soft edge past `similarity`, 0 (hard) to 1.
    pub smoothness: f32,
    /// Fraction of the key's tint removed from the kept pixels, 0 to 1.
    pub spill: f32,
}

impl Default for ChromaKey {
    /// A green screen: pure green, similarity 0.4, smoothness 0.08 and
    /// spill reduction 0.1, as the compositor's default.
    fn default() -> Self {
        Self {
            key: [0, 255, 0],
            similarity: 0.4,
            smoothness: 0.08,
            spill: 0.1,
        }
    }
}

/// Which part of a mask image is the mask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MaskChannel {
    /// The mask's alpha: transparent hides, opaque shows.
    #[default]
    Alpha,
    /// The mask's luma times its alpha: black or transparent hides, white
    /// shows.
    Luma,
}

/// Image mask: a second image, stretched over the source, decides how
/// much of it shows.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct ImageMask {
    /// Path of the mask image, chosen by the user; `None` until one is
    /// chosen, and then the filter does nothing. Same rules as the path of
    /// an image source.
    pub file: Option<String>,
    /// Which part of the image is used.
    pub channel: MaskChannel,
    /// Show where the mask hides, and hide where it shows.
    pub invert: bool,
}

/// One filter of an item's chain.
#[derive(Debug, Clone, PartialEq)]
pub enum SourceFilter {
    /// Colour correction.
    ColorCorrection(ColorCorrection),
    /// Chroma key.
    ChromaKey(ChromaKey),
    /// Image mask.
    ImageMask(ImageMask),
}

/// Why a blend mode or a filter was refused. Messages never repeat a
/// path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectProblem {
    /// A group or a nested scene has a blend mode other than Normal or a
    /// filter.
    NotASource,
    /// More than [`MAX_FILTERS`](super::limits::MAX_FILTERS) filters.
    TooManyFilters,
    /// A parameter is infinite or not a number.
    NotFinite,
    /// The brightness is outside −1 to 1.
    Brightness,
    /// The contrast is outside 0 to 4.
    Contrast,
    /// The saturation is outside 0 to 4.
    Saturation,
    /// The gamma is outside 0.1 to 10.
    Gamma,
    /// The hue shift is outside −180 to 180 degrees.
    HueShift,
    /// The key similarity is outside 0 to 1.
    Similarity,
    /// The key smoothness is outside 0 to 1.
    Smoothness,
    /// The spill reduction is outside 0 to 1.
    Spill,
    /// The mask path is empty.
    MaskPathEmpty,
    /// The mask path is longer than 4096 bytes.
    MaskPathTooLong,
    /// The mask path contains a control character.
    MaskPathControlCharacter,
}

impl fmt::Display for EffectProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotASource => "only an item showing a source has a blend mode or filters",
            Self::TooManyFilters => "an item has more than 16 filters",
            Self::NotFinite => "a filter value is not a finite number",
            Self::Brightness => "the brightness is outside -1 to 1",
            Self::Contrast => "the contrast is outside 0 to 4",
            Self::Saturation => "the saturation is outside 0 to 4",
            Self::Gamma => "the gamma is outside 0.1 to 10",
            Self::HueShift => "the hue shift is outside -180 to 180 degrees",
            Self::Similarity => "the key similarity is outside 0 to 1",
            Self::Smoothness => "the key smoothness is outside 0 to 1",
            Self::Spill => "the spill reduction is outside 0 to 1",
            Self::MaskPathEmpty => "the mask path is empty",
            Self::MaskPathTooLong => "the mask path is longer than 4096 bytes",
            Self::MaskPathControlCharacter => "the mask path contains a control character",
        })
    }
}

/// The blend mode and filters of one layer of a render list.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LayerEffects {
    /// How the layer is mixed with the layers under it.
    pub blend: BlendMode,
    /// Filters applied to the layer's source, in order, before it is
    /// drawn; empty for none.
    pub filters: Vec<SourceFilter>,
}

impl LayerEffects {
    /// Whether the layer is drawn as plain source over: Normal, no filter.
    #[must_use]
    pub fn is_plain(&self) -> bool {
        self.blend == BlendMode::Normal && self.filters.is_empty()
    }
}

#[cfg(test)]
mod tests;
