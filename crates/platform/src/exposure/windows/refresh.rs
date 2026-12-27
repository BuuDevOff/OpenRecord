//! The refresh rate of the display a window is on (ADR-0372).
//!
//! The display is the one that holds most of the window itself. The rate is
//! the exact one of its current mode (60000/1001, not 59), or the whole
//! number GDI gives when Windows tells no other, as in a remote session.
//!
//! Sources:
//! - `MonitorFromWindow`, the display with the largest part of the window:
//!   <https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-monitorfromwindow>
//! - `QueryDisplayConfig` and `DISPLAYCONFIG_PATH_TARGET_INFO`:
//!   <https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-querydisplayconfig>
//! - `DEVMODEW::dmDisplayFrequency`, 0 and 1 for the hardware's default:
//!   <https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-devmodew>

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::collections::HashMap;
use std::time::{Duration, Instant};

use ::windows::core::PCWSTR;
use ::windows::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig,
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER,
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME,
    QDC_ONLY_ACTIVE_PATHS,
};
use ::windows::Win32::Foundation::ERROR_SUCCESS;
use ::windows::Win32::Graphics::Gdi::{
    EnumDisplaySettingsW, GetMonitorInfoW, MonitorFromWindow, DEVMODEW, ENUM_CURRENT_SETTINGS,
    HMONITOR, MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONULL,
};
use openrecord_application::ports::exposure::{FrameRate, NativeWindow};

use super::ffi::{hwnd, size_u32};

/// A display's GDI name, zero-terminated.
type DeviceName = [u16; 32];

/// How long a rate is trusted. `WM_DISPLAYCHANGE` is documented for a
/// change of resolution only: should one of the rate alone come without it,
/// the next window event after this long finds it. Nothing wakes for it.
const TRUSTED: Duration = Duration::from_secs(2);

/// The rates of the displays windows were on, kept for [`TRUSTED`].
#[derive(Debug, Default)]
pub(super) struct RefreshRates {
    /// By `HMONITOR`, with when it was read; `None` for a display whose
    /// rate Windows does not say.
    known: HashMap<isize, (Instant, Option<FrameRate>)>,
}

impl RefreshRates {
    /// The rate of the display that holds most of `window`; `None` when it
    /// is on none, or when Windows does not say.
    pub(super) fn of(&mut self, window: NativeWindow) -> Option<FrameRate> {
        // SAFETY: reads where any window is; null for one that is gone or
        // on no display.
        let monitor = unsafe { MonitorFromWindow(hwnd(window), MONITOR_DEFAULTTONULL) };
        if monitor.is_invalid() {
            return None;
        }
        let known = self.known.get(&(monitor.0 as isize));
        if let Some((_, rate)) = known.filter(|(at, _)| at.elapsed() < TRUSTED) {
            return *rate;
        }
        let rate = read(monitor);
        self.known
            .insert(monitor.0 as isize, (Instant::now(), rate));
        rate
    }

    /// The displays changed: read them again when next asked.
    pub(super) fn forget(&mut self) {
        self.known.clear();
    }
}

fn read(monitor: HMONITOR) -> Option<FrameRate> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_u32::<MONITORINFOEXW>();
    // SAFETY: `info` is a MONITORINFOEXW, as its `cbSize` says, whose first
    // field is the MONITORINFO the call takes.
    let named =
        unsafe { GetMonitorInfoW(monitor, (&raw mut info).cast::<MONITORINFO>()) }.as_bool();
    if !named {
        return None;
    }
    exact(&info.szDevice).or_else(|| whole(&info.szDevice))
}

