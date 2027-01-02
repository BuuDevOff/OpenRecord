//! What the transform editor shows, in the chosen language, and the
//! transforms its typed values make (ADR-0272). Free of GPUI.
//!
//! Numbers are written and read with the decimal mark of the language:
//! a point in English, a comma in French, where a point is read too. A
//! unit typed after a number (`px`, `°`) is read past.

use openrecord_domain::ids::SceneItemId;
use openrecord_domain::scene::limits::{MAX_EDGE, MAX_POSITION, MAX_ROTATION_DEG};
use openrecord_domain::scene::{
    Alignment, BoundsFit, ItemContent, PointF, RectF, SceneCollection, SceneItem, Transform,
};

use crate::locale::{fill, text, Key, Language};
use crate::views::production::arrange::{
    bounds_sized, drawn_size, extent_of, rescaled, shifted, sized_to, Placed,
};

/// A number the editor shows in a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Field {
    /// Where the item's position lies, across.
    X,
    /// Where it lies, down.
    Y,
    /// How wide it is drawn.
    Width,
    /// How high it is drawn.
    Height,
    /// Its turn, clockwise.
    Rotation,
    /// Pixels cropped from the left of its source.
    CropLeft,
    /// From the top.
    CropTop,
    /// From the right.
    CropRight,
    /// From the bottom.
    CropBottom,
    /// The width of its bounds.
    BoundsWidth,
    /// The height of its bounds.
    BoundsHeight,
}

impl Field {
    /// Every field, in the order they are drawn.
    pub(super) const ALL: [Self; 11] = [
        Self::X,
        Self::Y,
        Self::Width,
        Self::Height,
        Self::Rotation,
        Self::CropLeft,
        Self::CropTop,
        Self::CropRight,
        Self::CropBottom,
        Self::BoundsWidth,
        Self::BoundsHeight,
    ];

    /// Whether it holds whole pixels.
    const fn whole(self) -> bool {
        matches!(
            self,
            Self::CropLeft | Self::CropTop | Self::CropRight | Self::CropBottom
        )
    }

    /// How much an arrow key changes it; `large` with Shift.
    pub(super) const fn step(self, large: bool) -> f64 {
        match (self, large) {
            (Self::Rotation, true) => 15.0,
            (_, true) => 10.0,
            (_, false) => 1.0,
        }
    }

    /// The short label shown beside the field.
    pub(super) fn label(self, language: Language) -> &'static str {
        text(
            match self {
                Self::X => Key::TransformX,
                Self::Y => Key::TransformY,
                Self::Width | Self::BoundsWidth => Key::TransformWidth,
                Self::Height | Self::BoundsHeight => Key::TransformHeight,
                Self::Rotation => Key::TransformRotation,
                Self::CropLeft => Key::TransformLeft,
                Self::CropTop => Key::TransformTop,
                Self::CropRight => Key::TransformRight,
                Self::CropBottom => Key::TransformBottom,
            },
            language,
        )
    }

    /// The field's accessible name.
    pub(super) fn name(self, language: Language) -> &'static str {
        text(
            match self {
                Self::X => Key::TransformPositionX,
                Self::Y => Key::TransformPositionY,
                Self::Width => Key::TransformWidthName,
                Self::Height => Key::TransformHeightName,
                Self::Rotation => Key::TransformRotation,
                Self::CropLeft => Key::TransformCropLeft,
                Self::CropTop => Key::TransformCropTop,
                Self::CropRight => Key::TransformCropRight,
                Self::CropBottom => Key::TransformCropBottom,
                Self::BoundsWidth => Key::TransformBoundsWidth,
                Self::BoundsHeight => Key::TransformBoundsHeight,
            },
            language,
        )
    }

    /// The unit written after the field.
    pub(super) const fn unit(self) -> &'static str {
        match self {
            Self::Rotation => "°",
            _ => "px",
        }
    }
}

/// `value` written for `field` in `language`: whole pixels for a crop,
/// otherwise up to two decimals, without trailing zeros.
pub(super) fn format(value: f64, field: Field, language: Language) -> String {
    let rounded = if field.whole() {
        value.round()
    } else {
        (value * 100.0).round() / 100.0
    };
    // No "-0".
    let rounded = if rounded == 0.0 { 0.0 } else { rounded };
    let mut written = format!("{rounded:.2}");
    while written.ends_with('0') {
        written.pop();
    }
    if written.ends_with('.') {
        written.pop();
    }
    match language {
        Language::English => written,
        Language::French | Language::Portuguese => written.replace('.', ","),
    }
}

