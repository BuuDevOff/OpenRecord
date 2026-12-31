//! Blend modes and source filters of scene items (ADR-0127).
//!
//! An item that shows a source may mix with what lies under it in one of
//! four [`BlendMode`]s (ADR-0103) and pass its source through a chain of
//! [`SourceFilter`]s before it is drawn: colour correction, chroma key and
//! image mask, in the order listed. The filters of plugins come before
//! them, in their own order, wherever they stand in the chain (ADR-0451). Groups and nested scenes keep
//! [`BlendMode::Normal`] and no filter: the render list is flat, with no
//! intermediate canvas a group could be blended or filtered as one.
//!
//! The parameters are plain values with the ranges the compositor accepts
//! (`crates/compositor/src/filters`), checked by the collection like every
//! other invariant, so the compositor never refuses the parameters of a
//! valid document.
//!
//! A filter of a chain may be switched off ([`DisabledFilters`],
//! ADR-0144): it keeps its place and its parameters but is left out of
//! the render list's effects, so switching it back on restores it as it
//! was.

use std::fmt;

use crate::plugin::settings::{SettingValues, MAX_SETTINGS};
use crate::plugin::PluginId;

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
    /// How much of the item shows through this filter, 0 (nothing) to 1.
    /// Not a matter of colour: the whole layer is drawn at this opacity
    /// times that of the item ([`LayerEffects::opacity`]).
    pub opacity: f32,
}

impl Default for ColorCorrection {
    fn default() -> Self {
        Self {
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            gamma: 1.0,
            hue_shift_degrees: 0.0,
            opacity: 1.0,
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

/// The filter a plugin makes, as one item has it: two items with the same
/// plugin each keep their own values (ADR-0467).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginFilter {
    /// The plugin that makes it.
    pub plugin: PluginId,
    /// What the user set, by key. One that is not set has its first value.
    pub settings: SettingValues,
    /// Whether its source is hidden while it cannot run, as its plugin last
    /// said for these settings: what is known once the plugin is gone.
    pub hides: bool,
}

impl PluginFilter {
    /// The filter of `plugin` with nothing set.
    #[must_use]
    pub const fn new(plugin: PluginId) -> Self {
        Self {
            plugin,
            settings: SettingValues::new(),
            hides: false,
        }
    }

    /// Set `key` to `value`. When they become too many, those `known` does
    /// not say its plugin has go: a plugin that changed its settings does
    /// not keep the user from setting the new ones.
    pub fn set(&mut self, key: String, value: String, known: impl Fn(&str) -> bool) {
        self.settings.insert(key, value);
        if self.settings.len() > MAX_SETTINGS {
            self.settings.retain(|key, _| known(key));
        }
    }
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
    /// The filter a plugin makes: a program's (ADR-0451) or an effect on the
    /// graphics card (ADR-0455). It keeps its place when the plugin is not
    /// installed, and does nothing then.
    Plugin(PluginFilter),
}

/// Which filters of an item's chain are switched off: one bit per
/// filter, bit `i` for the filter at index `i` (ADR-0144). A chain holds
/// at most [`MAX_FILTERS`](super::limits::MAX_FILTERS) filters, so 16 bits
/// cover it. [`Default`] switches every filter on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct DisabledFilters(u16);

const _: () = assert!(super::limits::MAX_FILTERS <= u16::BITS as usize);

impl DisabledFilters {
    /// Every filter on.
    pub const NONE: Self = Self(0);

    /// The switches from their bits: bit `i` set switches the filter at
    /// index `i` off.
    #[must_use]
    pub const fn from_bits(bits: u16) -> Self {
        Self(bits)
    }

    /// The bits: bit `i` set when the filter at index `i` is off.
    #[must_use]
    pub const fn bits(self) -> u16 {
        self.0
    }

    /// Whether every filter is on.
    #[must_use]
    pub const fn is_none(self) -> bool {
        self.0 == 0
    }

    /// Whether the filter at `index` is off. An index past 15 is always
    /// on.
    #[must_use]
    pub const fn contains(self, index: usize) -> bool {
        index < u16::BITS as usize && self.0 & (1 << index) != 0
    }

    /// The switches with the filter at `index` off (`disabled`) or on. An
    /// index past 15 changes nothing.
    #[must_use]
    pub const fn with(self, index: usize, disabled: bool) -> Self {
        if index >= u16::BITS as usize {
            return self;
        }
        let bit = 1 << index;
        Self(if disabled {
            self.0 | bit
        } else {
            self.0 & !bit
        })
    }

    /// The switches once the filter at `index` is inserted, switched on:
    /// the filters from `index` on move up by one. A filter pushed past
    /// index 15 loses its switch.
    #[must_use]
    pub const fn inserted(self, index: usize) -> Self {
        if index >= u16::BITS as usize {
            return self;
        }
        let below = self.0 & low_bits(index);
        let above = (self.0 & !low_bits(index)) << 1;
        Self(below | above)
    }

    /// The switches once the filter at `index` is taken out: the filters
    /// past it move down by one.
    #[must_use]
    pub const fn removed(self, index: usize) -> Self {
        if index >= u16::BITS as usize {
            return self;
        }
        let below = self.0 & low_bits(index);
        let above = (self.0 & !low_bits(index + 1)) >> 1;
        Self(below | above)
    }

    /// The switches once the filter at `from` is taken out and put back
    /// at `to`, counted after it was taken out, as with
    /// `Vec::remove` then `Vec::insert`.
    #[must_use]
    pub const fn moved(self, from: usize, to: usize) -> Self {
        let off = self.contains(from);
        self.removed(from).inserted(to).with(to, off)
    }

    /// Whether every switched-off filter is one of `len` filters.
    #[must_use]
    pub const fn fits(self, len: usize) -> bool {
        len >= u16::BITS as usize || self.0 & !low_bits(len) == 0
    }
}

/// The bits under `count`: `count` ones from bit 0.
const fn low_bits(count: usize) -> u16 {
    if count >= u16::BITS as usize {
        u16::MAX
    } else {
        (1 << count) - 1
    }
}

/// Why a blend mode or a filter was refused. Messages never repeat a
/// path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectProblem {
    /// A group or a nested scene has a blend mode other than Normal, a
    /// filter or an opacity under 1.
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
    /// The opacity is outside 0 to 1.
    Opacity,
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
    /// A filter past the end of the chain is switched off (ADR-0144).
    SwitchPastChain,
    /// The settings of a plugin's filter are too many, or one is not a key
    /// or a value a plugin can have (ADR-0467).
    PluginSettings,
}

impl fmt::Display for EffectProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotASource => {
                "only an item showing a source has a blend mode, filters, a scale filter or an \
                 opacity"
            }
            Self::TooManyFilters => "an item has more than 16 filters",
            Self::NotFinite => "a filter value is not a finite number",
            Self::Brightness => "the brightness is outside -1 to 1",
            Self::Contrast => "the contrast is outside 0 to 4",
            Self::Saturation => "the saturation is outside 0 to 4",
            Self::Gamma => "the gamma is outside 0.1 to 10",
            Self::HueShift => "the hue shift is outside -180 to 180 degrees",
            Self::Opacity => "the opacity is outside 0 to 1",
            Self::Similarity => "the key similarity is outside 0 to 1",
            Self::Smoothness => "the key smoothness is outside 0 to 1",
            Self::Spill => "the spill reduction is outside 0 to 1",
            Self::MaskPathEmpty => "the mask path is empty",
            Self::MaskPathTooLong => "the mask path is longer than 4096 bytes",
            Self::MaskPathControlCharacter => "the mask path contains a control character",
            Self::SwitchPastChain => "a filter past the end of the chain is switched off",
            Self::PluginSettings => "the settings of a plugin's filter are not valid",
        })
    }
}

