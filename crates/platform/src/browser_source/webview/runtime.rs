//! The WebView2 runtime of the system, and the process's message loop
//! (ADR-0313). This module may use `unsafe`; each block states why it is
//! sound.
//!
//! The runtime is found where Edge's updater writes its folder, and its
//! client library loaded from there, as Microsoft's `WebView2Loader.dll`
//! does. That loader is a file of its own to ship, or a static library of
//! ten megabytes, for this one lookup and one call. The entry point it
//! calls, `CreateWebViewEnvironmentWithOptionsInternal`, is not in the
//! reference: its five arguments were read from the loader of SDK crate
//! `webview2-com-sys` 0.39.1. A runtime without that entry point counts as
//! missing.
//!
//! Nothing here installs, updates or writes anything of the system.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::time::Instant;

use ::windows::core::{s, w, Result, HRESULT, PCWSTR};
use ::windows::Win32::Foundation::{ERROR_SUCCESS, HMODULE};
use ::windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use ::windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_WITH_ALTERED_SEARCH_PATH,
};
use ::windows::Win32::System::Registry::{
    RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_ROUTINE_FLAGS, RRF_RT_REG_SZ,
    RRF_SUBKEY_WOW6432KEY,
};
use ::windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use ::windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MsgWaitForMultipleObjectsEx, PeekMessageW, TranslateMessage, MSG,
    MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT,
};

use super::com::{wide, Handler};

/// Where the updater writes about the runtime's stable channel.
const CLIENT_STATE: PCWSTR =
    w!("Software\\Microsoft\\EdgeUpdate\\ClientState\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}");

/// The value holding the runtime's folder.
const FOLDER_VALUE: PCWSTR = w!("EBWebView");

/// The client library in that folder.
#[cfg(target_arch = "x86_64")]
const CLIENT_LIBRARY: &str = r"EBWebView\x64\EmbeddedBrowserWebView.dll";
#[cfg(target_arch = "aarch64")]
const CLIENT_LIBRARY: &str = r"EBWebView\arm64\EmbeddedBrowserWebView.dll";

/// Arguments of the browser, given through the variable WebView2 reads.
/// Overlays play sounds and videos without a click (the page is muted),
/// and a page no window shows must not be slowed down as a hidden tab.
const BROWSER_ARGUMENTS: &str = "--autoplay-policy=no-user-gesture-required \
     --disable-background-timer-throttling --disable-renderer-backgrounding \
     --disable-backgrounding-occluded-windows";

/// Get this process ready, before anything else runs in it.
///
/// The app starts it with an empty environment, so that nothing of the
/// user's reaches the page. The few variables a browser's processes need
/// are written again; the folders among them are the process's own.
pub(in super::super) fn prepare_process() {
    let mut buffer = [0u16; 260];
    // SAFETY: the buffer is valid for its whole length.
    let length = unsafe { GetSystemWindowsDirectoryW(Some(&mut buffer)) } as usize;
    if let Some(windows) = buffer.get(..length).filter(|name| !name.is_empty()) {
        let windows = String::from_utf16_lossy(windows);
        std::env::set_var("SystemRoot", &windows);
        std::env::set_var("windir", &windows);
        std::env::set_var("SystemDrive", windows.get(..2).unwrap_or("C:"));
        std::env::set_var("PATH", format!(r"{windows}\System32;{windows}"));
    }
    if let Ok(own) = std::env::current_dir() {
        for folder in ["TEMP", "TMP", "LOCALAPPDATA", "APPDATA", "USERPROFILE"] {
            std::env::set_var(folder, &own);
        }
    }
    std::env::set_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", BROWSER_ARGUMENTS);
    // SAFETY: the first use of COM in this thread, which keeps it until
    // the process ends. WebView2 needs a single-threaded apartment.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
}

/// The entry point of the client library: whether a running browser is
/// shared, the kind of runtime (0: installed), the profile's folder, the
/// options (none) and the handler of the environment made.
type CreateEnvironment = unsafe extern "system" fn(
    share_running: bool,
    kind: i32,
    profile: PCWSTR,
    options: *mut c_void,
    handler: *mut c_void,
) -> HRESULT;