/// The number `typed` in `language`, if it is one.
pub(super) fn parse(typed: &str, language: Language) -> Option<f64> {
    let mut number = typed.trim();
    // "px" in any case: two ASCII bytes at the end.
    let unit = number.len().checked_sub(2);
    if let Some(at) = unit.filter(|&at| {
        number
            .get(at..)
            .is_some_and(|end| end.eq_ignore_ascii_case("px"))
    }) {
        number = number[..at].trim_end();
    }
    if let Some(rest) = number.strip_suffix('°') {
        number = rest.trim_end();
    }
    let number = number.replace('\u{2212}', "-");
    let number = match language {
        Language::English if number.contains(',') => return None,
        Language::English => number,
        Language::French | Language::Portuguese => number.replace(',', "."),
    };
    if number.is_empty() || number.contains(char::is_whitespace) {
        return None;
    }
    number.parse::<f64>().ok().filter(|value| value.is_finite())
}

/// One item edited: its transform as the scene holds it, laid out when
/// it is shown and its size is known.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct One {
    pub(super) item: SceneItemId,
    pub(super) transform: Transform,
    /// Whether it is a group, which has no crop, alignment or bounds.
    pub(super) group: bool,
    pub(super) locked: bool,
    pub(super) placed: Option<Placed>,
}

/// What the editor edits.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Target {
    /// One item.
    One(Box<One>),
    /// Several items, laid out: their extent is edited.
    Several(Vec<Placed>),
}

impl Target {
    /// The value of `field`, if it has one.
    pub(super) fn read(&self, field: Field) -> Option<f64> {
        match self {
            Self::One(one) => one.read(field),
            Self::Several(items) => {
                let items: Vec<&Placed> = items.iter().collect();
                let extent = extent_of(&items)?;
                match field {
                    Field::X => Some(extent.x),
                    Field::Y => Some(extent.y),
                    Field::Width => Some(extent.width),
                    Field::Height => Some(extent.height),
                    _ => None,
                }
            }
        }
    }

    /// Whether `field` can be changed.
    pub(super) fn editable(&self, field: Field) -> bool {
        match self {
            Self::One(one) => one.editable(field),
            Self::Several(items) => {
                items.iter().any(|placed| !placed.locked) && self.read(field).is_some()
            }
        }
    }

    /// The transforms that give `field` the value `value`: none when the
    /// value cannot be given.
    pub(super) fn edit(&self, field: Field, value: f64) -> Vec<(SceneItemId, Transform)> {
        match self {
            Self::One(one) => one
                .edit(field, value)
                .map_or_else(Vec::new, |transform| vec![(one.item, transform)]),
            Self::Several(items) => several(items, field, value),
        }
    }
}

impl One {
    fn read(&self, field: Field) -> Option<f64> {
        let transform = &self.transform;
        let crop = transform.crop;
        let cropped = !self.group;
        match field {
            Field::X => Some(f64::from(transform.position.x)),
            Field::Y => Some(f64::from(transform.position.y)),
            Field::Width => self.placed.as_ref().map(|placed| drawn_size(placed).0),
            Field::Height => self.placed.as_ref().map(|placed| drawn_size(placed).1),
            Field::Rotation => Some(f64::from(transform.rotation_deg)),
            Field::CropLeft => cropped.then_some(f64::from(crop.left)),
            Field::CropTop => cropped.then_some(f64::from(crop.top)),
            Field::CropRight => cropped.then_some(f64::from(crop.right)),
            Field::CropBottom => cropped.then_some(f64::from(crop.bottom)),
            Field::BoundsWidth => transform.bounds.map(|bounds| f64::from(bounds.size.x)),
            Field::BoundsHeight => transform.bounds.map(|bounds| f64::from(bounds.size.y)),
        }
    }

    fn editable(&self, field: Field) -> bool {
        if self.locked || self.read(field).is_none() {
            return false;
        }
        match field {
            // Bounds set the size of their content.
            Field::Width | Field::Height => self.transform.bounds.is_none(),
            _ => true,
        }
    }

    fn edit(&self, field: Field, value: f64) -> Option<Transform> {
        if !self.editable(field) || !value.is_finite() {
            return None;
        }
        let mut transform = self.transform;
        let limit = f64::from(MAX_POSITION);
        match field {
            Field::X => transform.position.x = narrow(value.clamp(-limit, limit)),
            Field::Y => transform.position.y = narrow(value.clamp(-limit, limit)),
            Field::Width => return sized_to(self.placed.as_ref()?, Some(value), None),
            Field::Height => return sized_to(self.placed.as_ref()?, None, Some(value)),
            Field::Rotation => {
                let limit = f64::from(MAX_ROTATION_DEG);
                transform.rotation_deg = narrow(value.clamp(-limit, limit)) + 0.0;
            }
            Field::CropLeft | Field::CropTop | Field::CropRight | Field::CropBottom => {
                let pixels = whole_pixels(value)?;
                let crop = &mut transform.crop;
                match field {
                    Field::CropLeft => crop.left = pixels,
                    Field::CropTop => crop.top = pixels,
                    Field::CropRight => crop.right = pixels,
                    _ => crop.bottom = pixels,
                }
                // At least one pixel of the source must remain.
                let content = self.placed.as_ref().and_then(|placed| placed.content);
                if content.is_some_and(|content| transform.crop.apply(content.uncropped).is_none())
                {
                    return None;
                }
            }
            Field::BoundsWidth => return bounds_sized(transform, Some(value), None),
            Field::BoundsHeight => return bounds_sized(transform, None, Some(value)),
        }
        Some(transform)
    }
}

