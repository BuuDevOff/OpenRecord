//! Every Windows call of the exposure tracker but those that read a
//! refresh rate (`refresh.rs`). These two are the only modules of the
//! tracker that may use `unsafe`; each block states why it is sound
//! (ADR-0034).
//!
//! Nothing here reads a window's title, class name or process name: the
//! tracker reads styles, rectangles, process ids and DWM state only.
//!
//! The WinEvent and window procedures run on the tracker's thread, inside
//! [`pump`]; they record what happened in thread-local state, which the
//! thread reads back with [`take_changed`] and [`session`].
//!
//! Sources:
//! - `SetWinEventHook`, out-of-context hooks and their thread:
//!   <https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwineventhook>
//! - `EnumWindows` (top-level windows in Z order, top first):
//!   <https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-enumwindows>
//! - `DWMWA_EXTENDED_FRAME_BOUNDS` (physical pixels, not DPI-adjusted) and
//!   `DWMWA_CLOAKED`:
//!   <https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/ne-dwmapi-dwmwindowattribute>
//! - `GetLayeredWindowAttributes` (fails for `UpdateLayeredWindow`):
//!   <https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getlayeredwindowattributes>
//! - `RegisterPowerSettingNotification` and `GUID_SESSION_DISPLAY_STATUS`:
//!   <https://learn.microsoft.com/en-us/windows/win32/power/power-setting-guids>
//! - `WTSRegisterSessionNotification` and `WM_WTSSESSION_CHANGE`:
//!   <https://learn.microsoft.com/en-us/windows/win32/termserv/wm-wtssession-change>
//! - `WM_DISPLAYCHANGE`, sent to every top-level window:
//!   <https://learn.microsoft.com/en-us/windows/win32/gdi/wm-displaychange>
//! - `SetThreadDpiAwarenessContext`:
//!   <https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setthreaddpiawarenesscontext>

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::cell::Cell;
use std::mem::size_of;
use std::ptr::addr_of;
use std::sync::OnceLock;
use std::time::Duration;

use ::windows::core::{w, BOOL};
use ::windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use ::windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use ::windows::Win32::Graphics::Gdi::{
    ClientToScreen, EnumDisplayMonitors, GetWindowRgnBox, COMPLEXREGION, HDC, HMONITOR, NULLREGION,
    SIMPLEREGION,
};
use ::windows::Win32::System::LibraryLoader::GetModuleHandleW;
use ::windows::Win32::System::Power::{
    RegisterPowerSettingNotification, UnregisterPowerSettingNotification, HPOWERNOTIFY,
    POWERBROADCAST_SETTING,
};
use ::windows::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use ::windows::Win32::System::SystemServices::GUID_SESSION_DISPLAY_STATUS;
use ::windows::Win32::System::Threading::GetCurrentThreadId;
use ::windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use ::windows::Win32::UI::HiDpi::{
    SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use ::windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EnumWindows, GetAncestor,
    GetDesktopWindow, GetLayeredWindowAttributes, GetShellWindow, GetWindowLongW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, MsgWaitForMultipleObjectsEx,
    PeekMessageW, PostThreadMessageW, RegisterClassExW, CHILDID_SELF, DEVICE_NOTIFY_WINDOW_HANDLE,
    EVENT_OBJECT_CLOAKED, EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_REORDER, EVENT_OBJECT_SHOW,
    EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND,
    EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MOVESIZEEND, GA_ROOT, GWL_EXSTYLE,
    LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA, LWA_COLORKEY, MSG, MWMO_INPUTAVAILABLE,
    OBJID_WINDOW, PBT_POWERSETTINGCHANGE, PM_NOREMOVE, PM_REMOVE, QS_ALLINPUT, WINDOW_EX_STYLE,
    WINEVENT_OUTOFCONTEXT, WM_APP, WM_DISPLAYCHANGE, WM_POWERBROADCAST, WM_QUIT, WM_USER,
    WM_WTSSESSION_CHANGE, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    WS_POPUP,
};
use openrecord_application::ports::exposure::{ClientRect, NativeWindow};
use tracing::warn;

use crate::exposure::occlusion::{self, Layering, Session, Shape, Watched, WindowFacts};
use crate::exposure::region::Rect;

/// The thread message that asks the tracker's thread to check again.
const WAKE: u32 = WM_APP + 1;

