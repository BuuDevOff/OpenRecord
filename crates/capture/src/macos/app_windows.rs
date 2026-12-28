//! The windows of the other applications, listed through Core Graphics.
//!
//! This list shows no prompt, unlike ScreenCaptureKit's own, and comes
//! front to back. macOS leaves the titles out of it until screen recording
//! is allowed; each window then goes by its application's name, so that one
//! can be picked, and picking it leads to the prompt.
//!
//! A window is listed when a user could pick it: at the level of ordinary
//! windows or just above, visible, with an area, and not one of this
//! process's own. Of the windows on no visible desktop, only those as large
//! as a display are listed: an application in full screen has a desktop of
//! its own. Titles are user content: they go into the descriptors and
//! nowhere else.

use std::collections::HashMap;

use libc::c_int;
use objc2_core_foundation::{
    CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize,
};
use objc2_core_graphics::{
    kCGWindowAlpha, kCGWindowBounds, kCGWindowIsOnscreen, kCGWindowLayer, kCGWindowName,
    kCGWindowNumber, kCGWindowOwnerName, kCGWindowOwnerPID, CGRectMakeWithDictionaryRepresentation,
    CGWindowListCopyWindowInfo, CGWindowListOption,
};
use openrecord_application::ports::capture::{
    CaptureSourceId, DesktopRect, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::services::window_keys::{self, WindowIdentity};

use super::displays::{self, Display};
use super::WINDOW_ID_PREFIX;

/// The highest level listed: that of floating windows. Menus, the Dock and
/// the menu bar are above.
const HIGHEST_LAYER: i64 = 3;

type Entry = CFDictionary<CFString, CFType>;

/// One window as Core Graphics describes it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Window {
    pub number: u32,
    pub process_id: i32,
    /// User content: never log it.
    pub title: Option<String>,
    pub application: String,
    pub bounds: DesktopRect,
    layer: i64,
    visible: bool,
    on_screen: bool,
}

/// The windows a user could pick, front to back, those on a desktop of
/// their own last. `titled` says whether macOS gives the titles: a window
/// without one is then not a user's.
pub(super) fn enumerate(displays: &[Display], titled: bool) -> Vec<VideoCaptureSourceDescriptor> {
    let own = i32::try_from(std::process::id()).unwrap_or(0);
    let mut windows = copy(
        CGWindowListOption::OptionAll | CGWindowListOption::ExcludeDesktopElements,
        0,
    );
    windows.retain(|window| pickable(window, own, displays, titled));
    windows.sort_by_key(|window| !window.on_screen);
    let mut images = HashMap::new();
    windows
        .iter()
        .map(|window| {
            let image = images
                .entry(window.process_id)
                .or_insert_with(|| image_name(window.process_id));
            descriptor(window, image, displays)
        })
        .collect()
}

/// A descriptor of the window `number`, whether or not it is listed.
pub(super) fn describe(number: u32) -> Option<VideoCaptureSourceDescriptor> {
    let window = find(number)?;
    let image = image_name(window.process_id);
    Some(descriptor(&window, &image, &displays::enumerate()))
}

/// The window `number`, if it still exists.
pub(super) fn find(number: u32) -> Option<Window> {
    copy(CGWindowListOption::OptionIncludingWindow, number)
        .into_iter()
        .find(|window| window.number == number)
}

fn pickable(window: &Window, own: i32, displays: &[Display], titled: bool) -> bool {
    let named = match &window.title {
        Some(title) => !title.trim().is_empty(),
        None => !titled && !window.application.is_empty(),
    };
    window.visible
        && window.process_id != own
        && (0..=HIGHEST_LAYER).contains(&window.layer)
        && window.bounds.width > 0
        && window.bounds.height > 0
        && named
        && (window.on_screen || fills_a_display(window.bounds, displays))
}

/// Whether `bounds` is a full-screen window of one of `displays`: as wide,
/// and as high but for the band beside a camera notch.
fn fills_a_display(bounds: DesktopRect, displays: &[Display]) -> bool {
    displays.iter().any(|display| {
        let screen = display.bounds;
        bounds.x == screen.x
            && bounds.width == screen.width
            && bounds.height <= screen.height
            && u64::from(bounds.height) * 100 >= u64::from(screen.height) * 95
    })
}

fn descriptor(window: &Window, image: &str, displays: &[Display]) -> VideoCaptureSourceDescriptor {
    let title = window
        .title
        .as_ref()
        .filter(|title| !title.trim().is_empty())
        .unwrap_or(&window.application);
    VideoCaptureSourceDescriptor {
        id: window_id(
            window.number,
            window.process_id,
            &WindowIdentity::new(image, ""),
        ),
        kind: VideoSourceKind::Window,
        display_name: title.clone(),
        native_resolution: Some(pixel_size(window.bounds, displays)),
        max_frame_rate: None,
        supports_hdr: false,
        has_audio: false,
    }
}

/// The size in pixels of a window at `bounds`, on the display that shows
/// most of it.
pub(super) fn pixel_size(bounds: DesktopRect, displays: &[Display]) -> (u32, u32) {
    let scale = displays::nearest(bounds, displays).map_or(1.0, Display::scale);
    (
        displays::in_pixels(f64::from(bounds.width), scale),
        displays::in_pixels(f64::from(bounds.height), scale),
    )
}

pub(super) fn window_id(
    number: u32,
    process_id: i32,
    identity: &WindowIdentity,
) -> CaptureSourceId {
    CaptureSourceId::new(window_keys::window_key(
        &format!("{WINDOW_ID_PREFIX}{number:x}:{process_id}"),
        identity,
    ))
}

