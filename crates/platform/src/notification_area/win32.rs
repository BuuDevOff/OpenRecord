//! The icon, its menu and its message window. The only unsafe code of the
//! notification area.

#![allow(unsafe_code)]
#![deny(clippy::undocumented_unsafe_blocks)]

use std::sync::atomic::Ordering;
use std::sync::mpsc::sync_channel;
use std::sync::Arc;
use std::thread::JoinHandle;

use ::windows::core::{w, HSTRING, PCWSTR};
use ::windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use ::windows::Win32::System::LibraryLoader::GetModuleHandleW;
use ::windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NIM_SETVERSION, NIN_SELECT, NOTIFYICONDATAW, NOTIFYICONDATAW_0,
    NOTIFYICON_VERSION_4,
};
use ::windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics,
    GetWindowLongPtrW, LoadImageW, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SetForegroundWindow, SetMenuDefaultItem, SetWindowLongPtrW,
    ShowWindowAsync, TrackPopupMenuEx, GWLP_USERDATA, HICON, IMAGE_ICON, LR_DEFAULTCOLOR,
    MF_CHECKED, MF_SEPARATOR, MF_STRING, MSG, SM_CXSMICON, SM_CYSMICON, SW_HIDE, SW_SHOW,
    TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, WINDOW_EX_STYLE, WM_APP, WM_CONTEXTMENU,
    WM_DESTROY, WM_NULL, WNDCLASSEXW, WS_OVERLAPPED,
};
use openrecord_application::ports::notification_area::{AreaCommand, NativeWindow};
use tracing::warn;

use super::{lock, Shared};

const CLASS: PCWSTR = w!("OpenRecordNotificationArea");

/// The program's icon: the resource the desktop app embeds.
const ICON: u16 = 1;
/// The icon's number in its window.
const NUMBER: u32 = 1;

/// The icon was pressed.
const PRESSED: u32 = WM_APP + 1;
/// The menu changed.
const REFRESH: u32 = WM_APP + 2;
/// The icon goes.
const END: u32 = WM_APP + 3;
/// `NIN_KEYSELECT`: Enter or Space on the icon.
const KEY_SELECT: u32 = NIN_SELECT + 1;

/// The icon, removed with this value.
pub(super) struct Icon {
    /// The message window, as a number: only messages are posted to it.
    window: isize,
    thread: Option<JoinHandle<()>>,
}

impl Icon {
    /// Put the icon in the area. `None` when the system gives no window for
    /// it.
    pub(super) fn start(shared: Arc<Shared>) -> Option<Self> {
        let (tell, told) = sync_channel(1);
        let thread = std::thread::Builder::new()
            .name("openrecord-area".into())
            .spawn(move || {
                run(&shared, |window| {
                    let _ = tell.send(window);
                });
            })
            .map_err(|error| warn!(%error, "no thread for the notification area"))
            .ok()?;
        let window = told.recv().ok()?;
        Some(Self {
            window,
            thread: Some(thread),
        })
    }

    /// Say the menu again.
    pub(super) fn refresh(&self) {
        self.post(REFRESH);
    }

    fn post(&self, message: u32) {
        let window = HWND(self.window as *mut _);
        // SAFETY: a message without pointers; a window that is gone refuses
        // it.
        let _ = unsafe { PostMessageW(Some(window), message, WPARAM(0), LPARAM(0)) };
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        self.post(END);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Own the icon until its window is destroyed; `tell` gets the window.
fn run(shared: &Arc<Shared>, tell: impl FnOnce(isize)) {
    let Some(window) = message_window() else {
        warn!("no window for the notification area");
        return;
    };
    // SAFETY: this thread's window. `shared` outlives it: the loop below
    // ends once the window is destroyed.
    unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, Arc::as_ptr(shared) as isize) };
    // Before the icon: a taskbar that is starting answers late.
    tell(window.0 as isize);
    add(window, shared);
    let mut message = MSG::default();
    // SAFETY: `message` outlives the calls; only this thread's messages.
    // `GetMessageW` returns 0 at `WM_QUIT` and -1 on an error.
    while unsafe { GetMessageW(&raw mut message, None, 0, 0) }.0 > 0 {
        // SAFETY: a message just read.
        unsafe { DispatchMessageW(&raw const message) };
    }
}

/// A window that never shows. Not a message-only one, which the taskbar
/// would not tell that it started again.
fn message_window() -> Option<HWND> {
    // SAFETY: the handle of this program's own module.
    let instance = unsafe { GetModuleHandleW(None) }.ok()?;
    let class = WNDCLASSEXW {
        cbSize: u32::try_from(size_of::<WNDCLASSEXW>()).unwrap_or(0),
        lpfnWndProc: Some(procedure),
        hInstance: instance.into(),
        lpszClassName: CLASS,
        ..WNDCLASSEXW::default()
    };
    // SAFETY: a complete class whose name and procedure are static. One
    // registered before is refused, and used below.
    unsafe { RegisterClassExW(&raw const class) };
    // SAFETY: a registered class, static strings, no parent and no data.
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            w!("Open Record"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )
    }
    .ok()
}

/// The message the taskbar sends every window as it starts.
fn taskbar_created() -> u32 {
    static MESSAGE: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    // SAFETY: a static string.
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}