/// The window events that may change what covers a window, as ranges of
/// event ids. One hook per range keeps the many events between them (focus,
/// selection, value changes) away from the thread.
const EVENT_RANGES: [(u32, u32); 6] = [
    (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
    (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND),
    (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
    // Show, hide and reorder.
    (EVENT_OBJECT_SHOW, EVENT_OBJECT_REORDER),
    (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
    (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
];

/// What the procedures recorded on this thread.
#[derive(Debug, Clone, Copy, Default)]
struct Recorded {
    /// Something happened that may change an answer.
    changed: bool,
    /// A display was added, removed or given another mode.
    displays_changed: bool,
    session: Session,
    /// Window events received.
    events: u64,
    /// Window events about a top-level window.
    relevant: u64,
    /// Display state reports received (Windows sends the current state
    /// once on registration).
    display_reports: u64,
}

thread_local! {
    static RECORDED: Cell<Recorded> = const {
        Cell::new(Recorded {
            changed: false,
            displays_changed: false,
            session: Session { locked: false, display_off: false },
            events: 0,
            relevant: 0,
            display_reports: 0,
        })
    };
}

fn record(update: impl FnOnce(&mut Recorded)) {
    RECORDED.with(|cell| {
        let mut recorded = cell.get();
        update(&mut recorded);
        cell.set(recorded);
    });
}

/// Whether something happened since the last call that may change an
/// answer.
pub(super) fn take_changed() -> bool {
    RECORDED.with(|cell| {
        let mut recorded = cell.get();
        let changed = std::mem::take(&mut recorded.changed);
        cell.set(recorded);
        changed
    })
}

/// Whether a display was added, removed or given another mode since the
/// last call.
pub(super) fn take_displays_changed() -> bool {
    RECORDED.with(|cell| {
        let mut recorded = cell.get();
        let changed = std::mem::take(&mut recorded.displays_changed);
        cell.set(recorded);
        changed
    })
}

/// The session state the notifications told this thread.
pub(super) fn session() -> Session {
    RECORDED.with(Cell::get).session
}

/// The window events this thread received, how many of them were about a
/// top-level window, and the display state reports it received.
pub(super) fn events() -> (u64, u64, u64) {
    let recorded = RECORDED.with(Cell::get);
    (recorded.events, recorded.relevant, recorded.display_reports)
}

pub(super) fn hwnd(window: NativeWindow) -> HWND {
    HWND(window.raw() as *mut _)
}

fn raw(hwnd: HWND) -> isize {
    hwnd.0 as isize
}

fn to_rect(rect: RECT) -> Rect {
    Rect::new(rect.left, rect.top, rect.right, rect.bottom)
}

/// The size of `T` for the Win32 calls that take it as a `u32`.
pub(super) fn size_u32<T>() -> u32 {
    u32::try_from(size_of::<T>()).unwrap_or(u32::MAX)
}

/// Make this thread see every window in physical pixels whatever the
/// process's DPI awareness, as DWM's frame bounds are. Returns the previous
/// context, or `None` when it could not be set.
pub(super) fn use_physical_pixels() -> Option<DpiContext> {
    // SAFETY: a documented constant context; the call only changes this
    // thread's awareness and returns null on failure.
    let previous =
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    (!previous.is_invalid()).then_some(DpiContext(previous))
}

/// A thread's DPI awareness, to restore it.
#[derive(Debug)]
pub(super) struct DpiContext(DPI_AWARENESS_CONTEXT);

impl DpiContext {
    /// Give this thread its previous awareness back.
    pub(super) fn restore(self) {
        // SAFETY: a context returned by SetThreadDpiAwarenessContext on
        // this thread, valid for the process's lifetime.
        unsafe { SetThreadDpiAwarenessContext(self.0) };
    }
}

/// The calling thread's id, for [`post_wake`].
pub(super) fn thread_id() -> u32 {
    // SAFETY: no argument, cannot fail.
    unsafe { GetCurrentThreadId() }
}

/// Give this thread a message queue, so messages posted to it from now on
/// are kept.
pub(super) fn ensure_message_queue() {
    let mut message = MSG::default();
    // SAFETY: `message` is a valid MSG to write to; PM_NOREMOVE leaves the
    // queue as it is. The call creates the queue as a side effect.
    unsafe {
        let _ = PeekMessageW(&raw mut message, None, WM_USER, WM_USER, PM_NOREMOVE);
    }
}

/// Ask the tracker's thread `thread` to check again. Returns whether the
/// message was posted.
pub(super) fn post_wake(thread: u32) -> bool {
    // SAFETY: posting a message with no pointer payload to a thread id;
    // fails harmlessly when the thread has no queue or is gone.
    unsafe { PostThreadMessageW(thread, WAKE, WPARAM(0), LPARAM(0)) }.is_ok()
}

/// Ask the tracker's thread `thread` to stop.
pub(super) fn post_quit(thread: u32) -> bool {
    // SAFETY: as in post_wake.
    unsafe { PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0)) }.is_ok()
}

/// Run the messages waiting on this thread, which calls the procedures
/// below. Returns `false` once the thread was asked to stop.
pub(super) fn pump() -> bool {
    let mut message = MSG::default();
    loop {
        // SAFETY: `message` is a valid MSG to write to.
        let got = unsafe { PeekMessageW(&raw mut message, None, 0, 0, PM_REMOVE) };
        if !got.as_bool() {
            return true;
        }
        if message.message == WM_QUIT {
            return false;
        }
        if message.hwnd.is_invalid() {
            if message.message == WAKE {
                record(|recorded| recorded.changed = true);
            }
            continue;
        }
        // SAFETY: a message just retrieved for a window of this thread.
        unsafe { DispatchMessageW(&raw const message) };
    }
}

/// Wait until a message arrives, or at most `timeout`.
pub(super) fn wait(timeout: Option<Duration>) {
    let milliseconds = timeout.map_or(u32::MAX, |timeout| {
        // Rounded up, so a wait never returns just before its deadline.
        let rounded = timeout.as_micros().div_ceil(1000);
        u32::try_from(rounded).unwrap_or(u32::MAX - 1).max(1)
    });
    // SAFETY: no handle is passed; the call only waits for this thread's
    // queue. INFINITE is u32::MAX.
    unsafe {
        MsgWaitForMultipleObjectsEx(None, milliseconds, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
    }
}

/// The out-of-context WinEvent procedure, called inside [`pump`].
unsafe extern "system" fn on_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    window: HWND,
    object: i32,
    child: i32,
    _thread: u32,
    _time: u32,
) {
    record(|recorded| recorded.events += 1);
    if window.is_invalid() {
        return;
    }
    // SAFETY: takes no arguments and returns the desktop window's handle.
    let desktop = unsafe { GetDesktopWindow() };
    // A window raised or lowered and nothing else is reported on its
    // parent, the desktop (`tests/exposure_live.rs`, ADR-0034).
    let desktop_reorder = event == EVENT_OBJECT_REORDER && window == desktop;
    // Carets, cursors, scroll bars and other parts of windows move all the
    // time and never change what covers a window.
    if !desktop_reorder && (object != OBJID_WINDOW.0 || child != CHILDID_SELF.cast_signed()) {
        return;
    }
    // SAFETY: accepts any window handle and returns null for handles that
    // are gone.
    let top_level = window == desktop || unsafe { GetAncestor(window, GA_ROOT) } == window;
    if top_level {
        record(|recorded| {
            recorded.relevant += 1;
            recorded.changed = true;
        });
    }
}

/// The procedure of the hidden window that receives the display and session
/// notifications.
unsafe extern "system" fn on_message(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_POWERBROADCAST if wparam.0 == PBT_POWERSETTINGCHANGE as usize => {
            let setting = lparam.0 as *const POWERBROADCAST_SETTING;
            if !setting.is_null() {
                // SAFETY: for PBT_POWERSETTINGCHANGE, lparam points to a
                // POWERBROADCAST_SETTING followed by `DataLength` bytes of
                // data, valid for the duration of the message.
                let (guid, data) = unsafe {
                    let length = usize::try_from((*setting).DataLength).unwrap_or(0);
                    let data =
                        std::slice::from_raw_parts(addr_of!((*setting).Data).cast::<u8>(), length);
                    ((*setting).PowerSetting, data)
                };
                if guid == GUID_SESSION_DISPLAY_STATUS {
                    record(|recorded| recorded.display_reports += 1);
                    if let Some(off) = occlusion::display_off(data) {
                        record(|recorded| {
                            recorded.session.display_off = off;
                            recorded.changed = true;
                        });
                    }
                }
            }
            LRESULT(1)
        }
        WM_DISPLAYCHANGE => {
            record(|recorded| {
                recorded.displays_changed = true;
                recorded.changed = true;
            });
            LRESULT(0)
        }
        WM_WTSSESSION_CHANGE => {
            if let Some(locked) = occlusion::session_locked(wparam.0) {
                record(|recorded| {
                    recorded.session.locked = locked;
                    recorded.changed = true;
                });
            }
            LRESULT(0)
        }
        // SAFETY: the arguments this procedure was called with.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

/// The hooks and registrations of one tracker thread, removed on drop. They
/// belong to the thread that installed them.
#[derive(Debug)]
pub(super) struct Listener {
    window: Option<HWND>,
    hooks: Vec<HWINEVENTHOOK>,
    power: Option<HPOWERNOTIFY>,
    session: bool,
}

impl Listener {
    /// Install the window event hooks and register a hidden window for the
    /// display and session notifications. What fails is logged and left
    /// out: the tracker then misses those changes and stays on its last
    /// answer, or on "visible".
    pub(super) fn install() -> Self {
        let hooks: Vec<HWINEVENTHOOK> = EVENT_RANGES
            .iter()
            .filter_map(|&(first, last)| {
                // SAFETY: an out-of-context hook with a procedure of the
                // documented signature, called on this thread only, which
                // pumps messages and unhooks before it ends.
                let hook = unsafe {
                    SetWinEventHook(
                        first,
                        last,
                        None,
                        Some(on_event),
                        0,
                        0,
                        WINEVENT_OUTOFCONTEXT,
                    )
                };
                (!hook.is_invalid()).then_some(hook)
            })
            .collect();
        if hooks.len() < EVENT_RANGES.len() {
            warn!(
                installed = hooks.len(),
                wanted = EVENT_RANGES.len(),
                "some window event hooks could not be installed; changes are checked every 2 s while hidden"
            );
        }
        let mut listener = Self {
            window: hidden_window(),
            hooks,
            power: None,
            session: false,
        };
        if let Some(window) = listener.window {
            let setting = GUID_SESSION_DISPLAY_STATUS;
            // SAFETY: a window of this thread and a GUID that outlives the
            // call; the registration is undone in drop, before the window is
            // destroyed.
            listener.power = unsafe {
                RegisterPowerSettingNotification(
                    HANDLE(window.0),
                    &raw const setting,
                    DEVICE_NOTIFY_WINDOW_HANDLE,
                )
            }
            .ok();
            // SAFETY: as above.
            listener.session =
                unsafe { WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION) }.is_ok();
        }
        if listener.power.is_none() {
            warn!("display state notifications are not available: a display turned off is not detected");
        }
        if !listener.session {
            warn!("session notifications are not available: a locked session is not detected");
        }
        listener
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        for hook in self.hooks.drain(..) {
            // SAFETY: a hook installed by this thread and not removed yet.
            unsafe {
                let _ = UnhookWinEvent(hook);
            }
        }
        if let Some(power) = self.power.take() {
            // SAFETY: a registration made by install and not undone yet.
            let _ = unsafe { UnregisterPowerSettingNotification(power) };
        }
        if let Some(window) = self.window.take() {
            if self.session {
                // SAFETY: the window registered in install.
                let _ = unsafe { WTSUnRegisterSessionNotification(window) };
            }
            // SAFETY: a window this thread created.
            let _ = unsafe { DestroyWindow(window) };
        }
    }
}

/// A hidden top-level window of this thread for the notifications, or
/// `None` when it cannot be made. A message-only window would be lighter,
/// but session notifications to one are not documented.
fn hidden_window() -> Option<HWND> {
    static CLASS: OnceLock<bool> = OnceLock::new();
    // SAFETY: null asks for the module of the process's executable.
    let instance = unsafe { GetModuleHandleW(None) }.ok()?;
    let registered = *CLASS.get_or_init(|| {
        let class = WNDCLASSEXW {
            cbSize: size_u32::<WNDCLASSEXW>(),
            lpfnWndProc: Some(on_message),
            hInstance: instance.into(),
            lpszClassName: w!("OpenRecordExposureListener"),
            ..WNDCLASSEXW::default()
        };
        // SAFETY: a fully initialised class with a static name and a
        // procedure of the documented signature.
        unsafe { RegisterClassExW(&raw const class) != 0 }
    });
    if !registered {
        warn!("the exposure listener's window class could not be registered");
        return None;
    }
    // SAFETY: the class registered above; the window is never shown and is
    // destroyed by Listener::drop on this thread.
    unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("OpenRecordExposureListener"),
            None,
            WS_POPUP,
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
    .inspect_err(|_| warn!("the exposure listener's window could not be created"))
    .ok()
}

/// The rectangles of the displays, in physical pixels of the virtual
/// screen. Empty when they cannot be listed.
pub(super) fn displays() -> Vec<Rect> {
    let mut displays: Vec<Rect> = Vec::with_capacity(4);
    // SAFETY: the procedure only writes to `displays`, through the pointer
    // passed as data, during this call.
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(collect_display),
            LPARAM((&raw mut displays) as isize),
        );
    }
    displays
}

