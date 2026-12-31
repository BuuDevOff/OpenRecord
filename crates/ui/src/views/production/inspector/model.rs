//! What the source inspector shows of an item, and the values its
//! controls set (ADR-0127, ADR-0144).
//!
//! Each parameter of a filter is a [`Knob`] with the range the scene
//! model accepts, a step for the keys and a readout. The inspector reads
//! an item into [`Shown`] when the item changes, so drawing formats
//! nothing.

use std::ops::RangeInclusive;

use gpui::SharedString;
use openrecord_domain::scene::{
    BlendMode, ChromaKey, ColorCorrection, ImageMask, ItemContent, MaskChannel, SceneCollection,
    SceneItem, SourceFilter,
};

use super::plugin_effects::EffectRow;
use super::plugin_filters::{self, FilterPlugin};
use crate::locale::{current, fill, text, Key};

/// The filters the inspector adds, in the order its Add buttons show
/// them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum FilterKind {
    ColorCorrection,
    ChromaKey,
    ImageMask,
}

impl FilterKind {
    /// Every kind, in the order of the Add buttons.
    pub(super) const ALL: [Self; 3] = [Self::ColorCorrection, Self::ChromaKey, Self::ImageMask];

    /// The kind of `filter`; `None` for one a plugin makes.
    pub(super) const fn of(filter: &SourceFilter) -> Option<Self> {
        match filter {
            SourceFilter::ColorCorrection(_) => Some(Self::ColorCorrection),
            SourceFilter::ChromaKey(_) => Some(Self::ChromaKey),
            SourceFilter::ImageMask(_) => Some(Self::ImageMask),
            SourceFilter::Plugin(_) => None,
        }
    }

    /// The title of a filter of this kind, in the language of the moment.
    pub(super) fn title(self) -> &'static str {
        let key = match self {
            Self::ColorCorrection => Key::InspectorColorCorrection,
            Self::ChromaKey => Key::InspectorChroma,
            Self::ImageMask => Key::InspectorImageMask,
        };
        text(key, current())
    }

    /// The label of the button that adds one, in the language of the
    /// moment.
    pub(super) fn add_label(self) -> &'static str {
        let key = match self {
            Self::ColorCorrection => Key::InspectorAddColorCorrection,
            Self::ChromaKey => Key::InspectorAddChroma,
            Self::ImageMask => Key::InspectorAddImageMask,
        };
        text(key, current())
    }

    /// A new filter of this kind: one that changes nothing for a colour
    /// correction, a green screen for a chroma key, a mask with no image
    /// yet.
    pub(super) fn new_filter(self) -> SourceFilter {
        match self {
            Self::ColorCorrection => SourceFilter::ColorCorrection(ColorCorrection::default()),
            Self::ChromaKey => SourceFilter::ChromaKey(ChromaKey::default()),
            Self::ImageMask => SourceFilter::ImageMask(ImageMask::default()),
        }
    }
}

/// The label of a blend mode, in the language of the moment.
pub(super) fn blend_label(mode: BlendMode) -> &'static str {
    let key = match mode {
        BlendMode::Normal => Key::InspectorBlendNormal,
        BlendMode::Additive => Key::InspectorBlendAdd,
        BlendMode::Multiply => Key::InspectorBlendMultiply,
        BlendMode::Screen => Key::InspectorBlendScreen,
    };
    text(key, current())
}

/// One parameter of a filter, shown as a slider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Knob {
    Brightness,
    Contrast,
    Saturation,
    Gamma,
    HueShift,
    Opacity,
    Similarity,
    Smoothness,
    Spill,
    KeyRed,
    KeyGreen,
    KeyBlue,
}

/// How a value reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unit {
    /// Two decimals with a sign: "+0.25".
    Signed,
    /// Two decimals: "1.20".
    Plain,
    /// Whole degrees with a sign: "+30°".
    Degrees,
    /// A whole percent of 0 to 1: "40 %".
    Share,
    /// A colour code, 0 to 255.
    Code,
}

const CORRECTION: [Knob; 6] = [
    Knob::Brightness,
    Knob::Contrast,
    Knob::Saturation,
    Knob::Gamma,
    Knob::HueShift,
    Knob::Opacity,
];
const KEY: [Knob; 6] = [
    Knob::KeyRed,
    Knob::KeyGreen,
    Knob::KeyBlue,
    Knob::Similarity,
    Knob::Smoothness,
    Knob::Spill,
];

