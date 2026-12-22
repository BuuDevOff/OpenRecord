//! Top-level window enumeration for window capture (TASK.md 4.1b).
//!
//! A window is listed when a user could pick it: visible, not cloaked (a
//! window on another virtual desktop, or a suspended UWP frame), not a
//! tool window (floating palettes, tray helpers), with a title and an
//! area, and not one of this process's own windows. Titles are user
//! content: they go into source descriptors and nowhere else, never into
//! logs or errors.
//!
//! Each window also carries its stable identity, the file name of its
//! process's image and its class name, which the source key keeps so that
//! the window can be found again after a restart (ADR-0140).

use std::ffi::c_void;

use openrecord_application::ports::capture::DesktopRect;
use openrecord_application::services::window_keys::WindowIdentity;
use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindowLongW, GetWindowRect, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, IsWindow, IsWindowVisible, GWL_EXSTYLE, GWL_STYLE,
    WS_CAPTION, WS_CHILD, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_MAXIMIZE,
};

/// One top-level window.
#[derive(Debug, Clone)]
pub(super) struct TopWindow {
    /// The window handle, as an integer so that it can cross threads.
    pub handle: isize,
    /// The process that owns the window. With the handle it makes the
    /// source key, so a handle reused by a later window of another process
    /// does not match.
    pub process_id: u32,
    /// The title. User content: never log it.
    pub title: String,
    /// Size of the window's visible frame, in pixels, when known.
    pub size: Option<(u32, u32)>,
    /// The process image's file name and the window class, which outlive
    /// the handle.
    pub identity: WindowIdentity,
}

/// What decides whether a window is listed.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Facts {
    pub visible: bool,
    pub cloaked: bool,
    pub tool: bool,
    pub child: bool,
    pub own_process: bool,
    pub has_title: bool,
    pub has_area: bool,
}

impl Facts {
    /// Whether a user could pick this window for capture.
    pub(super) fn capturable(self) -> bool {
        self.visible
            && !self.cloaked
            && !self.tool
            && !self.child
            && !self.own_process
            && self.has_title
            && self.has_area
    }
}

/// The capturable top-level windows, front to back.
pub(super) fn enumerate() -> Vec<TopWindow> {
    let own = std::process::id();
    let mut images = ImageNames::default();
    handles()
        .into_iter()
        .filter_map(|handle| listed(handle, own, &mut images))
        .collect()
}

/// Every top-level window, front to back; none when they cannot be listed.
fn handles() -> Vec<isize> {
    let mut handles: Vec<isize> = Vec::new();
    // SAFETY: `collect` only runs during this call and writes through the
    // pointer to `handles`, which outlives the enumeration.
    let enumerated = unsafe {
        EnumWindows(
            Some(collect),
            LPARAM(std::ptr::addr_of_mut!(handles) as isize),
        )
    };
    if enumerated.is_err() {
        return Vec::new();
    }
    handles
}

/// The front-most window a user could pick that covers one of `displays`
/// whole: a game, or any program, in full screen. Without a frame or the
/// maximized style, and not the desktop itself, which covers every
/// display.
pub(super) fn front_covering(displays: &[DesktopRect]) -> Option<TopWindow> {
    let own = std::process::id();
    let mut images = ImageNames::default();
    handles()
        .into_iter()
        .filter(|&handle| {
            let hwnd = hwnd(handle);
            // SAFETY: plain queries on a window handle.
            let (style, ex_style) = unsafe {
                (
                    GetWindowLongW(hwnd, GWL_STYLE).cast_unsigned(),
                    GetWindowLongW(hwnd, GWL_EXSTYLE).cast_unsigned(),
                )
            };
            takes_the_screen(style, ex_style)
                && frame_rect(hwnd).is_some_and(|frame| covers(frame, displays))
                && !is_desktop(&class_name(hwnd))
        })
        .find_map(|handle| listed(handle, own, &mut images))
}

/// Whether a window of these styles can be a program in full screen: no
/// title bar, not maximized, and not an overlay, which lets clicks through
/// or never takes the focus.
fn takes_the_screen(style: u32, ex_style: u32) -> bool {
    let framed = style & WS_CAPTION.0 == WS_CAPTION.0 || style & WS_MAXIMIZE.0 != 0;
    let overlay = ex_style & (WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0) != 0;
    !framed && !overlay
}