unsafe extern "system" fn collect_display(
    _monitor: HMONITOR,
    _dc: HDC,
    rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    // SAFETY: `data` is the Vec of displays(), alive and not otherwise
    // borrowed during EnumDisplayMonitors; `rect` is the monitor's
    // rectangle, valid for this call or null.
    unsafe {
        let displays = &mut *(data.0 as *mut Vec<Rect>);
        if let Some(rect) = rect.as_ref() {
            displays.push(to_rect(*rect));
        }
    }
    BOOL::from(true)
}

/// What the tracker reads about the watched window, and its process.
pub(super) fn watched(window: NativeWindow) -> (Watched, u32) {
    let hwnd = hwnd(window);
    // SAFETY: IsWindow accepts any value.
    if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        let gone = Watched {
            shown: false,
            minimized: false,
            cloaked: false,
        };
        return (gone, 0);
    }
    // SAFETY: these calls read the state of any window handle and fail
    // harmlessly for one that is gone.
    let (shown, minimized) = unsafe { (IsWindowVisible(hwnd).as_bool(), IsIconic(hwnd).as_bool()) };
    let facts = Watched {
        shown,
        minimized,
        cloaked: is_cloaked(hwnd),
    };
    (facts, process_of(hwnd))
}

/// `region` of `window`'s client area on the screen, or `None` when the
/// window is gone.
pub(super) fn region_on_screen(window: NativeWindow, region: ClientRect) -> Option<Rect> {
    let hwnd = hwnd(window);
    let mut corners = [
        POINT {
            x: region.left,
            y: region.top,
        },
        POINT {
            x: region.right,
            y: region.bottom,
        },
    ];
    for corner in &mut corners {
        // SAFETY: `corner` is a valid POINT to convert in place.
        if !unsafe { ClientToScreen(hwnd, corner) }.as_bool() {
            return None;
        }
    }
    let [top_left, bottom_right] = corners;
    Some(Rect::new(
        top_left.x,
        top_left.y,
        bottom_right.x,
        bottom_right.y,
    ))
}

