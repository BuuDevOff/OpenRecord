//! Top-level window enumeration for window capture (TASK.md 4.1b).
//!
//! A window is listed when a user could pick it: visible, not cloaked (a
//! window on another virtual desktop, or a suspended UWP frame), not a
//! tool window (floating palettes, tray helpers), with a title and an
//! area, and not one of this process's own windows. Titles are user
//! content: they go into source descriptors and nowhere else, never into
//! logs or errors.

use std::ffi::c_void;

use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowLongW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsWindow, IsWindowVisible, GWL_EXSTYLE, GWL_STYLE, WS_CHILD,
    WS_EX_TOOLWINDOW,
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
    let own = std::process::id();
    handles
        .into_iter()
        .filter_map(|handle| listed(handle, own))
        .collect()
}

/// The window `handle`, if a user could pick it. The facts are read from
/// the cheapest to the dearest and the window is refused at the first
/// that fails; the ones not read yet count as passing. The title comes
/// last, and never for this process's own windows: reading the title of
/// one of them sends `WM_GETTEXT` to its thread, which may be busy.
fn listed(handle: isize, own_process: u32) -> Option<TopWindow> {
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
    facts.capturable().then_some(TopWindow {
        handle,
        process_id,
        title,
        size,
    })
}

/// Any top-level window that still exists, whether or not it would be
/// listed.
pub(super) fn describe(handle: isize) -> Option<TopWindow> {
    let hwnd = hwnd(handle);
    if !exists(hwnd) {
        return None;
    }
    Some(TopWindow {
        handle,
        process_id: process_of(hwnd)?,
        title: title(hwnd),
        size: frame_size(hwnd),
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

/// Size of the visible frame (without the invisible resize borders), or of
/// the window rectangle when DWM cannot tell.
fn frame_size(hwnd: HWND) -> Option<(u32, u32)> {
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
    let width = u32::try_from(rect.right.checked_sub(rect.left)?).ok()?;
    let height = u32::try_from(rect.bottom.checked_sub(rect.top)?).ok()?;
    Some((width, height))
}

#[cfg(test)]
mod tests {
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
}