/// Gamma's slider is logarithmic: 1 sits in the middle of 0.1 to 10.
const GAMMA_SPAN: f32 = 100.0;

impl Knob {
    /// The knobs of a filter of `kind`, in the order shown.
    pub(super) const fn of(kind: FilterKind) -> &'static [Self] {
        match kind {
            FilterKind::ColorCorrection => &CORRECTION,
            FilterKind::ChromaKey => &KEY,
            FilterKind::ImageMask => &[],
        }
    }

    /// Its label, in the language of the moment.
    pub(super) fn label(self) -> &'static str {
        text(self.key(), current())
    }

    /// The key of its label.
    const fn key(self) -> Key {
        match self {
            Self::Brightness => Key::InspectorBrightness,
            Self::Contrast => Key::InspectorContrast,
            Self::Saturation => Key::InspectorSaturation,
            Self::Gamma => Key::InspectorGamma,
            Self::HueShift => Key::InspectorHueShift,
            Self::Opacity => Key::InspectorOpacity,
            Self::Similarity => Key::InspectorSimilarity,
            Self::Smoothness => Key::InspectorSmoothness,
            Self::Spill => Key::InspectorSpill,
            Self::KeyRed => Key::InspectorKeyRed,
            Self::KeyGreen => Key::InspectorKeyGreen,
            Self::KeyBlue => Key::InspectorKeyBlue,
        }
    }

    /// The values the scene model accepts (ADR-0127).
    pub(super) const fn range(self) -> RangeInclusive<f32> {
        match self {
            Self::Brightness => -1.0..=1.0,
            Self::Contrast | Self::Saturation => 0.0..=4.0,
            Self::Gamma => 0.1..=10.0,
            Self::HueShift => -180.0..=180.0,
            Self::Opacity | Self::Similarity | Self::Smoothness | Self::Spill => 0.0..=1.0,
            Self::KeyRed | Self::KeyGreen | Self::KeyBlue => 0.0..=255.0,
        }
    }

    const fn unit(self) -> Unit {
        match self {
            Self::Brightness => Unit::Signed,
            Self::Contrast | Self::Saturation | Self::Gamma => Unit::Plain,
            Self::HueShift => Unit::Degrees,
            Self::Opacity | Self::Similarity | Self::Smoothness | Self::Spill => Unit::Share,
            Self::KeyRed | Self::KeyGreen | Self::KeyBlue => Unit::Code,
        }
    }

    /// The smallest change: what Up and Down move by, and what a drag
    /// lands on.
    fn step(self, value: f32) -> f32 {
        match self.unit() {
            Unit::Signed | Unit::Plain if self == Self::Gamma && value >= 1.0 => 0.1,
            Unit::Signed | Unit::Plain | Unit::Share => 0.01,
            Unit::Degrees | Unit::Code => 1.0,
        }
    }

    /// The value of a new filter, which a double click puts back.
    pub(super) fn default_value(self) -> f32 {
        let correction = ColorCorrection::default();
        let key = ChromaKey::default();
        match self {
            Self::Brightness => correction.brightness,
            Self::Contrast => correction.contrast,
            Self::Saturation => correction.saturation,
            Self::Gamma => correction.gamma,
            Self::HueShift => correction.hue_shift_degrees,
            Self::Opacity => correction.opacity,
            Self::Similarity => key.similarity,
            Self::Smoothness => key.smoothness,
            Self::Spill => key.spill,
            Self::KeyRed => f32::from(key.key[0]),
            Self::KeyGreen => f32::from(key.key[1]),
            Self::KeyBlue => f32::from(key.key[2]),
        }
    }

    /// Its value in `filter`, if `filter` has it.
    pub(super) fn get(self, filter: &SourceFilter) -> Option<f32> {
        match (self, filter) {
            (Self::Brightness, SourceFilter::ColorCorrection(c)) => Some(c.brightness),
            (Self::Contrast, SourceFilter::ColorCorrection(c)) => Some(c.contrast),
            (Self::Saturation, SourceFilter::ColorCorrection(c)) => Some(c.saturation),
            (Self::Gamma, SourceFilter::ColorCorrection(c)) => Some(c.gamma),
            (Self::HueShift, SourceFilter::ColorCorrection(c)) => Some(c.hue_shift_degrees),
            (Self::Opacity, SourceFilter::ColorCorrection(c)) => Some(c.opacity),
            (Self::Similarity, SourceFilter::ChromaKey(k)) => Some(k.similarity),
            (Self::Smoothness, SourceFilter::ChromaKey(k)) => Some(k.smoothness),
            (Self::Spill, SourceFilter::ChromaKey(k)) => Some(k.spill),
            (Self::KeyRed, SourceFilter::ChromaKey(k)) => Some(f32::from(k.key[0])),
            (Self::KeyGreen, SourceFilter::ChromaKey(k)) => Some(f32::from(k.key[1])),
            (Self::KeyBlue, SourceFilter::ChromaKey(k)) => Some(f32::from(k.key[2])),
            _ => None,
        }
    }

    /// `filter` with this knob at `value`, clamped to the range; `None`
    /// when `filter` has no such knob.
    pub(super) fn set(self, filter: &SourceFilter, value: f32) -> Option<SourceFilter> {
        let value = self.clamp(value);
        let mut filter = filter.clone();
        match (self, &mut filter) {
            (Self::Brightness, SourceFilter::ColorCorrection(c)) => c.brightness = value,
            (Self::Contrast, SourceFilter::ColorCorrection(c)) => c.contrast = value,
            (Self::Saturation, SourceFilter::ColorCorrection(c)) => c.saturation = value,
            (Self::Gamma, SourceFilter::ColorCorrection(c)) => c.gamma = value,
            (Self::HueShift, SourceFilter::ColorCorrection(c)) => c.hue_shift_degrees = value,
            (Self::Opacity, SourceFilter::ColorCorrection(c)) => c.opacity = value,
            (Self::Similarity, SourceFilter::ChromaKey(k)) => k.similarity = value,
            (Self::Smoothness, SourceFilter::ChromaKey(k)) => k.smoothness = value,
            (Self::Spill, SourceFilter::ChromaKey(k)) => k.spill = value,
            (Self::KeyRed, SourceFilter::ChromaKey(k)) => k.key[0] = code(value),
            (Self::KeyGreen, SourceFilter::ChromaKey(k)) => k.key[1] = code(value),
            (Self::KeyBlue, SourceFilter::ChromaKey(k)) => k.key[2] = code(value),
            _ => return None,
        }
        Some(filter)
    }

    /// `value` inside the range; a value that is not a number becomes the
    /// default.
    fn clamp(self, value: f32) -> f32 {
        if value.is_nan() {
            return self.default_value();
        }
        let range = self.range();
        value.clamp(*range.start(), *range.end())
    }

    /// `value` on the nearest step, inside the range.
    fn snapped(self, value: f32) -> f32 {
        let step = self.step(value.max(0.0));
        self.clamp((value / step).round() * step)
    }

    /// Where `value` sits on the slider, `0..=1`.
    pub(super) fn position(self, value: f32) -> f32 {
        let range = self.range();
        let (low, high) = (*range.start(), *range.end());
        let at = if self == Self::Gamma {
            (value.max(low) / low).ln() / GAMMA_SPAN.ln()
        } else {
            (value - low) / (high - low)
        };
        if at.is_nan() {
            0.0
        } else {
            at.clamp(0.0, 1.0)
        }
    }

    /// The value at `position` on the slider, on a step.
    pub(super) fn value_at(self, position: f32) -> f32 {
        let range = self.range();
        let (low, high) = (*range.start(), *range.end());
        let at = if position.is_nan() {
            0.0
        } else {
            position.clamp(0.0, 1.0)
        };
        let value = if self == Self::Gamma {
            low * GAMMA_SPAN.powf(at)
        } else {
            low + at * (high - low)
        };
        let fine = if self == Self::Gamma {
            0.01
        } else {
            self.step(0.0)
        };
        self.clamp((value / fine).round() * fine)
    }

    /// The value `key` moves `value` to, or `None` for keys a slider does
    /// not take: Up and Right one step, Down and Left one back, the Page
    /// keys ten, Home and End to the ends of the range.
    pub(super) fn value_for_key(self, value: f32, key: &str) -> Option<f32> {
        let range = self.range();
        let (low, high) = (*range.start(), *range.end());
        let up = |steps: u8| {
            let mut next = value;
            for _ in 0..steps {
                next = self.snapped(next + self.step(next));
            }
            next
        };
        let down = |steps: u8| {
            let mut next = value;
            for _ in 0..steps {
                // Going down past 1, gamma takes the finer step at once.
                let step = self.step(next - 0.001);
                next = self.snapped(next - step);
            }
            next
        };
        match key {
            "up" | "right" => Some(up(1)),
            "down" | "left" => Some(down(1)),
            "pageup" => Some(up(10)),
            "pagedown" => Some(down(10)),
            "home" => Some(low),
            "end" => Some(high),
            _ => None,
        }
    }

    /// How `value` reads: "+0.25", "1.20", "+30°", "40 %", "255".
    pub(super) fn readout(self, value: f32) -> SharedString {
        match self.unit() {
            Unit::Signed => {
                let hundredths = (value * 100.0).round();
                if hundredths == 0.0 {
                    SharedString::new_static("0.00")
                } else if hundredths > 0.0 {
                    format!("+{:.2}", hundredths / 100.0).into()
                } else {
                    format!("{:.2}", hundredths / 100.0).into()
                }
            }
            Unit::Plain => format!("{value:.2}").into(),
            Unit::Degrees => {
                let degrees = value.round();
                if degrees > 0.0 {
                    format!("+{degrees:.0}°").into()
                } else if degrees < 0.0 {
                    format!("{degrees:.0}°").into()
                } else {
                    SharedString::new_static("0°")
                }
            }
            Unit::Share => format!("{:.0} %", value * 100.0).into(),
            Unit::Code => format!("{:.0}", value.round()).into(),
        }
    }
}

