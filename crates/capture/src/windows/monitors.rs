//! Display enumeration through GDI.

use openrecord_application::ports::capture::DesktopRect;
use windows::core::{BOOL, PCWSTR};
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW, DEVMODEW, ENUM_CURRENT_SETTINGS,
    HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
};

/// `MONITORINFOF_PRIMARY` from WinUser.h.
const MONITORINFOF_PRIMARY: u32 = 1;

/// One attached display.
#[derive(Debug, Clone)]
pub(super) struct Monitor {
    pub handle: HMONITOR,
    /// GDI device name, for example `\\.\DISPLAY1`. Stable for as long as
    /// the display stays attached, unlike the `HMONITOR` handle.
    pub device_name: String,
    pub primary: bool,
    /// Physical resolution of the current display mode.
    pub width: u32,
    pub height: u32,
    pub refresh_hz: u32,
    /// The display's rectangle on the virtual desktop, in the coordinates
    /// the calling thread's DPI awareness sees: physical pixels for a
    /// per-monitor aware thread, scaled ones otherwise.
    pub bounds: DesktopRect,
}

/// Every attached display, primary first.
pub(super) fn enumerate() -> Vec<Monitor> {
    let mut handles: Vec<HMONITOR> = Vec::new();
    // SAFETY: `collect` only runs during this call and writes through the
    // pointer to `handles`, which outlives the enumeration.
    let enumerated = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(collect),
            LPARAM(std::ptr::addr_of_mut!(handles) as isize),
        )
    };
    if !enumerated.as_bool() {
        return Vec::new();
    }
    let mut monitors: Vec<Monitor> = handles.into_iter().filter_map(describe).collect();
    monitors.sort_by_key(|monitor| (!monitor.primary, monitor.device_name.clone()));
    monitors
}

unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    // SAFETY: `data` is the address of the `Vec` passed by `enumerate`,
    // alive and not otherwise borrowed for the whole enumeration.
    let handles = unsafe { &mut *(data.0 as *mut Vec<HMONITOR>) };
    handles.push(monitor);
    BOOL::from(true)
}

fn describe(handle: HMONITOR) -> Option<Monitor> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = u32::try_from(std::mem::size_of::<MONITORINFOEXW>()).ok()?;
    // SAFETY: `info` is a MONITORINFOEXW whose cbSize announces the
    // extended layout, as GetMonitorInfoW requires.
    let found =
        unsafe { GetMonitorInfoW(handle, std::ptr::addr_of_mut!(info).cast::<MONITORINFO>()) };
    if !found.as_bool() {
        return None;
    }

    let mut mode = DEVMODEW {
        dmSize: u16::try_from(std::mem::size_of::<DEVMODEW>()).ok()?,
        ..Default::default()
    };
    // SAFETY: `szDevice` is NUL-terminated by GetMonitorInfoW and `mode`
    // has dmSize set.
    let has_mode = unsafe {
        EnumDisplaySettingsW(
            PCWSTR(info.szDevice.as_ptr()),
            ENUM_CURRENT_SETTINGS,
            &raw mut mode,
        )
    };
    if !has_mode.as_bool() {
        return None;
    }

    let name_len = info
        .szDevice
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(info.szDevice.len());
    Some(Monitor {
        handle,
        device_name: String::from_utf16_lossy(&info.szDevice[..name_len]),
        primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        width: mode.dmPelsWidth,
        height: mode.dmPelsHeight,
        refresh_hz: mode.dmDisplayFrequency,
        bounds: desktop_rect(info.monitorInfo.rcMonitor),
    })
}

/// `rect` as a desktop rectangle; an inverted rectangle is empty.
pub(super) fn desktop_rect(rect: RECT) -> DesktopRect {
    let width = i64::from(rect.right) - i64::from(rect.left);
    let height = i64::from(rect.bottom) - i64::from(rect.top);
    DesktopRect::new(
        rect.left,
        rect.top,
        u32::try_from(width.max(0)).unwrap_or(u32::MAX),
        u32::try_from(height.max(0)).unwrap_or(u32::MAX),
    )
}