/// Whether `frame` fills one of `displays`.
fn covers(frame: RECT, displays: &[DesktopRect]) -> bool {
    displays.iter().any(|display| {
        let end = |start: i32, size: u32| start.saturating_add_unsigned(size);
        display.width > 0
            && frame.left <= display.x
            && frame.top <= display.y
            && frame.right >= end(display.x, display.width)
            && frame.bottom >= end(display.y, display.height)
    })
}

/// Whether `class` is one of the windows Explorer draws the desktop in.
fn is_desktop(class: &str) -> bool {
    matches!(class, "Progman" | "WorkerW")
}

/// Image file names by process id, read once per process during one
/// enumeration: many windows often share a process.
#[derive(Default)]
struct ImageNames(Vec<(u32, String)>);

impl ImageNames {
    fn of(&mut self, process_id: u32) -> String {
        if let Some((_, name)) = self.0.iter().find(|(id, _)| *id == process_id) {
            return name.clone();
        }
        let name = image_name(process_id);
        self.0.push((process_id, name.clone()));
        name
    }
}

/// The window `handle`, if a user could pick it. The facts are read from
/// the cheapest to the dearest and the window is refused at the first
/// that fails; the ones not read yet count as passing. The title comes
/// last, and never for this process's own windows: reading the title of
/// one of them sends `WM_GETTEXT` to its thread, which may be busy. The
/// identity is read only for a window that is listed.
fn listed(handle: isize, own_process: u32, images: &mut ImageNames) -> Option<TopWindow> {
    let hwnd = hwnd(handle);
    let process_id = process_of(hwnd)?;
    // SAFETY: plain queries on a window handle; a vanished window reads as
    // invisible and without styles.
    let (visible, style, ex_style) = unsafe {
        (
            IsWindowVisible(hwnd).as_bool(),
            GetWindowLongW(hwnd, GWL_STYLE).cast_unsigned(),
            GetWindowLongW(hwnd, GWL_EXSTYLE).cast_unsigned(),
        )
    };
    let mut facts = Facts {
        visible,
        cloaked: false,
        tool: ex_style & WS_EX_TOOLWINDOW.0 != 0,
        child: style & WS_CHILD.0 != 0,
        own_process: process_id == own_process,
        has_title: true,
        has_area: true,
    };
    if !facts.capturable() {
        return None;
    }
    facts.cloaked = cloaked(hwnd);
    let size = frame_size(hwnd);
    facts.has_area = size.is_some_and(|(width, height)| width > 0 && height > 0);
    if !facts.capturable() {
        return None;
    }
    let title = title(hwnd);
    facts.has_title = !title.trim().is_empty();
    if !facts.capturable() {
        return None;
    }
    Some(TopWindow {
        handle,
        process_id,
        title,
        size,
        identity: WindowIdentity::new(&images.of(process_id), &class_name(hwnd)),
    })
}

/// Any top-level window that still exists, whether or not it would be
/// listed.
pub(super) fn describe(handle: isize) -> Option<TopWindow> {
    let hwnd = hwnd(handle);
    if !exists(hwnd) {
        return None;
    }
    let process_id = process_of(hwnd)?;
    Some(TopWindow {
        handle,
        process_id,
        title: title(hwnd),
        size: frame_size(hwnd),
        identity: WindowIdentity::new(&image_name(process_id), &class_name(hwnd)),
    })
}

/// Whether the window `handle` still exists and still belongs to
/// `process_id`: two plain user32 queries, cheap enough to repeat a few
/// times a second.
pub(super) fn still_open(handle: isize, process_id: u32) -> bool {
    let hwnd = hwnd(handle);
    exists(hwnd) && process_of(hwnd) == Some(process_id)
}

/// The process that owns `hwnd`, or `None` when it names no window.
fn process_of(hwnd: HWND) -> Option<u32> {
    let mut process_id = 0_u32;
    // SAFETY: the call accepts any handle (it returns 0 for one that names
    // no window) and the out-pointer is valid for one write.
    let thread = unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut process_id)) };
    (thread != 0).then_some(process_id)
}