/// `value`, already in 0 to 255, as a colour code.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped first
fn code(value: f32) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

/// Swatches offered for a chroma key's colour.
pub(super) const SWATCHES: [(Key, [u8; 3]); 3] = [
    (Key::ColourGreen, [0, 255, 0]),
    (Key::ColourBlue, [0, 0, 255]),
    (Key::InspectMagenta, [255, 0, 255]),
];

/// One slider of a filter, as shown.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct KnobRow {
    pub(super) knob: Knob,
    pub(super) value: f32,
    /// Where the value sits on the slider, `0..=1`.
    pub(super) position: f32,
    pub(super) readout: SharedString,
    /// What a screen reader says of it: "Chroma key similarity".
    pub(super) spoken: SharedString,
}

impl KnobRow {
    fn new(knob: Knob, value: f32, spoken: impl Into<SharedString>) -> Self {
        Self {
            knob,
            value,
            position: knob.position(value),
            readout: knob.readout(value),
            spoken: spoken.into(),
        }
    }
}

/// An image mask's settings, as shown.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct MaskRow {
    /// The name of the mask image, without its folder; `None` until one
    /// is chosen.
    pub(super) file_name: Option<SharedString>,
    pub(super) channel: MaskChannel,
    pub(super) invert: bool,
}

