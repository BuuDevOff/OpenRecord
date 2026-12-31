//! The filters of a source of another program, as a chain of ours.
//!
//! There a filter belongs to the source; here to each item showing it, so
//! every item gets the same chain. A crop filter becomes a crop of the item.
//! The numbers of the chroma key are the same divided by 1000. Those of the
//! colour correction are around 0 there and around 1 here; how strongly
//! each acts was not compared.

use openrecord_application::ports::scene_report::{ImportLine, ImportReason};
use openrecord_domain::scene::limits::MAX_FILTERS;
use openrecord_domain::scene::{
    ChromaKey, ColorCorrection, DisabledFilters, ImageMask, MaskChannel, SourceFilter,
};
use serde_json::Value;

use super::table::{self, Here};
use super::{flag, lines, number, text, RawFilter};

/// The filters of a source.
#[derive(Default)]
pub(super) struct Filters {
    pub chain: Vec<SourceFilter>,
    pub disabled: DisabledFilters,
    /// Left, top, right, bottom.
    pub crop: [f64; 4],
}

/// The filters of a source that was brought, and a line for each.
pub(super) fn map(raw: &[RawFilter], of: &str) -> (Filters, Vec<ImportLine>) {
    let mut filters = Filters::default();
    let lines = raw
        .iter()
        .map(|filter| {
            let mut line = lines::of_filter(filter, of);
            filters.add(filter, &mut line);
            line
        })
        .collect();
    (filters, lines)
}

impl Filters {
    /// Bring `filter` if something stands for it. Its `line` says what its
    /// kind becomes, and is corrected by what this one holds.
    fn add(&mut self, filter: &RawFilter, line: &mut ImportLine) {
        let s = &filter.settings;
        let here = table::row(&filter.id).map_or(Here::Nothing, |row| row.here);
        let mapped = match here {
            Here::ChromaKey => SourceFilter::ChromaKey(chroma_key(s)),
            Here::ColorCorrection => {
                line.lose(ImportReason::Strength);
                SourceFilter::ColorCorrection(color(s))
            }
            Here::Mask => match mask(s) {
                Some(mask) => mask,
                None => return lines::leave_out(line, Some(ImportReason::MaskKind)),
            },
            Here::Crop => return self.crop(filter, line),
            // What its kind says is all there is to say.
            _ => return,
        };
        if self.chain.len() == MAX_FILTERS {
            return lines::leave_out(line, Some(ImportReason::TooMany));
        }
        self.disabled = self.disabled.with(self.chain.len(), !filter.enabled);
        self.chain.push(mapped);
    }

    /// A crop from the edges, added to the item's own; one that says a size
    /// and a place needs the size of the picture.
    fn crop(&mut self, filter: &RawFilter, line: &mut ImportLine) {
        let s = &filter.settings;
        if !flag(s, "relative", true) {
            return lines::leave_out(line, Some(ImportReason::CropBySize));
        }
        if !filter.enabled {
            return lines::leave_out(line, Some(ImportReason::CropOff));
        }
        for (edge, key) in self.crop.iter_mut().zip(["left", "top", "right", "bottom"]) {
            *edge += number(s, key, 0.0);
        }
    }
}

/// `value` as a filter keeps it, between `low` and `high`.
#[allow(clippy::cast_possible_truncation)] // clamped far below what f32 holds
fn between(value: f64, low: f64, high: f64) -> f32 {
    if value.is_finite() {
        value.clamp(low, high) as f32
    } else {
        low as f32
    }
}

fn chroma_key(s: &Value) -> ChromaKey {
    let key = match text(s, "key_color_type") {
        "blue" => [0, 0, 255],
        "magenta" => [255, 0, 255],
        "custom" => super::kinds::rgb(s, "key_color", [0, 255, 0]),
        _ => [0, 255, 0],
    };
    let part = |name: &str, otherwise: f64| between(number(s, name, otherwise) / 1000.0, 0.0, 1.0);
    ChromaKey {
        key,
        similarity: part("similarity", 400.0),
        smoothness: part("smoothness", 80.0),
        spill: part("spill", 100.0),
    }
}

fn color(s: &Value) -> ColorCorrection {
    let gamma = number(s, "gamma", 0.0);
    // The older version wrote a percentage, as a whole number.
    let opacity = match s.get("opacity") {
        Some(value) if value.is_i64() && value.as_i64() != Some(1) => {
            value.as_f64().unwrap_or(100.0) / 100.0
        }
        Some(value) => value.as_f64().unwrap_or(1.0),
        None => 1.0,
    };
    ColorCorrection {
        brightness: between(number(s, "brightness", 0.0), -1.0, 1.0),
        contrast: between(1.0 + number(s, "contrast", 0.0), 0.0, 4.0),
        saturation: between(1.0 + number(s, "saturation", 0.0), 0.0, 4.0),
        gamma: between(
            if gamma < 0.0 {
                1.0 / (1.0 - gamma)
            } else {
                1.0 + gamma
            },
            0.1,
            10.0,
        ),
        hue_shift_degrees: between(number(s, "hue_shift", 0.0), -180.0, 180.0),
        opacity: between(opacity, 0.0, 1.0),
    }
}

/// The mask of an image, when it hides: the same filter can also add or
/// multiply an image.
fn mask(s: &Value) -> Option<SourceFilter> {
    let how = text(s, "type");
    let channel = if how.is_empty() || how.contains("mask_color") {
        MaskChannel::Luma
    } else if how.contains("mask_alpha") {
        MaskChannel::Alpha
    } else {
        return None;
    };
    Some(SourceFilter::ImageMask(ImageMask {
        file: super::kinds::path(text(s, "image_path")),
        channel,
        invert: false,
    }))
}