/// The window handle `handle` stands for.
pub(super) fn hwnd(handle: isize) -> HWND {
    HWND(handle as *mut c_void)
}

fn exists(hwnd: HWND) -> bool {
    // SAFETY: IsWindow accepts any value and only reports whether it names
    // a window.
    unsafe { IsWindow(Some(hwnd)) }.as_bool()
}

unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
    // SAFETY: `data` is the address of the `Vec` passed by `enumerate`,
    // alive and not otherwise borrowed for the whole enumeration.
    let handles = unsafe { &mut *(data.0 as *mut Vec<isize>) };
    handles.push(hwnd.0 as isize);
    BOOL::from(true)
}

/// Whether DWM hides the window: on another virtual desktop, or a UWP
/// frame whose app is suspended. A failed query reads as not cloaked.
fn cloaked(hwnd: HWND) -> bool {
    let mut value = 0_u32;
    // SAFETY: DWMWA_CLOAKED writes one u32 into `value`, whose size is
    // passed.
    let read = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut value).cast::<c_void>(),
            u32::try_from(std::mem::size_of::<u32>()).unwrap_or(4),
        )
    };
    read.is_ok() && value != 0
}

fn title(hwnd: HWND) -> String {
    // SAFETY: plain query on a window handle.
    let len = unsafe { GetWindowTextLengthW(hwnd) };
    let Ok(len) = usize::try_from(len) else {
        return String::new();
    };
    if len == 0 {
        return String::new();
    }
    let mut buffer = vec![0_u16; len + 1];
    // SAFETY: the buffer is writable for its whole length, which the call
    // receives with it.
    let copied = unsafe { GetWindowTextW(hwnd, &mut buffer) };
    let copied = usize::try_from(copied).unwrap_or(0).min(len);
    String::from_utf16_lossy(&buffer[..copied])
}

/// The class name of `hwnd`, or an empty string when it cannot be read.
fn class_name(hwnd: HWND) -> String {
    // Class names hold at most 256 characters.
    let mut buffer = [0_u16; 257];
    // SAFETY: the buffer is writable for its whole length, which the call
    // receives with it; a handle that names no window reads as 0.
    let copied = unsafe { GetClassNameW(hwnd, &mut buffer) };
    let copied = usize::try_from(copied).unwrap_or(0).min(buffer.len());
    String::from_utf16_lossy(&buffer[..copied])
}

/// The file name (without its folder) of the image of process
/// `process_id`, or an empty string when it cannot be read: a process of
/// higher integrity or a protected one refuses even the limited query.
fn image_name(process_id: u32) -> String {
    // SAFETY: the limited query right is enough for the image name; the
    // handle is closed below.
    let Ok(process) =
        (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id) })
    else {
        return String::new();
    };
    let mut buffer = vec![0_u16; 1024];
    let mut len = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
    // SAFETY: the buffer is writable for `len` characters, and `len`
    // receives how many were written.
    let read = unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &raw mut len,
        )
    };
    // SAFETY: `process` was opened above and is closed once.
    let _ = unsafe { CloseHandle(process) };
    if read.is_err() {
        return String::new();
    }
    let len = usize::try_from(len).unwrap_or(0).min(buffer.len());
    file_name(&String::from_utf16_lossy(&buffer[..len])).to_owned()
}

/// The last component of a Windows path.
fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// Size of the visible frame.
fn frame_size(hwnd: HWND) -> Option<(u32, u32)> {
    let rect = frame_rect(hwnd)?;
    let width = u32::try_from(rect.right.checked_sub(rect.left)?).ok()?;
    let height = u32::try_from(rect.bottom.checked_sub(rect.top)?).ok()?;
    Some((width, height))
}

