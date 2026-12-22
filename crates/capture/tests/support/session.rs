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
use windows::core::BOOL;
use windows::Graphics::Capture::GraphicsCaptureItem;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::RemoteDesktop::{ProcessIdToSessionId, WTSGetActiveConsoleSessionId};
use windows::Win32::System::StationsAndDesktops::{
    GetProcessWindowStation, GetUserObjectInformationW, UOI_FLAGS, USEROBJECTFLAGS,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetDesktopWindow, GetSystemMetrics, IsWindowVisible, SM_CMONITORS,
    SM_REMOTESESSION,
};

/// How long a window refused is asked about again.
const AGAIN: Duration = Duration::from_secs(5);

/// The flag of a window station that shows its windows (`WSF_VISIBLE`,
/// winuser.h).
const STATION_VISIBLE: u32 = 1;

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
            // `E_INVALIDARG`, from `CreateForWindow`.
            Err(error) if error.to_string().contains("0x80070057") => {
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
    assert!(
        captured == 0 && (on_ci || !others.is_empty()),
        "Windows refuses the test's window and takes {captured} of {} others: {refused:?} ({facts})",
        others.len()
    );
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