/// One filter of the chain, as shown.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct FilterRow {
    /// What it is called: its kind, or the name of its plugin.
    pub(super) title: SharedString,
    /// What is said of the plugin that makes it, if one does.
    pub(super) plugin: Option<SharedString>,
    /// What an effect of a plugin shows (ADR-0467).
    pub(super) effect: Option<EffectRow>,
    pub(super) enabled: bool,
    pub(super) knobs: Vec<KnobRow>,
    /// The key colour of a chroma key.
    pub(super) key: Option<[u8; 3]>,
    pub(super) mask: Option<MaskRow>,
    /// "Chroma key 2 of 3, off".
    pub(super) spoken: SharedString,
}

/// What the inspector shows of an item.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Shown {
    /// The item's name, or its source's.
    pub(super) name: SharedString,
    /// Whether it shows a source: only those take a blend mode or a
    /// filter.
    pub(super) source: bool,
    /// "This source is used in 3 places…", when it is in several.
    pub(super) instances: Option<SharedString>,
    /// The opacity of the item, apart from its filters (ADR-0458).
    pub(super) opacity: KnobRow,
    pub(super) blend: BlendMode,
    pub(super) filters: Vec<FilterRow>,
    /// The chain as stored, for the edits.
    pub(super) chain: Vec<SourceFilter>,
}

