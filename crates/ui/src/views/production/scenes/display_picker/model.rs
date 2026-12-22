//! The display picker's arithmetic, free of GPUI (ADR-0196): the
//! displays laid out in their arrangement inside a box, a point of the
//! still picture turned into display pixels, a drawn rectangle turned
//! into a region, and the four typed numbers checked against the
//! display.

// Display sizes are at most 16384 pixels and desktop spans a few times
// that: as `f32` they lose nothing a logical pixel of the picker shows.
#![allow(clippy::cast_precision_loss)]

use openrecord_application::ports::capture::PlacedDisplay;
use openrecord_domain::canvas::Size;
use openrecord_domain::source::SourceRegion;

use crate::locale::{say, say_with, Key};

/// A rectangle in logical pixels of the picker.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Rect {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
}

/// Room left between two displays drawn side by side, in logical pixels,
/// so that each reads as its own tile.
const TILE_GAP: f32 = 2.0;

/// Where each of `displays` is drawn in a box of `width` × `height`
/// logical pixels: the whole arrangement scaled to fit, centred, with
/// the displays' places and proportions kept. Empty when there is no
/// display or no room.
pub(super) fn arrange(displays: &[PlacedDisplay], width: f32, height: f32) -> Vec<Rect> {
    let Some(first) = displays.first() else {
        return Vec::new();
    };
    let mut left = i64::from(first.bounds.x);
    let mut top = i64::from(first.bounds.y);
    let mut right = left + i64::from(first.bounds.width);
    let mut bottom = top + i64::from(first.bounds.height);
    for display in displays {
        let bounds = display.bounds;
        left = left.min(i64::from(bounds.x));
        top = top.min(i64::from(bounds.y));
        right = right.max(i64::from(bounds.x) + i64::from(bounds.width));
        bottom = bottom.max(i64::from(bounds.y) + i64::from(bounds.height));
    }
    let span_x = (right - left) as f32;
    let span_y = (bottom - top) as f32;
    if span_x <= 0.0 || span_y <= 0.0 || width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }
    let scale = (width / span_x).min(height / span_y);
    let offset_x = (width - span_x * scale) / 2.0;
    let offset_y = (height - span_y * scale) / 2.0;
    displays
        .iter()
        .map(|display| {
            let bounds = display.bounds;
            let gap = TILE_GAP / 2.0;
            Rect {
                x: offset_x + (i64::from(bounds.x) - left) as f32 * scale + gap,
                y: offset_y + (i64::from(bounds.y) - top) as f32 * scale + gap,
                width: (bounds.width as f32 * scale - TILE_GAP).max(1.0),
                height: (bounds.height as f32 * scale - TILE_GAP).max(1.0),
            }
        })
        .collect()
}

/// The size the still picture of a display of `display` pixels is drawn
/// at, as large as fits `width` × `height` logical pixels, with the
/// display's aspect ratio.
pub(super) fn fit(display: Size, width: f32, height: f32) -> (f32, f32) {
    if display.width == 0 || display.height == 0 {
        return (0.0, 0.0);
    }
    let scale = (width / display.width as f32).min(height / display.height as f32);
    (display.width as f32 * scale, display.height as f32 * scale)
}

/// The display pixel under (`x`, `y`), a point of a picture drawn
/// `drawn` = (width, height) logical pixels large, its origin at the
/// picture's top-left corner. Points outside the picture are moved to
/// its nearest edge, so a rectangle dragged past the picture stops at
/// the display's edge.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped first
pub(super) fn to_display(x: f32, y: f32, drawn: (f32, f32), display: Size) -> (u32, u32) {
    let axis = |at: f32, span: f32, pixels: u32| -> u32 {
        if span <= 0.0 || !at.is_finite() {
            return 0;
        }
        let fraction = (at / span).clamp(0.0, 1.0);
        // Rounded to the nearest pixel edge; at most `pixels`.
        ((fraction * pixels as f32).round() as u32).min(pixels)
    };
    (
        axis(x, drawn.0, display.width),
        axis(y, drawn.1, display.height),
    )
}