/// The transforms that give the extent of `items` the value `value` for
/// `field`: a move for its corner, a stretch from its top-left corner for
/// its size.
fn several(items: &[Placed], field: Field, value: f64) -> Vec<(SceneItemId, Transform)> {
    let items: Vec<&Placed> = items.iter().collect();
    let Some(extent) = extent_of(&items) else {
        return Vec::new();
    };
    let limit = f64::from(MAX_POSITION);
    if !value.is_finite() || value.abs() > limit {
        return Vec::new();
    }
    match field {
        Field::X => shifted(&items, PointF::new(value - extent.x, 0.0)),
        Field::Y => shifted(&items, PointF::new(0.0, value - extent.y)),
        Field::Width | Field::Height if value > 0.0 => {
            let to = if field == Field::Width {
                RectF::new(extent.x, extent.y, value, extent.height)
            } else {
                RectF::new(extent.x, extent.y, extent.width, value)
            };
            rescaled(&items, extent, to)
        }
        _ => Vec::new(),
    }
}

/// The name of `item` in `collection`: its own, or its source's or
/// scene's.
pub(super) fn item_name(
    collection: &SceneCollection,
    item: &SceneItem,
    language: Language,
) -> String {
    if let Some(name) = &item.name {
        return name.clone();
    }
    match &item.content {
        ItemContent::Source(id) => collection.source(*id).map_or_else(
            || text(Key::InspectorSource, language).to_owned(),
            |found| found.name.clone(),
        ),
        ItemContent::Scene(id) => collection.scene(*id).map_or_else(
            || text(Key::InspectorScene, language).to_owned(),
            |found| found.name.clone(),
        ),
        ItemContent::Group(_) => text(Key::ScenesGroup, language).to_owned(),
    }
}

/// "3 items" in `language`.
pub(super) fn several_title(count: usize, language: Language) -> String {
    fill(
        Key::TransformSeveral,
        language,
        &[("count", &count.to_string())],
    )
}

/// The name of an alignment, for its button.
pub(super) fn alignment_name(alignment: Alignment, language: Language) -> &'static str {
    text(
        match alignment {
            Alignment::TopLeft => Key::TransformTopLeft,
            Alignment::Top => Key::TransformTop,
            Alignment::TopRight => Key::TransformTopRight,
            Alignment::Left => Key::TransformLeft,
            Alignment::Center => Key::TransformCenter,
            Alignment::Right => Key::TransformRight,
            Alignment::BottomLeft => Key::TransformBottomLeft,
            Alignment::Bottom => Key::TransformBottom,
            Alignment::BottomRight => Key::TransformBottomRight,
        },
        language,
    )
}

/// The name of a bounds choice: none, or a fit.
pub(super) fn fit_name(fit: Option<BoundsFit>, language: Language) -> &'static str {
    text(
        match fit {
            None => Key::TransformBoundsNone,
            Some(BoundsFit::Stretch) => Key::TransformBoundsStretch,
            Some(BoundsFit::Contain) => Key::TransformBoundsContain,
            Some(BoundsFit::Cover) => Key::TransformBoundsCover,
            Some(BoundsFit::Width) => Key::TransformBoundsFitWidth,
            Some(BoundsFit::Height) => Key::TransformBoundsFitHeight,
        },
        language,
    )
}

/// The bounds choices, in the order they are offered.
pub(super) const FITS: [Option<BoundsFit>; 6] = [
    None,
    Some(BoundsFit::Stretch),
    Some(BoundsFit::Contain),
    Some(BoundsFit::Cover),
    Some(BoundsFit::Width),
    Some(BoundsFit::Height),
];

/// `value` rounded to whole pixels, if that is a crop the scene accepts.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // checked within 0..=MAX_EDGE first
fn whole_pixels(value: f64) -> Option<u32> {
    let pixels = value.round();
    (0.0..=f64::from(MAX_EDGE))
        .contains(&pixels)
        .then_some(pixels as u32)
}

/// `value` as the scene model's `f32`; callers clamp it first.
#[allow(clippy::cast_possible_truncation)] // clamped far below f32::MAX
fn narrow(value: f64) -> f32 {
    value as f32
}
