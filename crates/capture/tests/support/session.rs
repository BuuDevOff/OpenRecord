//! Whether Windows captures any window of the session a test runs in.
//!
//! On the Windows CI runner `CreateForWindow` answers `E_INVALIDARG` for a
//! window that is open and shown. The same answer about a window of a
//! user's session is a failure, so a test that meets it asks Windows about
//! every other window shown in the session: only where it takes none is
//! there nothing to capture. Where no other window is shown, that proves
//! nothing, and the refusal passes on the CI runner alone. A window made a
//! moment ago is asked about again first.

use std::io::Write;
use std::time::{Duration, Instant};

use openrecord_application::ports::capture::CaptureError;
use windows::core::{w, BOOL};
use windows::Graphics::Capture::GraphicsCaptureItem;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONULL};
use windows::Win32::System::RemoteDesktop::{ProcessIdToSessionId, WTSGetActiveConsoleSessionId};
use windows::Win32::System::StationsAndDesktops::{
    GetProcessWindowStation, GetUserObjectInformationW, UOI_FLAGS, USEROBJECTFLAGS,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, EnumWindows, GetClassNameW, GetDesktopWindow, GetSystemMetrics,
    GetWindowLongW, GetWindowRect, IsWindowVisible, ShowWindow, GWL_EXSTYLE, GWL_STYLE,
    SM_CMONITORS, SM_REMOTESESSION, SW_SHOWNOACTIVATE, WINDOW_EX_STYLE, WINDOW_STYLE,
    WS_EX_NOACTIVATE, WS_OVERLAPPEDWINDOW, WS_POPUP,
};

/// How long a window refused is asked about again.
const AGAIN: Duration = Duration::from_secs(5);

/// The flag of a window station that shows its windows (`WSF_VISIBLE`,
/// winuser.h).
const STATION_VISIBLE: u32 = 1;

/// The extended style of a test's window. On a user's desktop it can never
/// be activated and has no button on the taskbar. The CI runner's Windows
/// makes no capture item of such a window, wherever it is and whatever its
/// frame, and makes one of the same window without the style ([`variants`]
/// said so); nobody uses that desktop.
pub fn window_style() -> WINDOW_EX_STYLE {
    if std::env::var_os("CI").is_some() {
        WINDOW_EX_STYLE(0)
    } else {
        WS_EX_NOACTIVATE
    }
}

/// Whether Windows makes a capture item of `window`.
fn taken(window: HWND) -> bool {
    let Ok(interop) = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
    else {
        return false;
    };
    // SAFETY: any handle may be asked about; nothing is captured.
    unsafe { interop.CreateForWindow::<GraphicsCaptureItem>(window) }.is_ok()
}

unsafe extern "system" fn collect(window: HWND, data: LPARAM) -> BOOL {
    // SAFETY: `data` is the address of the `Vec` passed by `others`, alive
    // and not otherwise borrowed for the whole enumeration.
    let windows = unsafe { &mut *(data.0 as *mut Vec<HWND>) };
    // SAFETY: a plain query on a window handle.
    if unsafe { IsWindowVisible(window) }.as_bool() {
        windows.push(window);
    }
    BOOL::from(true)
}

/// Every other window shown in the session.
fn others(window: HWND) -> Vec<HWND> {
    let mut windows: Vec<HWND> = Vec::new();
    // SAFETY: `collect` runs during this call only and writes through the
    // pointer to `windows`, which outlives it.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut windows as isize)) };
    windows.retain(|other| *other != window);
    windows
}

/// What may decide whether Windows captures `window`, for a message. No
/// title: it is user content.
fn facts(window: HWND) -> String {
    let mut session = 0;
    let mut flags = USEROBJECTFLAGS::default();
    let mut cloaked = 0_u32;
    // SAFETY: plain queries; every out-pointer is valid and given with the
    // size of what it points to; the station's handle is the process's own.
    unsafe {
        let _ = ProcessIdToSessionId(std::process::id(), &raw mut session);
        if let Ok(station) = GetProcessWindowStation() {
            let _ = GetUserObjectInformationW(
                HANDLE(station.0),
                UOI_FLAGS,
                Some((&raw mut flags).cast()),
                u32::try_from(std::mem::size_of::<USEROBJECTFLAGS>()).unwrap(),
                None,
            );
        }
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        format!(
            "session {session}, the console's is {}, remote {}, {} displays, the window station \
             shows windows: {}, the test window is shown: {}, cloaked {cloaked}, Windows \
             captures the desktop's window: {}",
            WTSGetActiveConsoleSessionId().cast_signed(),
            GetSystemMetrics(SM_REMOTESESSION) != 0,
            GetSystemMetrics(SM_CMONITORS),
            flags.dwFlags & STATION_VISIBLE != 0,
            IsWindowVisible(window).as_bool(),
            taken(GetDesktopWindow()),
        )
    }
}