/// Where `region` of a display of `display` pixels lies on its picture
/// drawn `drawn` logical pixels large.
pub(super) fn on_picture(region: SourceRegion, drawn: (f32, f32), display: Size) -> Rect {
    if display.width == 0 || display.height == 0 {
        return Rect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        };
    }
    let sx = drawn.0 / display.width as f32;
    let sy = drawn.1 / display.height as f32;
    Rect {
        x: region.x as f32 * sx,
        y: region.y as f32 * sy,
        width: region.width as f32 * sx,
        height: region.height as f32 * sy,
    }
}

/// The region of the rectangle dragged from `from` to `to`, both in
/// display pixels, snapped to even pixels and kept inside a display of
/// `display` pixels. `None` when the drag is too short to leave a
/// region (a click): the region stays as it was.
pub(super) fn dragged(from: (u32, u32), to: (u32, u32), display: Size) -> Option<SourceRegion> {
    let left = from.0.min(to.0).min(display.width);
    let top = from.1.min(to.1).min(display.height);
    let right = from.0.max(to.0).min(display.width);
    let bottom = from.1.max(to.1).min(display.height);
    SourceRegion::snapped(left, top, right - left, bottom - top)
}

/// What the region becomes once chosen on a display of `display`
/// pixels: `None` when it is the whole display, which is stored as no
/// region.
pub(super) fn stored(region: SourceRegion, display: Size) -> Option<SourceRegion> {
    (!region.covers(display)).then_some(region)
}

/// Why typed numbers cannot be a region of the display.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FieldProblem {
    /// A field is empty or holds something other than a whole number.
    NotANumber(Field),
    /// Nothing is left once the edges are moved to even pixels.
    TooSmall,
    /// Part of the rectangle lies outside the display.
    Outside(Size),
}

impl FieldProblem {
    /// What the picker says, in one sentence.
    pub(super) fn message(self) -> String {
        match self {
            Self::NotANumber(field) => say(match field {
                Field::X => Key::PickerNotANumberLeft,
                Field::Y => Key::PickerNotANumberTop,
                Field::Width => Key::PickerNotANumberWidth,
                Field::Height => Key::PickerNotANumberHeight,
            })
            .to_owned(),
            Self::TooSmall => say(Key::PickerTooSmall).to_owned(),
            Self::Outside(size) => say_with(
                Key::PickerOutside,
                &[
                    ("width", &size.width.to_string()),
                    ("height", &size.height.to_string()),
                ],
            ),
        }
    }

    /// The field to mark, if one is at fault.
    pub(super) const fn field(self) -> Option<Field> {
        match self {
            Self::NotANumber(field) => Some(field),
            Self::TooSmall | Self::Outside(_) => None,
        }
    }
}

/// One of the four numbers of a region.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Field {
    X,
    Y,
    Width,
    Height,
}

impl Field {
    /// The four, in the order they are shown and typed.
    pub(super) const ALL: [Self; 4] = [Self::X, Self::Y, Self::Width, Self::Height];

    /// The label beside the field.
    pub(super) const fn label(self) -> Key {
        match self {
            Self::X => Key::PickerLeft,
            Self::Y => Key::PickerTop,
            Self::Width => Key::PickerWidth,
            Self::Height => Key::PickerHeight,
        }
    }

    /// The value of the field for `region`.
    pub(super) const fn of(self, region: SourceRegion) -> u32 {
        match self {
            Self::X => region.x,
            Self::Y => region.y,
            Self::Width => region.width,
            Self::Height => region.height,
        }
    }
}

