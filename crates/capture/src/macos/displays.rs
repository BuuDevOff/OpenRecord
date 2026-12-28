//! The displays, listed through Core Graphics, which needs no permission.
//!
//! A display is named by the UUID macOS keeps for it across restarts and
//! reconnections. Desktop coordinates are in points, with the origin at the
//! top left corner of the main display; captured frames are in pixels.

use std::ptr::NonNull;

use objc2_core_foundation::{CFRetained, CGRect, CFUUID};
use objc2_core_graphics::{
    CGDirectDisplayID, CGDisplayBounds, CGDisplayCopyDisplayMode, CGDisplayIsBuiltin,
    CGDisplayIsMain, CGDisplayMode, CGError, CGGetActiveDisplayList, CGMainDisplayID,
};
use openrecord_application::ports::capture::{
    CaptureSourceId, DesktopRect, DisplayLayout, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_media_core::FrameRate;

use super::DISPLAY_ID_PREFIX;

/// More displays than a Mac drives.
const MAX_DISPLAYS: usize = 32;

/// One active display.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Display {
    /// Core Graphics' number, valid while the display stays connected.
    pub id: CGDirectDisplayID,
    /// What names it across restarts.
    pub key: String,
    /// Its place on the desktop, in points.
    pub bounds: DesktopRect,
    /// Its size in pixels, that of its frames.
    pub pixels: (u32, u32),
    /// Refreshes a second, when macOS says it.
    pub refresh_hz: Option<f64>,
    pub primary: bool,
    pub built_in: bool,
}

impl Display {
    /// Pixels per point.
    pub(super) fn scale(&self) -> f64 {
        if self.bounds.width == 0 {
            1.0
        } else {
            f64::from(self.pixels.0) / f64::from(self.bounds.width)
        }
    }
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C-unwind" {
    /// ColorSync's stable identifier of a display, null when there is none.
    fn CGDisplayCreateUUIDFromDisplayID(display: CGDirectDisplayID) -> *mut CFUUID;
}

/// The active displays, the main one first. A display that mirrors another
/// is not listed apart.
pub(super) fn enumerate() -> Vec<Display> {
    // Also connects a program without a window to the window server, which
    // ScreenCaptureKit expects to be done.
    let _ = CGMainDisplayID();
    let mut ids = [0; MAX_DISPLAYS];
    let mut count = 0;
    // SAFETY: room for `MAX_DISPLAYS` numbers, and a local for their count.
    let listed = unsafe {
        CGGetActiveDisplayList(
            u32::try_from(MAX_DISPLAYS).unwrap_or(0),
            ids.as_mut_ptr(),
            &raw mut count,
        )
    };
    if listed != CGError::Success {
        return Vec::new();
    }
    let count = usize::try_from(count).unwrap_or(0).min(MAX_DISPLAYS);
    let mut displays: Vec<Display> = ids[..count].iter().map(|&id| describe(id)).collect();
    displays.sort_by_key(|display| !display.primary);
    displays
}

/// The display `key` names, if it is connected.
pub(super) fn find(key: &str) -> Option<Display> {
    enumerate().into_iter().find(|display| display.key == key)
}

/// The display that shows most of `rect`, or the main one.
pub(super) fn nearest(rect: DesktopRect, displays: &[Display]) -> Option<&Display> {
    let shown = |display: &Display| {
        rect.intersection(display.bounds)
            .map_or(0, DesktopRect::area)
    };
    // The first of equals: `max_by_key` alone keeps the last.
    displays
        .iter()
        .rev()
        .max_by_key(|display| shown(display))
        .filter(|display| shown(display) > 0)
        .or_else(|| displays.first())
}

fn describe(id: CGDirectDisplayID) -> Display {
    let bounds = desktop_rect(CGDisplayBounds(id));
    let mode = CGDisplayCopyDisplayMode(id);
    let mode = mode.as_deref();
    let scale = scale_of(CGDisplayMode::width(mode), CGDisplayMode::pixel_width(mode));
    let refresh = CGDisplayMode::refresh_rate(mode);
    Display {
        id,
        key: uuid(id).unwrap_or_else(|| format!("number-{id}")),
        bounds,
        pixels: (
            in_pixels(f64::from(bounds.width), scale),
            in_pixels(f64::from(bounds.height), scale),
        ),
        refresh_hz: (refresh >= 1.0).then_some(refresh),
        primary: CGDisplayIsMain(id),
        built_in: CGDisplayIsBuiltin(id),
    }
}

fn uuid(id: CGDirectDisplayID) -> Option<String> {
    // SAFETY: any number is accepted; the answer is null or an object this
    // call made, owned from here on.
    let uuid = unsafe {
        NonNull::new(CGDisplayCreateUUIDFromDisplayID(id)).map(|uuid| CFRetained::from_raw(uuid))
    }?;
    CFUUID::new_string(None, Some(&uuid)).map(|text| text.to_string())
}

/// Pixels per point of a mode. The ratio, unlike the mode's size, does not
/// depend on whether the display is turned.
#[allow(clippy::cast_precision_loss)] // Sides of a display.
fn scale_of(points: usize, pixels: usize) -> f64 {
    if points == 0 || pixels == 0 {
        1.0
    } else {
        pixels as f64 / points as f64
    }
}