/// The file name of `path`, its last part after a slash or a backslash.
pub(super) fn file_name(path: &str) -> SharedString {
    path.rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or(path)
        .to_owned()
        .into()
}

/// In how many places the source of `item` is used, when in several.
fn used_in(collection: &SceneCollection, item: &SceneItem) -> Option<SharedString> {
    let ItemContent::Source(source) = &item.content else {
        return None;
    };
    let count = *collection.source_instances().get(source)?;
    (count > 1).then(|| {
        let count = count.to_string();
        fill(Key::InspectInstances, current(), &[("count", &count)]).into()
    })
}

/// What the inspector shows of `item`, placed in `collection`, in the
/// language of the moment, with the `plugins` that filter pictures once they
/// are read.
pub(super) fn shown(
    collection: &SceneCollection,
    item: &SceneItem,
    plugins: Option<&[FilterPlugin]>,
) -> Shown {
    let language = current();
    let say = |key| text(key, language).to_owned();
    let (fallback, source) = match &item.content {
        ItemContent::Source(id) => (
            collection
                .source(*id)
                .map_or_else(|| say(Key::InspectorSource), |found| found.name.clone()),
            true,
        ),
        ItemContent::Scene(id) => (
            collection
                .scene(*id)
                .map_or_else(|| say(Key::InspectorScene), |found| found.name.clone()),
            false,
        ),
        ItemContent::Group(_) => (say(Key::ScenesGroup), false),
    };
    let count = item.filters.len();
    let filters = item
        .filters
        .iter()
        .enumerate()
        .map(|(index, filter)| {
            let made_by = match filter {
                SourceFilter::Plugin(made) => Some(&made.plugin),
                _ => None,
            };
            let kind = FilterKind::of(filter);
            let title = made_by.map_or_else(
                || SharedString::new_static(kind.map_or("", FilterKind::title)),
                |plugin| plugin_filters::name(plugin, plugins),
            );
            let enabled = !item.disabled_filters.contains(index);
            let knobs = kind
                .map_or(&[][..], Knob::of)
                .iter()
                .filter_map(|&knob| {
                    let value = knob.get(filter)?;
                    let spoken = fill(
                        Key::InspectorKnobName,
                        language,
                        &[("filter", &title), ("knob", &knob.label().to_lowercase())],
                    );
                    Some(KnobRow::new(knob, value, spoken))
                })
                .collect();
            let (key, mask) = match filter {
                SourceFilter::ChromaKey(key) => (Some(key.key), None),
                SourceFilter::ImageMask(mask) => (
                    None,
                    Some(MaskRow {
                        file_name: mask.file.as_deref().map(file_name),
                        channel: mask.channel,
                        invert: mask.invert,
                    }),
                ),
                SourceFilter::ColorCorrection(_) | SourceFilter::Plugin(_) => (None, None),
            };
            FilterRow {
                plugin: made_by.and_then(|plugin| plugin_filters::words(plugin, plugins)),
                effect: None,
                enabled,
                knobs,
                key,
                mask,
                spoken: fill(
                    if enabled {
                        Key::InspectorFilterName
                    } else {
                        Key::InspectorFilterNameOff
                    },
                    language,
                    &[
                        ("filter", &title),
                        ("place", &(index + 1).to_string()),
                        ("count", &count.to_string()),
                    ],
                )
                .into(),
                title,
            }
        })
        .collect();
    Shown {
        name: item.name.clone().unwrap_or(fallback).into(),
        source,
        instances: used_in(collection, item),
        opacity: KnobRow::new(Knob::Opacity, item.opacity, say(Key::InspectItemOpacity)),
        blend: item.blend,
        filters,
        chain: item.filters.clone(),
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::canvas::Size;
    use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
    use openrecord_domain::scene::{DisabledFilters, Scene};
    use openrecord_domain::source::{Source, SourceKind};

    use super::*;

    const ALL: [Knob; 12] = [
        Knob::Brightness,
        Knob::Contrast,
        Knob::Saturation,
        Knob::Gamma,
        Knob::HueShift,
        Knob::Opacity,
        Knob::Similarity,
        Knob::Smoothness,
        Knob::Spill,
        Knob::KeyRed,
        Knob::KeyGreen,
        Knob::KeyBlue,
    ];

    fn sample(kind: FilterKind) -> SourceFilter {
        kind.new_filter()
    }

    #[test]
    fn every_knob_reads_and_writes_its_own_filter_only() {
        for knob in ALL {
            let kind = FilterKind::ALL
                .into_iter()
                .find(|kind| Knob::of(*kind).contains(&knob))
                .expect("every knob belongs to a kind");
            let filter = sample(kind);
            assert_eq!(knob.get(&filter), Some(knob.default_value()), "{knob:?}");
            let end = *knob.range().end();
            let set = knob.set(&filter, end).expect("its own filter");
            assert_eq!(knob.get(&set), Some(end), "{knob:?}");
            for other in FilterKind::ALL.into_iter().filter(|other| *other != kind) {
                assert_eq!(knob.get(&sample(other)), None, "{knob:?}");
                assert_eq!(knob.set(&sample(other), end), None, "{knob:?}");
            }
            // Out of range and not a number stay valid.
            let low = knob.set(&filter, *knob.range().start() - 1000.0).unwrap();
            assert_eq!(knob.get(&low), Some(*knob.range().start()));
            let nan = knob.set(&filter, f32::NAN).unwrap();
            assert_eq!(knob.get(&nan), Some(knob.default_value()));
        }
    }

    #[test]
    fn positions_and_values_round_trip_on_steps() {
        for knob in ALL {
            let range = knob.range();
            assert_eq!(knob.value_at(0.0), *range.start(), "{knob:?}");
            assert!((knob.value_at(1.0) - *range.end()).abs() < 1e-4, "{knob:?}");
            assert_eq!(knob.position(*range.start()), 0.0, "{knob:?}");
            assert!((knob.position(*range.end()) - 1.0).abs() < 1e-6, "{knob:?}");
            assert_eq!(knob.value_at(f32::NAN), *range.start(), "{knob:?}");
            let default = knob.default_value();
            let back = knob.value_at(knob.position(default));
            assert!(
                (back - default).abs() < 0.006,
                "{knob:?}: {back} for {default}"
            );
        }
        // Gamma 1 sits in the middle of its slider.
        assert!((Knob::Gamma.position(1.0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn keys_step_page_and_jump_to_the_ends() {
        let close = |a: Option<f32>, b: f32| a.is_some_and(|a| (a - b).abs() < 1e-4);
        assert!(close(Knob::Brightness.value_for_key(0.0, "up"), 0.01));
        assert!(close(Knob::Brightness.value_for_key(0.0, "left"), -0.01));
        assert!(close(Knob::Brightness.value_for_key(0.0, "pageup"), 0.1));
        assert!(close(Knob::Brightness.value_for_key(0.95, "pageup"), 1.0));
        assert!(close(Knob::Brightness.value_for_key(0.3, "home"), -1.0));
        assert!(close(Knob::Brightness.value_for_key(0.3, "end"), 1.0));
        assert_eq!(Knob::Brightness.value_for_key(0.3, "tab"), None);
        assert!(close(Knob::HueShift.value_for_key(0.0, "down"), -1.0));
        assert!(close(Knob::KeyGreen.value_for_key(255.0, "up"), 255.0));
        assert!(close(Knob::Spill.value_for_key(0.1, "pagedown"), 0.0));
        // Gamma steps by a tenth from 1 up and by a hundredth below.
        assert!(close(Knob::Gamma.value_for_key(1.0, "up"), 1.1));
        assert!(close(Knob::Gamma.value_for_key(1.0, "down"), 0.99));
        assert!(close(Knob::Gamma.value_for_key(0.1, "down"), 0.1));
        assert!(close(Knob::Gamma.value_for_key(0.1, "up"), 0.11));
    }

    #[test]
    fn readouts_are_short_and_signed_where_it_matters() {
        assert_eq!(Knob::Brightness.readout(0.25).as_ref(), "+0.25");
        assert_eq!(Knob::Brightness.readout(-0.5).as_ref(), "-0.50");
        assert_eq!(Knob::Brightness.readout(-0.001).as_ref(), "0.00");
        assert_eq!(Knob::Contrast.readout(1.2).as_ref(), "1.20");
        assert_eq!(Knob::HueShift.readout(30.0).as_ref(), "+30°");
        assert_eq!(Knob::HueShift.readout(-180.0).as_ref(), "-180°");
        assert_eq!(Knob::HueShift.readout(0.2).as_ref(), "0°");
        assert_eq!(Knob::Similarity.readout(0.4).as_ref(), "40 %");
        assert_eq!(Knob::KeyRed.readout(255.0).as_ref(), "255");
    }

    #[test]
    fn an_item_reads_into_rows_with_its_switches() {
        let source = SourceId::from_raw(1);
        let mut item = SceneItem::new(SceneItemId::from_raw(3), ItemContent::Source(source));
        item.blend = BlendMode::Screen;
        item.filters = vec![
            sample(FilterKind::ColorCorrection),
            sample(FilterKind::ChromaKey),
            SourceFilter::ImageMask(ImageMask {
                file: Some("C:\\masks\\oval.png".to_owned()),
                channel: MaskChannel::Luma,
                invert: true,
            }),
        ];
        item.disabled_filters = DisabledFilters::NONE.with(1, true);
        let collection = SceneCollection::from_parts(
            "Show".into(),
            vec![Source::new(
                source,
                "Camera",
                SourceKind::Color {
                    rgba: 0xFF,
                    size: Size::new(8, 8),
                },
            )],
            vec![Scene {
                id: SceneId::from_raw(2),
                name: "Main".into(),
                items: vec![item.clone()],
                mobile_items: None,
            }],
        )
        .unwrap();
        let app = gpui::TestAppContext::single();
        let speak = |language| {
            app.update(|cx| {
                crate::locale::choose(crate::locale::LanguageChoice::Fixed(language), cx);
            });
        };
        speak(crate::locale::Language::French);
        let french = shown(&collection, &item, None);
        let labels = (
            FilterKind::ChromaKey.add_label(),
            blend_label(BlendMode::Multiply),
            Knob::Spill.label(),
        );
        speak(crate::locale::Language::English);
        assert_eq!(
            french.filters[1].spoken.as_ref(),
            "Incrustation chromatique 2 sur 3, désactivé"
        );
        assert_eq!(
            french.filters[0].knobs[0].spoken.as_ref(),
            "Correction colorimétrique luminosité"
        );
        assert_eq!(
            labels,
            (
                "Ajouter une incrustation chromatique",
                "Produit",
                "Réduction du débordement"
            )
        );
        let shown = shown(&collection, &item, None);
        assert_eq!(shown.name.as_ref(), "Camera");
        assert!(shown.source);
        assert_eq!(shown.blend, BlendMode::Screen);
        assert_eq!(shown.chain, item.filters);
        let rows = &shown.filters;
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].knobs.len(), 6);
        assert_eq!(rows[0].knobs[3].readout.as_ref(), "1.00");
        assert_eq!(
            rows[0].knobs[0].spoken.as_ref(),
            "Color correction brightness"
        );
        assert!(rows[0].enabled && !rows[1].enabled && rows[2].enabled);
        assert_eq!(rows[1].spoken.as_ref(), "Chroma key 2 of 3, off");
        assert_eq!(rows[1].key, Some([0, 255, 0]));
        assert_eq!(rows[1].knobs.len(), 6);
        let mask = rows[2].mask.as_ref().unwrap();
        assert_eq!(mask.file_name.as_deref(), Some("oval.png"));
        assert_eq!(mask.channel, MaskChannel::Luma);
        assert!(mask.invert);
        assert_eq!(rows[2].knobs.len(), 0);
    }

    #[test]
    fn file_names_drop_their_folder() {
        assert_eq!(file_name("C:/a/b/c.png").as_ref(), "c.png");
        assert_eq!(file_name("c.png").as_ref(), "c.png");
        assert_eq!(file_name("/mnt/x/").as_ref(), "x");
    }
}