fn copy(option: CGWindowListOption, relative_to: u32) -> Vec<Window> {
    let Some(list) = CGWindowListCopyWindowInfo(option, relative_to) else {
        return Vec::new();
    };
    // SAFETY: documented as an array of dictionaries with string keys and
    // property list values.
    let list = unsafe { list.cast_unchecked::<Entry>() };
    list.iter().filter_map(|entry| read(&entry)).collect()
}

fn read(entry: &Entry) -> Option<Window> {
    // SAFETY: constant strings of Core Graphics.
    let (number, owner, name, application, layer, alpha, bounds, on_screen) = unsafe {
        (
            kCGWindowNumber,
            kCGWindowOwnerPID,
            kCGWindowName,
            kCGWindowOwnerName,
            kCGWindowLayer,
            kCGWindowAlpha,
            kCGWindowBounds,
            kCGWindowIsOnscreen,
        )
    };
    Some(Window {
        number: u32::try_from(integer(entry, number)?).ok()?,
        process_id: i32::try_from(integer(entry, owner)?).ok()?,
        title: text(entry, name),
        application: text(entry, application).unwrap_or_default(),
        bounds: displays::desktop_rect(rectangle(entry, bounds)?),
        layer: integer(entry, layer).unwrap_or(0),
        visible: number_of(entry, alpha)
            .and_then(|alpha| alpha.as_f64())
            .is_none_or(|alpha| alpha > 0.0),
        on_screen: entry
            .get(on_screen)
            .and_then(|value| value.downcast::<CFBoolean>().ok())
            .is_some_and(|value| value.as_bool()),
    })
}

fn number_of(entry: &Entry, key: &CFString) -> Option<CFRetained<CFNumber>> {
    entry.get(key)?.downcast::<CFNumber>().ok()
}

fn integer(entry: &Entry, key: &CFString) -> Option<i64> {
    number_of(entry, key)?.as_i64()
}

fn text(entry: &Entry, key: &CFString) -> Option<String> {
    let value = entry.get(key)?.downcast::<CFString>().ok()?;
    Some(value.to_string())
}

fn rectangle(entry: &Entry, key: &CFString) -> Option<CGRect> {
    let value = entry.get(key)?.downcast::<CFDictionary>().ok()?;
    let mut rect = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(0.0, 0.0));
    // SAFETY: the bounds of a window are the dictionary this call reads,
    // and any other makes it answer false; the rectangle is a local.
    unsafe { CGRectMakeWithDictionaryRepresentation(Some(&value), &raw mut rect) }.then_some(rect)
}

/// The file name of a process's program, which unlike the application's
/// name does not follow the system's language. Empty when unknown.
fn image_name(process_id: i32) -> String {
    let mut path = vec![0_u8; 4 * 1024];
    let room = u32::try_from(path.len()).unwrap_or(0);
    // SAFETY: the buffer has `room` bytes; the call writes no more and
    // answers how many.
    let written: c_int = unsafe { libc::proc_pidpath(process_id, path.as_mut_ptr().cast(), room) };
    let written = usize::try_from(written).unwrap_or(0).min(path.len());
    let path = String::from_utf8_lossy(&path[..written]);
    path.rsplit('/').next().unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests {
    use super::super::displays::sample;
    use super::*;

    fn window() -> Window {
        Window {
            number: 0x2A,
            process_id: 7,
            title: Some("Notes".to_owned()),
            application: "Notes".to_owned(),
            bounds: DesktopRect::new(10, 40, 400, 300),
            layer: 0,
            visible: true,
            on_screen: true,
        }
    }

    fn screens() -> Vec<Display> {
        vec![sample(1, DesktopRect::new(0, 0, 1512, 982), 2)]
    }

    #[test]
    fn only_windows_a_user_could_pick_are_listed() {
        let listed = |window: &Window| pickable(window, 99, &screens(), true);
        assert!(listed(&window()));
        assert!(listed(&Window {
            layer: 3,
            ..window()
        }));
        for hidden in [
            Window {
                layer: 25,
                ..window()
            },
            Window {
                visible: false,
                ..window()
            },
            Window {
                on_screen: false,
                ..window()
            },
            Window {
                title: Some("  ".to_owned()),
                ..window()
            },
            Window {
                title: None,
                ..window()
            },
            Window {
                bounds: DesktopRect::new(0, 0, 0, 10),
                ..window()
            },
            Window {
                process_id: 99,
                ..window()
            },
        ] {
            assert!(!listed(&hidden), "{hidden:?}");
        }
    }

    #[test]
    fn a_full_screen_application_on_its_own_desktop_is_listed() {
        for height in [982, 950] {
            let window = Window {
                on_screen: false,
                bounds: DesktopRect::new(0, 982 - i32::try_from(height).unwrap(), 1512, height),
                ..window()
            };
            assert!(pickable(&window, 99, &screens(), true), "{height}");
        }
    }

    #[test]
    fn without_the_permission_a_window_goes_by_its_application() {
        let untitled = Window {
            title: None,
            ..window()
        };
        assert!(pickable(&untitled, 99, &screens(), false));
        let listed = descriptor(&untitled, "Notes", &screens());
        assert_eq!(listed.display_name, "Notes");
        assert_eq!(listed.native_resolution, Some((800, 600)));
        assert_eq!(listed.id.as_str(), "macos.window:2a:7?image=Notes&class=");
    }

    #[test]
    fn a_program_is_named_by_its_file() {
        let own = image_name(i32::try_from(std::process::id()).unwrap());
        assert!(own.starts_with("openrecord_capture"), "{own}");
        assert_eq!(image_name(-1), "");
    }

    /// Asks the real window server, whatever it shows.
    #[test]
    fn a_window_that_does_not_exist_is_not_found() {
        assert_eq!(find(u32::MAX), None);
    }
}