/// The top-level windows above `window` in Z order, top first, or `None`
/// when `window` is not among them.
pub(super) fn windows_above(window: NativeWindow) -> Option<Vec<isize>> {
    let mut walk = Walk {
        target: window.raw(),
        above: Vec::with_capacity(64),
        found: false,
    };
    // SAFETY: the procedure only writes to `walk`, through the pointer
    // passed as data, during this call. It stops the enumeration at the
    // target, which the wrapper reports as an error; `found` says which.
    unsafe {
        let _ = EnumWindows(Some(collect_above), LPARAM((&raw mut walk) as isize));
    }
    walk.found.then_some(walk.above)
}

struct Walk {
    target: isize,
    above: Vec<isize>,
    found: bool,
}

unsafe extern "system" fn collect_above(window: HWND, data: LPARAM) -> BOOL {
    // SAFETY: `data` is the Walk of windows_above(), alive and not
    // otherwise borrowed during EnumWindows.
    let walk = unsafe { &mut *(data.0 as *mut Walk) };
    let window = raw(window);
    if window == walk.target {
        walk.found = true;
        return BOOL::from(false);
    }
    walk.above.push(window);
    BOOL::from(true)
}

/// The shell's desktop window, or 0 when there is none.
pub(super) fn shell_window() -> isize {
    // SAFETY: no argument; returns null when no shell runs.
    raw(unsafe { GetShellWindow() })
}