/// How `window` differs from another, and whether Windows captures it: its
/// class, styles, place and state. Never its title.
fn described(window: HWND) -> String {
    let mut class = [0_u16; 257];
    let mut place = RECT::default();
    let mut cloaked = 0_u32;
    // SAFETY: plain queries on a window handle; every out-pointer is valid
    // and given with the size of what it points to.
    unsafe {
        let length = usize::try_from(GetClassNameW(window, &mut class)).unwrap_or(0);
        let _ = GetWindowRect(window, &raw mut place);
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        format!(
            "{} {}: style {:#010x}, {:#010x}, {}x{} at {},{}, on a display: {}, cloaked {cloaked}",
            if taken(window) { "taken" } else { "refused" },
            String::from_utf16_lossy(&class[..length.min(class.len())]),
            GetWindowLongW(window, GWL_STYLE),
            GetWindowLongW(window, GWL_EXSTYLE),
            place.right - place.left,
            place.bottom - place.top,
            place.left,
            place.top,
            !MonitorFromWindow(window, MONITOR_DEFAULTTONULL).is_invalid(),
        )
    }
}

/// What Windows says of windows made here that differ from the test's by one
/// thing at a time. Some are on a display: for the CI runner only.
fn variants() -> Vec<String> {
    let far = -20_000;
    [
        ("as the test's", window_style(), WS_POPUP, far),
        ("never activated", WS_EX_NOACTIVATE, WS_POPUP, far),
        ("framed", WS_EX_NOACTIVATE, WS_OVERLAPPEDWINDOW, far),
        ("on a display", WS_EX_NOACTIVATE, WS_POPUP, 10),
        ("activated, on a display", WINDOW_EX_STYLE(0), WS_POPUP, 10),
        (
            "framed, on a display",
            WINDOW_EX_STYLE(0),
            WS_OVERLAPPEDWINDOW,
            10,
        ),
    ]
    .into_iter()
    .map(|(name, ex_style, style, at)| made(name, ex_style, style, at))
    .collect()
}

/// A window made, asked about and destroyed on this thread.
fn made(name: &str, ex_style: WINDOW_EX_STYLE, style: WINDOW_STYLE, at: i32) -> String {
    // SAFETY: plain window creation from a class of the system, on the
    // thread that destroys it.
    unsafe {
        let window = CreateWindowExW(
            ex_style,
            w!("STATIC"),
            w!("Open Record capture test window"),
            style,
            at,
            at,
            320,
            240,
            None,
            None,
            None,
            None,
        );
        let Ok(window) = window else {
            return format!("{name}: not made");
        };
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        // As long as a new window may need to be known to the compositor.
        std::thread::sleep(Duration::from_millis(300));
        let said = format!("{name}: {}", described(window));
        let _ = DestroyWindow(window);
        said
    }
}

/// `open` of `window`, a shown window of the test. `None`, said on the
/// log, where Windows captures no window of this session.
///
/// # Panics
///
/// When `window` is refused though Windows captures another one, or for
/// another reason.
pub fn open_or_say<T>(window: isize, open: impl Fn() -> Result<T, CaptureError>) -> Option<T> {
    let window = HWND(window as *mut std::ffi::c_void);
    let asked = Instant::now();
    let refused = loop {
        match open() {
            Ok(opened) => {
                if asked.elapsed() > Duration::from_millis(500) {
                    say(&format!(
                        "the window was taken only after {:?}",
                        asked.elapsed()
                    ));
                }
                return Some(opened);
            }
            // `E_INVALIDARG`, from `CreateForWindow`, for an open window.
            Err(error @ CaptureError::WindowRefused) => {
                if asked.elapsed() >= AGAIN {
                    break error;
                }
            }
            Err(error) => panic!("open the window: {error:?} ({})", facts(window)),
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let others = others(window);
    let captured = others.iter().filter(|other| taken(**other)).count();
    let facts = facts(window);
    let on_ci = std::env::var_os("CI").is_some();
    if captured > 0 || !on_ci && others.is_empty() {
        let mut lines: Vec<String> = others.iter().map(|other| described(*other)).collect();
        if on_ci {
            lines.extend(variants());
        }
        panic!(
            "Windows refuses the test's window and takes {captured} of {} others: {refused:?} \
             ({facts})\nthe test's: {}\n{}",
            others.len(),
            described(window),
            lines.join("\n")
        );
    }
    say(&format!(
        "SKIPPED: Windows captures no window of this session, none of {} others either: \
         {refused} ({facts})",
        others.len()
    ));
    None
}

/// Past the test harness, which keeps the output of a test that passes: a
/// run that captured nothing must show in its log.
fn say(what: &str) {
    let _ = writeln!(std::io::stderr(), "{what}");
}