/// The runtime's client library, loaded for the life of the process.
pub(super) struct Library {
    create: CreateEnvironment,
}

/// The library of the installed runtime, if there is one.
pub(super) fn library() -> Option<Library> {
    let places = [
        (HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ | RRF_SUBKEY_WOW6432KEY),
        (HKEY_CURRENT_USER, RRF_RT_REG_SZ),
    ];
    places.into_iter().find_map(|(root, flags)| {
        let file = installed_folder(root, flags)?.join(CLIENT_LIBRARY);
        // Whatever the value says, only a file on a disk is loaded.
        if !file.is_absolute() || !file.is_file() {
            return None;
        }
        load(&file)
    })
}

fn installed_folder(root: HKEY, flags: REG_ROUTINE_FLAGS) -> Option<PathBuf> {
    let mut buffer = [0u16; 1024];
    let mut bytes = u32::try_from(std::mem::size_of_val(&buffer)).ok()?;
    // SAFETY: both names are NUL-ended; `bytes` is the size of the buffer,
    // which the call fills with a NUL-ended string at most that long.
    let read = unsafe {
        RegGetValueW(
            root,
            CLIENT_STATE,
            FOLDER_VALUE,
            flags,
            None,
            Some(buffer.as_mut_ptr().cast::<c_void>()),
            Some(&raw mut bytes),
        )
    };
    if read != ERROR_SUCCESS {
        return None;
    }
    let end = buffer.iter().position(|unit| *unit == 0)?;
    let folder = String::from_utf16(&buffer[..end]).ok()?;
    (!folder.is_empty()).then(|| PathBuf::from(folder))
}

fn load(file: &Path) -> Option<Library> {
    let name = wide(file.to_str()?);
    // SAFETY: a NUL-ended absolute path; the library is Microsoft's, found
    // where its installer put it. It is never freed.
    let module: HMODULE =
        unsafe { LoadLibraryExW(PCWSTR(name.as_ptr()), None, LOAD_WITH_ALTERED_SEARCH_PATH) }
            .ok()?;
    // SAFETY: the module stays loaded; the name is NUL-ended.
    let entry =
        unsafe { GetProcAddress(module, s!("CreateWebViewEnvironmentWithOptionsInternal")) }?;
    // SAFETY: the entry point has the signature of `CreateEnvironment`, as
    // Microsoft's loader calls it.
    let create = unsafe {
        std::mem::transmute::<unsafe extern "system" fn() -> isize, CreateEnvironment>(entry)
    };
    Some(Library { create })
}

impl Library {
    /// Make an environment with its profile in `profile`; `handler` gets
    /// it.
    pub(super) fn create_environment(&self, profile: &str, handler: &Handler) -> Result<()> {
        let profile = wide(profile);
        // SAFETY: the entry point of the loaded library; the string is
        // NUL-ended and outlives the call, no options is a value the
        // loader passes too, and the callee takes its own reference to the
        // handler.
        unsafe {
            (self.create)(
                true,
                0,
                PCWSTR(profile.as_ptr()),
                std::ptr::null_mut(),
                handler.as_raw(),
            )
        }
        .ok()
    }
}

/// Run the thread's messages until `until`, or a little past it.
pub(super) fn run_messages(until: Instant) {
    loop {
        let mut message = MSG::default();
        // SAFETY: `message` is valid for each call; the messages of this
        // thread are dispatched to the windows it owns.
        unsafe {
            while PeekMessageW(&raw mut message, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&raw const message);
                DispatchMessageW(&raw const message);
            }
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        // Rounded up: a wait of less than a millisecond would spin.
        let wait = u32::try_from(left.as_millis() + 1).unwrap_or(u32::MAX);
        // SAFETY: no handle is given; the call waits for a message.
        unsafe { MsgWaitForMultipleObjectsEx(None, wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
    }
}