/// The rate of the active mode of the display named `device`.
fn exact(device: &DeviceName) -> Option<FrameRate> {
    let (mut paths, mut modes) = (0_u32, 0_u32);
    // SAFETY: two valid counts to write to.
    let sized = unsafe {
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &raw mut paths, &raw mut modes)
    };
    if sized != ERROR_SUCCESS {
        return None;
    }
    let mut path = vec![DISPLAYCONFIG_PATH_INFO::default(); usize::try_from(paths).ok()?];
    let mut mode = vec![DISPLAYCONFIG_MODE_INFO::default(); usize::try_from(modes).ok()?];
    // SAFETY: two arrays of as many elements as the counts say, which the
    // call lowers to what it wrote. It fails when the displays changed in
    // between; WM_DISPLAYCHANGE has them read again.
    let queried = unsafe {
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &raw mut paths,
            path.as_mut_ptr(),
            &raw mut modes,
            mode.as_mut_ptr(),
            None,
        )
    };
    if queried != ERROR_SUCCESS {
        return None;
    }
    path.truncate(usize::try_from(paths).ok()?);
    let shown = path.iter().find(|path| {
        let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: size_u32::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>(),
                adapterId: path.sourceInfo.adapterId,
                id: path.sourceInfo.id,
            },
            ..DISPLAYCONFIG_SOURCE_DEVICE_NAME::default()
        };
        // SAFETY: a request whose header says its kind and its size.
        let read = unsafe { DisplayConfigGetDeviceInfo(&raw mut source.header) };
        read == 0 && source.viewGdiDeviceName == *device
    })?;
    let rate = shown.targetInfo.refreshRate;
    plausible(FrameRate {
        num: rate.Numerator,
        den: rate.Denominator,
    })
}

/// The same as a whole number, 59 for 59.94.
fn whole(device: &DeviceName) -> Option<FrameRate> {
    let mut mode = DEVMODEW {
        dmSize: u16::try_from(size_of::<DEVMODEW>()).ok()?,
        ..DEVMODEW::default()
    };
    // SAFETY: a zero-terminated name, and a DEVMODEW of the size it says to
    // write to.
    let read = unsafe {
        EnumDisplaySettingsW(
            PCWSTR(device.as_ptr()),
            ENUM_CURRENT_SETTINGS,
            &raw mut mode,
        )
    }
    .as_bool();
    plausible(FrameRate {
        num: if read { mode.dmDisplayFrequency } else { 0 },
        den: 1,
    })
}

/// `rate` when it is one: 0 and 1 stand for the hardware's default.
fn plausible(rate: FrameRate) -> Option<FrameRate> {
    (rate.is_valid() && rate.exceeds(FrameRate { num: 1, den: 1 })).then_some(rate)
}

#[cfg(test)]
mod tests {
    use ::windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow;

    use super::*;

    #[test]
    fn the_hardware_s_default_is_no_rate() {
        let rate = |num, den| plausible(FrameRate { num, den });
        assert_eq!(rate(0, 1), None);
        assert_eq!(rate(1, 1), None);
        assert_eq!(rate(60, 0), None);
        assert_eq!(
            rate(60_000, 1_001),
            Some(FrameRate {
                num: 60_000,
                den: 1_001
            })
        );
    }

    /// Reads the display the desktop's own window is on, and shows nothing.
    #[test]
    fn the_display_of_a_window_has_the_rate_gdi_rounds() {
        // SAFETY: no argument; the desktop window always exists.
        let desktop = NativeWindow::from_raw(unsafe { GetDesktopWindow() }.0 as isize);
        let mut rates = RefreshRates::default();
        let started = Instant::now();
        let rate = rates.of(desktop);
        println!("{rate:?}, read in {:?}", started.elapsed());
        let started = Instant::now();
        assert_eq!(rates.of(desktop), rate);
        println!("again in {:?}", started.elapsed());
        // A machine without a display says none.
        if let Some(rate) = rate {
            assert!(rate.num / rate.den < 2_000, "{rate:?}");
        }
        rates.forget();
        assert_eq!(rates.of(desktop), rate);
        assert_eq!(rates.of(NativeWindow::from_raw(0)), None, "no such window");
    }
}