fn process_of(hwnd: HWND) -> u32 {
    let mut process = 0;
    // SAFETY: `process` is a valid u32 to write to.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut process)) };
    process
}

fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    // SAFETY: DWMWA_CLOAKED writes a DWORD into the buffer of that size.
    let read = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_u32::<u32>(),
        )
    };
    read.is_ok() && cloaked != 0
}

/// A window above the watched one, read lazily through [`WindowFacts`].
#[derive(Debug)]
pub(super) struct Foreign {
    hwnd: HWND,
    /// The process of the watched window.
    owner: u32,
    shell: isize,
}

impl Foreign {
    /// The window `raw`, above a window of process `owner`, with `shell`
    /// the shell's desktop window.
    pub(super) fn new(raw: isize, owner: u32, shell: isize) -> Self {
        Self {
            hwnd: hwnd(NativeWindow::from_raw(raw)),
            owner,
            shell,
        }
    }

    fn ex_style(&self) -> WINDOW_EX_STYLE {
        // SAFETY: reads a style of any window handle; 0 for one that is
        // gone. The extended style fits the 32-bit value.
        WINDOW_EX_STYLE(unsafe { GetWindowLongW(self.hwnd, GWL_EXSTYLE) }.cast_unsigned())
    }
}

impl WindowFacts for Foreign {
    fn is_shell(&self) -> bool {
        raw(self.hwnd) == self.shell
    }