/// The visible frame (without the invisible resize borders), or the window
/// rectangle when DWM cannot tell.
fn frame_rect(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    // SAFETY: DWMWA_EXTENDED_FRAME_BOUNDS writes one RECT into `rect`,
    // whose size is passed.
    let from_dwm = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut rect).cast::<c_void>(),
            u32::try_from(std::mem::size_of::<RECT>()).ok()?,
        )
    };
    if from_dwm.is_err() {
        // SAFETY: `rect` is valid for one write.
        unsafe { GetWindowRect(hwnd, &raw mut rect) }.ok()?;
    }
    Some(rect)
}

#[cfg(test)]
mod tests {
    use windows::Win32::UI::WindowsAndMessaging::{WS_POPUP, WS_VISIBLE};

    use super::*;

    const LISTED: Facts = Facts {
        visible: true,
        cloaked: false,
        tool: false,
        child: false,
        own_process: false,
        has_title: true,
        has_area: true,
    };

    #[test]
    fn a_full_screen_program_fills_a_display_without_a_frame() {
        // Two displays side by side, the second to the left of the first.
        let displays = [
            DesktopRect::new(0, 0, 2560, 1440),
            DesktopRect::new(-1920, 180, 1920, 1080),
        ];
        let rect = |left, top, right, bottom| RECT {
            left,
            top,
            right,
            bottom,
        };
        assert!(covers(rect(0, 0, 2560, 1440), &displays));
        assert!(covers(rect(-1920, 180, 0, 1260), &displays));
        assert!(covers(rect(-1920, 0, 2560, 1440), &displays), "over both");
        // The taskbar shows, or the window is elsewhere.
        assert!(!covers(rect(0, 0, 2560, 1400), &displays));
        assert!(!covers(rect(-1920, 0, 0, 1080), &displays));
        assert!(!covers(rect(0, 0, 0, 0), &[]));

        let popup = WS_POPUP.0 | WS_VISIBLE.0;
        assert!(takes_the_screen(popup, 0));
        assert!(!takes_the_screen(popup | WS_CAPTION.0, 0));
        assert!(!takes_the_screen(popup | WS_MAXIMIZE.0, 0));
        assert!(!takes_the_screen(popup, WS_EX_TRANSPARENT.0));
        assert!(!takes_the_screen(popup, WS_EX_NOACTIVATE.0));
        assert!(is_desktop("Progman") && is_desktop("WorkerW") && !is_desktop("Game"));
    }

    /// Asks the machine's own desktop, whatever it shows.
    #[test]
    fn no_display_has_no_full_screen_window() {
        assert!(front_covering(&[]).is_none());
    }

    #[test]
    fn only_visible_uncloaked_titled_windows_of_other_processes_are_listed() {
        assert!(LISTED.capturable());
        let refused = [
            Facts {
                visible: false,
                ..LISTED
            },
            Facts {
                cloaked: true,
                ..LISTED
            },
            Facts {
                tool: true,
                ..LISTED
            },
            Facts {
                child: true,
                ..LISTED
            },
            Facts {
                own_process: true,
                ..LISTED
            },
            Facts {
                has_title: false,
                ..LISTED
            },
            Facts {
                has_area: false,
                ..LISTED
            },
        ];
        for facts in refused {
            assert!(!facts.capturable(), "{facts:?}");
        }
    }

    #[test]
    fn a_handle_that_names_no_window_is_not_described() {
        assert!(describe(0).is_none());
        assert!(!still_open(0, std::process::id()));
    }

    #[test]
    fn the_image_name_is_the_file_name_of_the_process_image() {
        let exe = std::env::current_exe().expect("the test's own path");
        let expected = exe.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(image_name(std::process::id()), expected);
        // No process has id 0 that can be opened this way.
        assert_eq!(image_name(0), "");
        assert_eq!(file_name(r"C:\Program Files\App\app.exe"), "app.exe");
        assert_eq!(file_name("app.exe"), "app.exe");
    }

    #[test]
    fn the_desktop_window_is_described_with_its_class() {
        use windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow;
        // SAFETY: GetDesktopWindow has no preconditions.
        let desktop = unsafe { GetDesktopWindow() };
        assert_eq!(class_name(desktop), "#32769");
        let described = describe(desktop.0 as isize).expect("the desktop window exists");
        assert_eq!(described.identity.class, "#32769");
        assert_eq!(class_name(hwnd(0)), "");
    }
}