/// The blend mode, filters and opacity of one layer of a render list.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerEffects {
    /// How the layer is mixed with the layers under it.
    pub blend: BlendMode,
    /// Filters applied to the layer's source, in order, before it is
    /// drawn; empty for none. Filters switched off are left out.
    pub filters: Vec<SourceFilter>,
    /// The opacity of the item, 0 to 1, without that of its filters.
    pub item_opacity: f32,
}

impl Default for LayerEffects {
    /// Normal, no filter, opaque.
    fn default() -> Self {
        Self {
            blend: BlendMode::Normal,
            filters: Vec::new(),
            item_opacity: 1.0,
        }
    }
}

impl LayerEffects {
    /// Whether the layer is drawn as plain source over: Normal, no filter,
    /// opaque.
    #[must_use]
    pub fn is_plain(&self) -> bool {
        self.blend == BlendMode::Normal && self.filters.is_empty() && self.item_opacity >= 1.0
    }

    /// The plugins that filter the layer's source, in order.
    pub fn plugins(&self) -> impl Iterator<Item = &PluginId> {
        self.filters.iter().filter_map(|filter| match filter {
            SourceFilter::Plugin(filter) => Some(&filter.plugin),
            _ => None,
        })
    }

    /// The opacity the layer is drawn at, 0 to 1: that of its item times
    /// that of every colour correction of its chain.
    #[must_use]
    pub fn opacity(&self) -> f32 {
        self.filters
            .iter()
            .map(|filter| match filter {
                SourceFilter::ColorCorrection(correction) => correction.opacity,
                SourceFilter::ChromaKey(_)
                | SourceFilter::ImageMask(_)
                | SourceFilter::Plugin(_) => 1.0,
            })
            .fold(self.item_opacity, |all, one| all * one)
    }
}

#[cfg(test)]
mod tests;