    fn is_visible(&self) -> bool {
        // SAFETY: reads the state of any window handle.
        unsafe { IsWindowVisible(self.hwnd) }.as_bool()
    }

    fn is_same_process(&self) -> bool {
        process_of(self.hwnd) == self.owner
    }

    fn is_minimized(&self) -> bool {
        // SAFETY: reads the state of any window handle.
        unsafe { IsIconic(self.hwnd) }.as_bool()
    }

    fn is_cloaked(&self) -> bool {
        is_cloaked(self.hwnd)
    }

    fn is_click_through(&self) -> bool {
        self.ex_style().contains(WS_EX_TRANSPARENT)
    }

    fn layering(&self) -> Layering {
        if !self.ex_style().contains(WS_EX_LAYERED) {
            return Layering::None;
        }
        let mut alpha = 0u8;
        let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
        // SAFETY: valid buffers for the alpha and the flags; the colour key
        // is not asked for.
        let read = unsafe {
            GetLayeredWindowAttributes(self.hwnd, None, Some(&raw mut alpha), Some(&raw mut flags))
        };
        match read {
            Ok(()) => Layering::Attributes {
                alpha: flags.contains(LWA_ALPHA).then_some(alpha),
                color_key: flags.contains(LWA_COLORKEY),
            },
            Err(_) => Layering::PerPixel,
        }
    }

    fn frame(&self) -> Option<Rect> {
        let mut rect = RECT::default();
        // SAFETY: DWMWA_EXTENDED_FRAME_BOUNDS writes a RECT into the buffer
        // of that size.
        unsafe {
            DwmGetWindowAttribute(
                self.hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&raw mut rect).cast(),
                size_u32::<RECT>(),
            )
        }
        .ok()?;
        Some(to_rect(rect))
    }

    fn shape(&self) -> Shape {
        let mut bounds = RECT::default();
        // SAFETY: `bounds` is a valid RECT to write to.
        let kind = unsafe { GetWindowRgnBox(self.hwnd, &raw mut bounds) };
        if kind == SIMPLEREGION {
            let mut window = RECT::default();
            // SAFETY: `window` is a valid RECT to write to.
            if unsafe { GetWindowRect(self.hwnd, &raw mut window) }.is_err() {
                return Shape::Complex;
            }
            // The region's box is relative to the window's top left corner.
            Shape::Rect(Rect::new(
                window.left.saturating_add(bounds.left),
                window.top.saturating_add(bounds.top),
                window.left.saturating_add(bounds.right),
                window.top.saturating_add(bounds.bottom),
            ))
        } else if kind == COMPLEXREGION {
            Shape::Complex
        } else if kind == NULLREGION {
            Shape::Rect(Rect::default())
        } else {
            // No window region.
            Shape::Frame
        }
    }
}
