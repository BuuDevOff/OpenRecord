//! Region cropping and display layout for video capture (ADR-0107).
//!
//! A [`CaptureRegion`] is a rectangle of one capture source, in the
//! source's own pixels. It is checked against the source's size when a
//! session opens ([`CaptureRegion::validate`]), and clamped to the source
//! each time the source changes size ([`CaptureRegion::clamp_to`]): the
//! session then delivers the part of the requested rectangle that still
//! lies inside the source, never a pixel outside it.
//!
//! [`DisplayLayout`] places each display on the virtual desktop, so a
//! rectangle drawn across the desktop can be turned into a display and a
//! region of it ([`locate_region`]).

use async_trait::async_trait;
use thiserror::Error;

use super::{
    CaptureError, CaptureSourceId, VideoCaptureConfig, VideoCaptureOpenResult,
    VideoCaptureSourceDescriptor,
};
use crate::errors::ApplicationError;

/// A rectangle of a capture source, in the source's pixels, with its
/// origin at the source's top-left corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CaptureRegion {
    /// Left edge.
    pub x: u32,
    /// Top edge.
    pub y: u32,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
}

/// Why a [`CaptureRegion`] cannot be used on a source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum CaptureRegionError {
    /// The region has no width or no height.
    #[error("the capture region is empty")]
    Empty,
    /// Part of the region lies outside the source.
    #[error(
        "the capture region {width}x{height} at ({x}, {y}) does not fit a \
         {source_width}x{source_height} source"
    )]
    OutsideSource {
        /// Left edge of the region.
        x: u32,
        /// Top edge of the region.
        y: u32,
        /// Width of the region.
        width: u32,
        /// Height of the region.
        height: u32,
        /// Width of the source.
        source_width: u32,
        /// Height of the source.
        source_height: u32,
    },
}

impl From<CaptureRegionError> for CaptureError {
    fn from(error: CaptureRegionError) -> Self {
        Self::UnsupportedConfig(error.to_string())
    }
}

impl CaptureRegion {
    /// A region of `width` × `height` pixels whose top-left corner is at
    /// (`x`, `y`).
    #[must_use]
    pub const fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// The whole of a `width` × `height` source.
    #[must_use]
    pub const fn whole(width: u32, height: u32) -> Self {
        Self::new(0, 0, width, height)
    }

    /// One past the right edge. Never overflows.
    #[must_use]
    pub fn right(self) -> u64 {
        u64::from(self.x) + u64::from(self.width)
    }

    /// One past the bottom edge. Never overflows.
    #[must_use]
    pub fn bottom(self) -> u64 {
        u64::from(self.y) + u64::from(self.height)
    }

    /// Whether the region has no pixel.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }

    /// Whether the region is exactly the whole of a `source` = (width,
    /// height) source.
    #[must_use]
    pub fn covers(self, source: (u32, u32)) -> bool {
        self == Self::whole(source.0, source.1)
    }

    /// The region itself when it is not empty and lies entirely inside a
    /// `source` = (width, height) source; this is the check made when a
    /// session opens.
    ///
    /// # Errors
    ///
    /// [`CaptureRegionError::Empty`] for a region without pixels, and
    /// [`CaptureRegionError::OutsideSource`] when part of it is outside the
    /// source.
    pub fn validate(self, source: (u32, u32)) -> Result<Self, CaptureRegionError> {
        if self.is_empty() {
            return Err(CaptureRegionError::Empty);
        }
        if self.right() > u64::from(source.0) || self.bottom() > u64::from(source.1) {
            return Err(CaptureRegionError::OutsideSource {
                x: self.x,
                y: self.y,
                width: self.width,
                height: self.height,
                source_width: source.0,
                source_height: source.1,
            });
        }
        Ok(self)
    }