/// The icon of `window` as the system knows it, with the title of the menu.
fn data(window: HWND, shared: &Shared) -> NOTIFYICONDATAW {
    let mut data = NOTIFYICONDATAW {
        cbSize: u32::try_from(size_of::<NOTIFYICONDATAW>()).unwrap_or(0),
        hWnd: window,
        uID: NUMBER,
        uFlags: NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
        uCallbackMessage: PRESSED,
        Anonymous: NOTIFYICONDATAW_0 {
            uVersion: NOTIFYICON_VERSION_4,
        },
        ..NOTIFYICONDATAW::default()
    };
    let title: Vec<u16> = lock(&shared.menu).title.encode_utf16().collect();
    // The last one stays 0.
    let room = data.szTip.len() - 1;
    for (into, unit) in data.szTip[..room].iter_mut().zip(title) {
        *into = unit;
    }
    data
}

fn add(window: HWND, shared: &Shared) {
    let mut data = data(window, shared);
    let icon = program_icon();
    if let Some(icon) = icon {
        data.uFlags |= NIF_ICON;
        data.hIcon = icon;
    }
    // SAFETY: a complete structure that outlives the calls; the system
    // copies the icon.
    let added = unsafe {
        let added = Shell_NotifyIconW(NIM_ADD, &raw const data).as_bool();
        if added {
            let _ = Shell_NotifyIconW(NIM_SETVERSION, &raw const data);
        }
        added
    };
    if let Some(icon) = icon {
        // SAFETY: made by `program_icon`, freed once.
        let _ = unsafe { DestroyIcon(icon) };
    }
    if !added {
        warn!("the notification area took no icon");
    }
    shared.shown.store(added, Ordering::Release);
}

fn program_icon() -> Option<HICON> {
    // SAFETY: this program's module and the number of a resource, which
    // `LoadImageW` takes in place of a name.
    unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        let icon = LoadImageW(
            Some(instance.into()),
            PCWSTR(usize::from(ICON) as *const u16),
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_DEFAULTCOLOR,
        )
        .ok()?;
        Some(HICON(icon.0))
    }
}

/// Handles what the message window is sent.
///
/// # Safety
///
/// Called by the system for windows of [`CLASS`] only, whose user data is 0
/// or the [`Shared`] its thread holds.
unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: see above: 0 until `run` sets it, then valid while the window
    // is.
    let shared = unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *const Shared).as_ref() };
    let Some(shared) = shared else {
        // SAFETY: the arguments as they came.
        return unsafe { DefWindowProcW(window, message, wparam, lparam) };
    };
    match message {
        PRESSED => {
            // The event is in the low word.
            match u32::try_from(lparam.0 & 0xFFFF).unwrap_or(0) {
                NIN_SELECT | KEY_SELECT => shared.chosen.post(AreaCommand::Open),
                WM_CONTEXTMENU => ask(window, shared),
                _ => {}
            }
        }
        REFRESH => {
            let data = data(window, shared);
            // SAFETY: a complete structure that outlives the call.
            let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &raw const data) };
        }
        END => {
            // SAFETY: this thread's window.
            let _ = unsafe { DestroyWindow(window) };
        }
        WM_DESTROY => {
            let data = data(window, shared);
            // SAFETY: a complete structure; this thread's message loop ends.
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &raw const data);
                PostQuitMessage(0);
            }
            shared.shown.store(false, Ordering::Release);
        }
        created if created == taskbar_created() => add(window, shared),
        // SAFETY: the arguments as they came.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    LRESULT(0)
}

/// Show the menu at the pointer and post what is chosen.
fn ask(window: HWND, shared: &Shared) {
    // Copied: the menu may be said again while this one stands.
    let menu = lock(&shared.menu).clone();
    let entries = menu.entries();
    // SAFETY: no arguments; destroyed below.
    let Ok(popup) = (unsafe { CreatePopupMenu() }) else {
        return;
    };
    for (index, entry) in entries.iter().enumerate() {
        let (flags, label) = match entry {
            Some(entry) if entry.ticked => (MF_STRING | MF_CHECKED, entry.label),
            Some(entry) => (MF_STRING, entry.label),
            None => (MF_SEPARATOR, ""),
        };
        // An `&` would mark the next letter instead of showing.
        let label = HSTRING::from(label.replace('&', "&&"));
        // SAFETY: the menu just made; the system copies the text.
        let _ = unsafe { AppendMenuW(popup, flags, index + 1, &label) };
    }
    let mut at = POINT::default();
    // SAFETY: the menu and the window are this thread's, and `at` outlives
    // the call. The window comes to the front so that a press elsewhere
    // closes the menu, and the empty message ends its turn there, as the
    // documentation of `TrackPopupMenuEx` asks for an icon's menu.
    let chosen = unsafe {
        let _ = SetMenuDefaultItem(popup, 1, 0);
        let _ = GetCursorPos(&raw mut at);
        let _ = SetForegroundWindow(window);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let chosen = TrackPopupMenuEx(popup, flags.0, at.x, at.y, window, None).0;
        let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(popup);
        chosen
    };
    let chosen = usize::try_from(chosen)
        .ok()
        .and_then(|number| number.checked_sub(1))
        .and_then(|index| *entries.get(index)?);
    if let Some(entry) = chosen {
        shared.chosen.post(entry.command);
    }
}

/// Hide `windows`, or show them again.
pub(super) fn set_hidden(windows: &[NativeWindow], hidden: bool) {
    let how = if hidden { SW_HIDE } else { SW_SHOW };
    for window in windows {
        // SAFETY: a window number of this process; one that is gone is
        // refused. Asynchronous: the window's thread is the caller's.
        let _ = unsafe { ShowWindowAsync(HWND(window.raw() as *mut _), how) };
    }
}