/// `points` at `scale`, to the nearest pixel.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // Clamped.
pub(super) fn in_pixels(points: f64, scale: f64) -> u32 {
    (points * scale).round().clamp(0.0, f64::from(u32::MAX)) as u32
}

/// A rectangle of Core Graphics on the desktop, to the nearest point.
#[allow(clippy::cast_possible_truncation)] // Saturates.
pub(super) fn desktop_rect(rect: CGRect) -> DesktopRect {
    DesktopRect::new(
        rect.origin.x.round() as i32,
        rect.origin.y.round() as i32,
        in_pixels(rect.size.width, 1.0),
        in_pixels(rect.size.height, 1.0),
    )
}

fn source_id(display: &Display) -> CaptureSourceId {
    CaptureSourceId::new(format!("{DISPLAY_ID_PREFIX}{}", display.key))
}

/// What the pickers list for each of `displays`, in the same order.
pub(super) fn descriptors(displays: &[Display]) -> Vec<VideoCaptureSourceDescriptor> {
    displays
        .iter()
        .enumerate()
        .map(|(index, display)| VideoCaptureSourceDescriptor {
            id: source_id(display),
            kind: VideoSourceKind::Display,
            display_name: format!(
                "{} {}{}",
                if display.built_in {
                    "Built-in display"
                } else {
                    "Display"
                },
                index + 1,
                if display.primary { " (primary)" } else { "" }
            ),
            native_resolution: Some(display.pixels),
            max_frame_rate: display.refresh_hz.and_then(whole_rate),
            supports_hdr: false,
            has_audio: false,
        })
        .collect()
}

/// `hz` as a frame rate, to the nearest whole one.
fn whole_rate(hz: f64) -> Option<FrameRate> {
    let num = in_pixels(hz, 1.0);
    (num > 0).then_some(FrameRate { num, den: 1 })
}

/// Where each of `displays` sits, in the same order.
pub(super) fn layout(displays: &[Display]) -> Vec<DisplayLayout> {
    displays
        .iter()
        .map(|display| DisplayLayout {
            source: source_id(display),
            bounds: display.bounds,
            pixel_size: display.pixels,
            primary: display.primary,
        })
        .collect()
}

#[cfg(test)]
pub(super) fn sample(id: u32, bounds: DesktopRect, scale: u32) -> Display {
    Display {
        id,
        key: format!("KEY-{id}"),
        bounds,
        pixels: (bounds.width * scale, bounds.height * scale),
        refresh_hz: Some(60.0),
        primary: id == 1,
        built_in: id == 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two() -> Vec<Display> {
        vec![
            sample(1, DesktopRect::new(0, 0, 1512, 982), 2),
            sample(2, DesktopRect::new(1512, -200, 1920, 1080), 1),
        ]
    }

    #[test]
    fn frames_are_in_pixels_and_places_in_points() {
        let layout = layout(&two());
        assert_eq!(layout[0].bounds, DesktopRect::new(0, 0, 1512, 982));
        assert_eq!(layout[0].pixel_size, (3024, 1964));
        assert_eq!(layout[1].pixel_size, (1920, 1080));
        assert!(layout[0].primary && !layout[1].primary);
        let listed = descriptors(&two());
        assert_eq!(listed[0].id, layout[0].source);
        assert_eq!(listed[0].id.as_str(), "macos.display:KEY-1");
        assert_eq!(listed[0].display_name, "Built-in display 1 (primary)");
        assert_eq!(listed[0].native_resolution, Some((3024, 1964)));
        assert_eq!(listed[1].display_name, "Display 2");
        assert_eq!(listed[1].max_frame_rate, Some(FrameRate::FPS_60));
    }

    #[test]
    fn a_window_belongs_to_the_display_that_shows_most_of_it() {
        let displays = two();
        let on = |rect| nearest(rect, &displays).map(|display| display.id);
        assert_eq!(on(DesktopRect::new(10, 10, 400, 300)), Some(1));
        assert_eq!(on(DesktopRect::new(1400, 0, 800, 300)), Some(2));
        // Off every display: the main one.
        assert_eq!(on(DesktopRect::new(-9000, 0, 10, 10)), Some(1));
        assert_eq!(nearest(DesktopRect::new(0, 0, 1, 1), &[]), None);
    }

    #[test]
    fn a_scale_is_read_from_a_mode_and_defaults_to_one() {
        assert!((scale_of(1512, 3024) - 2.0).abs() < 1e-9);
        assert!((scale_of(0, 3024) - 1.0).abs() < 1e-9);
        assert_eq!(in_pixels(100.4, 2.0), 201);
        assert_eq!(in_pixels(-3.0, 2.0), 0);
    }

    /// Asks the real window server; a machine without one lists nothing.
    #[test]
    fn the_main_display_comes_first_and_every_key_differs() {
        let displays = enumerate();
        if let Some(first) = displays.first() {
            assert!(first.primary);
            assert!(first.pixels.0 > 0 && first.pixels.1 > 0);
            assert_eq!(find(&first.key).as_ref(), Some(first));
        }
        let mut keys: Vec<_> = displays.iter().map(|display| &display.key).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), displays.len());
    }
}