    /// The part of the region that lies inside a `source` = (width,
    /// height) source, or `None` when no pixel of it does. Used when the
    /// source changes size: the region keeps its place and loses what now
    /// falls outside, so nothing outside the requested rectangle is ever
    /// shown.
    #[must_use]
    pub fn clamp_to(self, source: (u32, u32)) -> Option<Self> {
        let right = self.right().min(u64::from(source.0));
        let bottom = self.bottom().min(u64::from(source.1));
        let width = u32::try_from(right.checked_sub(u64::from(self.x))?).ok()?;
        let height = u32::try_from(bottom.checked_sub(u64::from(self.y))?).ok()?;
        let clamped = Self::new(self.x, self.y, width, height);
        (!clamped.is_empty()).then_some(clamped)
    }
}

/// A rectangle of the virtual desktop that spans every display. The
/// primary display's top-left corner is the origin; displays to its left
/// or above it have negative coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DesktopRect {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

impl DesktopRect {
    /// A rectangle of `width` × `height` whose top-left corner is at
    /// (`x`, `y`).
    #[must_use]
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    fn right(self) -> i64 {
        i64::from(self.x) + i64::from(self.width)
    }

    fn bottom(self) -> i64 {
        i64::from(self.y) + i64::from(self.height)
    }

    /// The rectangle both share, or `None` when they do not overlap.
    #[must_use]
    pub fn intersection(self, other: Self) -> Option<Self> {
        let left = i64::from(self.x).max(i64::from(other.x));
        let top = i64::from(self.y).max(i64::from(other.y));
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        if right <= left || bottom <= top {
            return None;
        }
        Some(Self::new(
            i32::try_from(left).ok()?,
            i32::try_from(top).ok()?,
            u32::try_from(right - left).ok()?,
            u32::try_from(bottom - top).ok()?,
        ))
    }

    /// Number of pixels.
    #[must_use]
    pub fn area(self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }
}

/// Where one display sits on the virtual desktop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplayLayout {
    /// The display's capture source, as `enumerate` lists it.
    pub source: CaptureSourceId,
    /// The display's rectangle on the virtual desktop.
    pub bounds: DesktopRect,
    /// The display's size in physical pixels: the size of its captured
    /// frames. It differs from the size of `bounds` when the desktop
    /// coordinates are scaled for DPI.
    pub pixel_size: (u32, u32),
    /// Whether this is the primary display.
    pub primary: bool,
}

/// The display that shows the largest part of `rect`, and that part as a
/// region of the display's captured frames (scaled from desktop
/// coordinates to the display's pixels). `None` when `rect` touches no
/// display. On a tie the display listed first wins.
#[must_use]
pub fn locate_region(
    rect: DesktopRect,
    displays: &[DisplayLayout],
) -> Option<(&DisplayLayout, CaptureRegion)> {
    let mut best: Option<(&DisplayLayout, DesktopRect)> = None;
    for display in displays {
        let Some(shared) = rect.intersection(display.bounds) else {
            continue;
        };
        if best.is_none_or(|(_, kept)| shared.area() > kept.area()) {
            best = Some((display, shared));
        }
    }
    let (display, shared) = best?;
    let region = to_pixels(shared, display)?;
    Some((display, region))
}

/// `shared`, which lies inside `display.bounds`, as a region of the
/// display's pixels: edges are scaled and rounded outwards, then clamped to
/// the display.
fn to_pixels(shared: DesktopRect, display: &DisplayLayout) -> Option<CaptureRegion> {
    let bounds = display.bounds;
    let (pixel_width, pixel_height) = display.pixel_size;
    if bounds.width == 0 || bounds.height == 0 {
        return None;
    }
    let scale_floor = |offset: i64, pixels: u32, span: u32| -> u64 {
        let offset = u64::try_from(offset).unwrap_or(0);
        offset * u64::from(pixels) / u64::from(span)
    };
    let scale_ceil = |offset: i64, pixels: u32, span: u32| -> u64 {
        let offset = u64::try_from(offset).unwrap_or(0);
        (offset * u64::from(pixels)).div_ceil(u64::from(span))
    };
    let left = scale_floor(
        i64::from(shared.x) - i64::from(bounds.x),
        pixel_width,
        bounds.width,
    );
    let top = scale_floor(
        i64::from(shared.y) - i64::from(bounds.y),
        pixel_height,
        bounds.height,
    );
    let right = scale_ceil(
        shared.right() - i64::from(bounds.x),
        pixel_width,
        bounds.width,
    )
    .min(u64::from(pixel_width));
    let bottom = scale_ceil(
        shared.bottom() - i64::from(bounds.y),
        pixel_height,
        bounds.height,
    )
    .min(u64::from(pixel_height));
    let region = CaptureRegion::new(
        u32::try_from(left).ok()?,
        u32::try_from(top).ok()?,
        u32::try_from(right.checked_sub(left)?).ok()?,
        u32::try_from(bottom.checked_sub(top)?).ok()?,
    );
    (!region.is_empty()).then_some(region)
}