/// The region typed in the four fields (left, top, width, height), its
/// edges moved inwards to even pixels, checked against a display of
/// `display` pixels.
pub(super) fn typed(fields: [&str; 4], display: Size) -> Result<SourceRegion, FieldProblem> {
    let mut values = [0_u32; 4];
    for ((value, text), field) in values.iter_mut().zip(fields).zip(Field::ALL) {
        *value = text
            .trim()
            .parse::<u32>()
            .map_err(|_| FieldProblem::NotANumber(field))?;
    }
    let [x, y, width, height] = values;
    let region = SourceRegion::snapped(x, y, width, height).ok_or(FieldProblem::TooSmall)?;
    if region.fits(display) {
        Ok(region)
    } else {
        Err(FieldProblem::Outside(display))
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::capture::DesktopRect;
    use openrecord_domain::source::CaptureTarget;

    use super::*;

    fn placed(key: &str, x: i32, y: i32, width: u32, height: u32) -> PlacedDisplay {
        PlacedDisplay {
            target: CaptureTarget {
                key: key.into(),
                label: key.into(),
            },
            bounds: DesktopRect::new(x, y, width, height),
            pixel_size: Size::new(width, height),
            primary: x == 0 && y == 0,
        }
    }

    #[test]
    fn the_arrangement_keeps_places_and_proportions_and_fits_the_box() {
        // A 1920×1080 primary with a 2560×1440 display to its right,
        // raised by 360 pixels.
        let displays = [
            placed("one", 0, 0, 1920, 1080),
            placed("two", 1920, -360, 2560, 1440),
        ];
        let tiles = arrange(&displays, 448.0, 200.0);
        assert_eq!(tiles.len(), 2);
        // The union is 4480 × 1440: the width decides, 0.1 px per pixel.
        let scale = 0.1;
        let (one, two) = (tiles[0], tiles[1]);
        assert!((one.x - 1.0).abs() < 1e-3, "{one:?}");
        let offset_y = (200.0 - 1440.0 * scale) / 2.0;
        assert!((one.y - (offset_y + 360.0 * scale + 1.0)).abs() < 1e-3);
        assert!((two.y - (offset_y + 1.0)).abs() < 1e-3);
        assert!((one.width - (192.0 - 2.0)).abs() < 1e-3);
        assert!((two.width - (256.0 - 2.0)).abs() < 1e-3);
        assert!(two.x > one.x + one.width, "the second is to the right");
        for tile in tiles {
            assert!(tile.x >= 0.0 && tile.y >= 0.0);
            assert!(tile.x + tile.width <= 448.0 + 1e-3);
            assert!(tile.y + tile.height <= 200.0 + 1e-3);
        }
    }

    #[test]
    fn a_display_left_of_the_primary_is_drawn_left_of_it() {
        let displays = [
            placed("primary", 0, 0, 1920, 1080),
            placed("left", -1280, 0, 1280, 1024),
        ];
        let tiles = arrange(&displays, 320.0, 160.0);
        assert!(tiles[1].x + tiles[1].width < tiles[0].x);
        assert!((tiles[1].y - tiles[0].y).abs() < 1e-3, "tops aligned");
    }

    #[test]
    fn no_display_or_no_room_draws_nothing() {
        assert_eq!(arrange(&[], 100.0, 100.0), []);
        assert_eq!(arrange(&[placed("one", 0, 0, 1920, 1080)], 0.0, 100.0), []);
        assert_eq!(arrange(&[placed("flat", 0, 0, 0, 1080)], 100.0, 100.0), []);
    }

    #[test]
    fn a_picture_keeps_the_display_aspect_ratio() {
        assert_eq!(fit(Size::new(2560, 1440), 320.0, 240.0), (320.0, 180.0));
        assert_eq!(fit(Size::new(1080, 1920), 320.0, 240.0), (135.0, 240.0));
        assert_eq!(fit(Size::new(0, 1080), 320.0, 240.0), (0.0, 0.0));
    }

    #[test]
    fn a_point_of_the_picture_becomes_a_display_pixel_clamped_to_it() {
        let display = Size::new(2560, 1440);
        let drawn = (320.0, 180.0);
        assert_eq!(to_display(0.0, 0.0, drawn, display), (0, 0));
        assert_eq!(to_display(160.0, 90.0, drawn, display), (1280, 720));
        assert_eq!(to_display(320.0, 180.0, drawn, display), (2560, 1440));
        assert_eq!(to_display(-40.0, 500.0, drawn, display), (0, 1440));
        assert_eq!(to_display(f32::NAN, 1.0, drawn, display), (0, 8));
        assert_eq!(to_display(10.0, 10.0, (0.0, 0.0), display), (0, 0));
    }

    #[test]
    fn a_region_is_drawn_where_it_lies_on_the_picture() {
        let rect = on_picture(
            SourceRegion::new(1280, 720, 640, 360),
            (320.0, 180.0),
            Size::new(2560, 1440),
        );
        assert_eq!(
            rect,
            Rect {
                x: 160.0,
                y: 90.0,
                width: 80.0,
                height: 45.0
            }
        );
    }

    #[test]
    fn a_drag_in_any_direction_gives_an_even_region_inside_the_display() {
        let display = Size::new(1920, 1080);
        assert_eq!(
            dragged((901, 501), (101, 101), display),
            Some(SourceRegion::new(102, 102, 798, 398))
        );
        assert_eq!(
            dragged((0, 0), (5000, 5000), display),
            Some(SourceRegion::new(0, 0, 1920, 1080))
        );
        assert_eq!(dragged((10, 10), (11, 400), display), None, "a click");
        let region = dragged((3, 7), (1001, 999), display).unwrap();
        assert_eq!(region.problem(), None);
        assert!(region.fits(display));
    }

    #[test]
    fn the_whole_display_is_stored_as_no_region() {
        let display = Size::new(1920, 1080);
        assert_eq!(stored(SourceRegion::new(0, 0, 1920, 1080), display), None);
        let part = SourceRegion::new(0, 0, 1920, 1078);
        assert_eq!(stored(part, display), Some(part));
    }

    #[test]
    fn typed_numbers_are_snapped_and_checked_against_the_display() {
        let display = Size::new(2560, 1440);
        assert_eq!(
            typed(["101", " 51 ", "1281", "720"], display),
            Ok(SourceRegion::new(102, 52, 1280, 718))
        );
        assert_eq!(
            typed(["0", "0", "2560", "1440"], display),
            Ok(SourceRegion::new(0, 0, 2560, 1440))
        );
        assert_eq!(
            typed(["", "0", "10", "10"], display),
            Err(FieldProblem::NotANumber(Field::X))
        );
        assert_eq!(
            typed(["0", "0", "-4", "10"], display),
            Err(FieldProblem::NotANumber(Field::Width))
        );
        assert_eq!(
            typed(["0", "0", "1.5", "10"], display),
            Err(FieldProblem::NotANumber(Field::Width))
        );
        assert_eq!(
            typed(["1", "0", "2", "10"], display),
            Err(FieldProblem::TooSmall)
        );
        assert_eq!(
            typed(["2000", "0", "800", "100"], display),
            Err(FieldProblem::Outside(display))
        );
        assert_eq!(
            typed(["0", "0", "99999999999", "10"], display),
            Err(FieldProblem::NotANumber(Field::Width))
        );
    }

    #[test]
    fn every_problem_reads_as_one_sentence() {
        let display = Size::new(2560, 1440);
        assert_eq!(
            FieldProblem::NotANumber(Field::Height).message(),
            "Enter the height as a whole number of pixels."
        );
        assert_eq!(
            FieldProblem::Outside(display).message(),
            "The area must fit inside the display, 2560 × 1440 pixels."
        );
        assert_eq!(
            FieldProblem::TooSmall.message(),
            "The area needs at least 2 × 2 pixels."
        );
        assert_eq!(FieldProblem::TooSmall.field(), None);
        assert_eq!(FieldProblem::NotANumber(Field::Y).field(), Some(Field::Y));
    }
}