/// A video capture port that can list where its displays sit and capture
/// a region of a source. Implemented next to [`super::VideoCapturePort`]
/// by the backends that crop at the source (ADR-0107).
#[async_trait]
pub trait RegionCapturePort: Send + Sync {
    /// Every display this port captures, with its place on the virtual
    /// desktop, primary first.
    async fn display_layout(&self) -> Result<Vec<DisplayLayout>, ApplicationError>;

    /// Open a capture session on `source` that delivers only `region` of
    /// it. The region is checked against the source's size at open; when
    /// the source later changes size, the region is clamped to it, and
    /// while no pixel of the region is left the session delivers nothing
    /// and reports `SignalLost` (then `SignalRestored`).
    async fn open_region(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
        region: CaptureRegion,
    ) -> Result<VideoCaptureOpenResult, CaptureError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_region_inside_the_source_is_valid_up_to_its_edges() {
        let source = (1920, 1080);
        for region in [
            CaptureRegion::whole(1920, 1080),
            CaptureRegion::new(0, 0, 1, 1),
            CaptureRegion::new(1919, 1079, 1, 1),
            CaptureRegion::new(100, 200, 1820, 880),
        ] {
            assert_eq!(region.validate(source), Ok(region), "{region:?}");
        }
        assert!(CaptureRegion::whole(1920, 1080).covers(source));
        assert!(!CaptureRegion::new(1, 0, 1919, 1080).covers(source));
    }

    #[test]
    fn an_empty_region_or_one_past_an_edge_is_refused() {
        let source = (1920, 1080);
        assert_eq!(
            CaptureRegion::new(10, 10, 0, 5).validate(source),
            Err(CaptureRegionError::Empty)
        );
        assert_eq!(
            CaptureRegion::new(10, 10, 5, 0).validate(source),
            Err(CaptureRegionError::Empty)
        );
        for region in [
            CaptureRegion::new(1, 0, 1920, 1080),
            CaptureRegion::new(0, 1, 1920, 1080),
            CaptureRegion::new(1920, 0, 1, 1),
            CaptureRegion::new(u32::MAX, u32::MAX, u32::MAX, u32::MAX),
        ] {
            assert!(
                matches!(
                    region.validate(source),
                    Err(CaptureRegionError::OutsideSource {
                        source_width: 1920,
                        source_height: 1080,
                        ..
                    })
                ),
                "{region:?}"
            );
        }
        let error: CaptureError = CaptureRegionError::Empty.into();
        assert!(matches!(error, CaptureError::UnsupportedConfig(_)));
    }

    #[test]
    fn a_shrunk_source_keeps_the_part_of_the_region_still_inside() {
        let region = CaptureRegion::new(100, 50, 400, 300);
        // Larger or equal: unchanged.
        assert_eq!(region.clamp_to((1920, 1080)), Some(region));
        assert_eq!(region.clamp_to((500, 350)), Some(region));
        // Narrower and shorter: the far edges move in, the origin stays.
        assert_eq!(
            region.clamp_to((300, 200)),
            Some(CaptureRegion::new(100, 50, 200, 150))
        );
        // Nothing of the region is left.
        assert_eq!(region.clamp_to((100, 1080)), None);
        assert_eq!(region.clamp_to((1920, 50)), None);
        assert_eq!(region.clamp_to((0, 0)), None);
        // Extreme values do not overflow.
        let far = CaptureRegion::new(u32::MAX - 1, 0, u32::MAX, 10);
        assert_eq!(
            far.clamp_to((u32::MAX, 10)),
            Some(CaptureRegion::new(u32::MAX - 1, 0, 1, 10))
        );
    }

    fn display(name: &str, bounds: DesktopRect, pixel_size: (u32, u32)) -> DisplayLayout {
        DisplayLayout {
            source: CaptureSourceId::new(name),
            bounds,
            pixel_size,
            primary: bounds.x == 0 && bounds.y == 0,
        }
    }

    /// Three displays: a 2560x1440 primary, a 1920x1080 to its left and a
    /// portrait 1080x1920 to its right.
    fn three_displays() -> Vec<DisplayLayout> {
        vec![
            display("primary", DesktopRect::new(0, 0, 2560, 1440), (2560, 1440)),
            display(
                "left",
                DesktopRect::new(-1920, 360, 1920, 1080),
                (1920, 1080),
            ),
            display(
                "right",
                DesktopRect::new(2560, -240, 1080, 1920),
                (1080, 1920),
            ),
        ]
    }

    #[test]
    fn a_desktop_rectangle_on_one_display_becomes_a_region_of_it() {
        let displays = three_displays();
        let (found, region) =
            locate_region(DesktopRect::new(-1000, 400, 640, 360), &displays).unwrap();
        assert_eq!(found.source.as_str(), "left");
        assert_eq!(region, CaptureRegion::new(920, 40, 640, 360));

        let (found, region) =
            locate_region(DesktopRect::new(2600, -240, 100, 1920), &displays).unwrap();
        assert_eq!(found.source.as_str(), "right");
        assert_eq!(region, CaptureRegion::new(40, 0, 100, 1920));
    }

    #[test]
    fn a_rectangle_across_displays_goes_to_the_one_showing_most_of_it() {
        let displays = three_displays();
        // 300 px on the primary, 100 px on the right display.
        let (found, region) =
            locate_region(DesktopRect::new(2260, 0, 400, 100), &displays).unwrap();
        assert_eq!(found.source.as_str(), "primary");
        assert_eq!(region, CaptureRegion::new(2260, 0, 300, 100));
        // A rectangle in the gap above the left display touches nothing.
        assert!(locate_region(DesktopRect::new(-1000, 0, 100, 100), &displays).is_none());
        assert!(locate_region(DesktopRect::new(0, 0, 0, 10), &displays).is_none());
    }

    #[test]
    fn desktop_coordinates_scaled_for_dpi_are_turned_into_pixels() {
        // A 3840x2160 display seen at 150 %: 2560x1440 desktop units.
        let displays = vec![display(
            "scaled",
            DesktopRect::new(0, 0, 2560, 1440),
            (3840, 2160),
        )];
        let (_, region) = locate_region(DesktopRect::new(100, 100, 200, 100), &displays).unwrap();
        assert_eq!(region, CaptureRegion::new(150, 150, 300, 150));
        // Odd edges round outwards and stay inside the display.
        let (_, region) = locate_region(DesktopRect::new(1, 1, 2559, 1439), &displays).unwrap();
        assert_eq!(region, CaptureRegion::new(1, 1, 3839, 2159));
        assert_eq!(region.validate((3840, 2160)), Ok(region));
    }

    #[test]
    fn desktop_rectangles_intersect_without_overflow() {
        let a = DesktopRect::new(i32::MIN, i32::MIN, u32::MAX, u32::MAX);
        let b = DesktopRect::new(-10, -10, 20, 20);
        assert_eq!(a.intersection(b), Some(b));
        assert_eq!(
            DesktopRect::new(0, 0, 10, 10).intersection(DesktopRect::new(10, 0, 10, 10)),
            None
        );
        assert_eq!(DesktopRect::new(0, 0, 10, 10).area(), 100);
    }
}
