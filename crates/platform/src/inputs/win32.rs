//! Raw Input, XInput and the lock of the session, on a hidden window of a
//! thread of its own (ADR-0461).
//!
//! The window is of the kind that only takes messages: it is never shown,
//! nor in front. `RIDEV_INPUTSINK` has Windows post what the keyboard and
//! the mouse do to it whatever has the focus; the thread sleeps between two
//! messages. While a program of an administrator is in front Windows posts
//! nothing to a program that has fewer rights.
//!
//! Sources: `RAWINPUTDEVICE`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-rawinputdevice>;
//! `RAWKEYBOARD`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-rawkeyboard>;
//! `RAWINPUTHEADER`, whose device is null for what a program sends,
//! <https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-rawinputheader>;
//! `XInputGetState`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/xinput/nf-xinput-xinputgetstate>.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::cell::RefCell;
use std::sync::{mpsc, Arc, OnceLock};
use std::thread;

use openrecord_application::ports::input_watch::{
    InputKinds, InputSink, InputUnavailable, InputWatch,
};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, GetThreadDesktop, GetUserObjectInformationW, OpenInputDesktop,
    DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS, HDESK, UOI_NAME,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE,
    RAWINPUTDEVICE_FLAGS, RAWINPUTHEADER, RIDEV_DEVNOTIFY, RIDEV_INPUTSINK, RIDEV_REMOVE,
    RID_INPUT, RIM_TYPEKEYBOARD, RIM_TYPEMOUSE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    GetSystemMetrics, KillTimer, PostThreadMessageW, RegisterClassExW, SetTimer,
    EVENT_SYSTEM_DESKTOPSWITCH, HWND_MESSAGE, MSG, SM_CXSCREEN, SM_CYSCREEN, WINDOW_EX_STYLE,
    WINDOW_STYLE, WINEVENT_OUTOFCONTEXT, WM_INPUT, WM_INPUT_DEVICE_CHANGE, WM_QUIT, WM_TIMER,
    WM_WTSSESSION_CHANGE, WNDCLASSEXW, WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
};

use self::pads::Pads;
use super::keys::{self, RawKey};
use super::mouse::{Mouse, RawMove};
use super::privacy::Privacy;

mod focus;
mod pads;

const CLASS: PCWSTR = w!("OpenRecordInputs");

/// The devices of the generic desktop page, by their usage.
const DESKTOP_PAGE: u16 = 1;
const MOUSE: u16 = 2;
const JOYSTICK: u16 = 4;
const GAMEPAD: u16 = 5;
const KEYBOARD: u16 = 6;

/// Reads the gamepads: 60 times a second, while one is connected.
const READ_PADS: usize = 1;
const PADS_EVERY: u32 = 16;
/// Looks once more for a gamepad that has just been plugged in: XInput may
/// know it a moment after Windows does.
const LOOK_AGAIN: usize = 2;
const LOOK_AFTER: u32 = 1_000;

/// What the window's messages act on.
struct Watched {
    sink: Arc<dyn InputSink>,
    privacy: Arc<Privacy>,
    mouse: Mouse,
    pads: Option<Pads>,
}

thread_local! {
    /// The thread's watch, for the procedures Windows calls.
    static WATCHED: RefCell<Option<Watched>> = const { RefCell::new(None) };
}

/// Act on the thread's watch, unless a message is being acted on.
fn watched(act: impl FnOnce(&mut Watched)) {
    WATCHED.with(|watched| {
        if let Ok(mut watched) = watched.try_borrow_mut() {
            if let Some(watched) = watched.as_mut() {
                act(watched);
            }
        }
    });
}

/// Watch `kinds` for `sink` until the watch is dropped.
pub(super) fn watch(
    kinds: InputKinds,
    sink: Arc<dyn InputSink>,
) -> Result<InputWatch, InputUnavailable> {
    let privacy = Arc::new(Privacy::new(Arc::clone(&sink)));
    // First what tells the passwords: without it nothing is watched.
    let focus = focus::follow(Arc::clone(&privacy))?;
    let (ready, started) = mpsc::sync_channel(1);
    let window = thread::Builder::new()
        .name("openrecord-inputs".into())
        .spawn(move || run(kinds, sink, privacy, &ready))
        .map_err(|_| InputUnavailable::Failed)?;
    let Ok(Some(thread)) = started.recv() else {
        let _ = window.join();
        return Err(InputUnavailable::Failed);
    };
    Ok(InputWatch::new(move || {
        // SAFETY: plain values; the thread has a window, so a queue. A
        // failure means that it ended.
        let _ = unsafe { PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
        let _ = window.join();
        drop(focus);
    }))
}

/// The thread: make the window, register, say whether it could, and act on
/// the messages until `WM_QUIT`.
fn run(
    kinds: InputKinds,
    sink: Arc<dyn InputSink>,
    privacy: Arc<Privacy>,
    ready: &mpsc::SyncSender<Option<u32>>,
) {
    WATCHED.set(Some(Watched {
        sink,
        privacy,
        mouse: Mouse::default(),
        pads: kinds.gamepads.then(Pads::load).flatten(),
    }));
    if let Some(window) = Window::open(kinds) {
        look_at_the_desktop();
        look_for_pads(window.handle);
        // SAFETY: no arguments.
        let thread = unsafe { GetCurrentThreadId() };
        if ready.send(Some(thread)).is_ok() {
            pump();
        }
    } else {
        let _ = ready.send(None);
    }
    WATCHED.set(None);
}

fn pump() {
    let mut message = MSG::default();
    // SAFETY: `message` is valid to write to. 0 is `WM_QUIT`, -1 an error.
    while unsafe { GetMessageW(&raw mut message, None, 0, 0) }.0 > 0 {
        // SAFETY: a message just read.
        unsafe { DispatchMessageW(&raw const message) };
    }
}

/// The hidden window with what it registered, all let go with it.
struct Window {
    handle: HWND,
    devices: Vec<RAWINPUTDEVICE>,
    desktops: HWINEVENTHOOK,
}

impl Window {
    fn open(kinds: InputKinds) -> Option<Self> {
        let handle = hidden_window()?;
        // SAFETY: the window of this thread; a procedure of this module,
        // called on this thread while it reads its messages.
        let desktops = unsafe {
            let _ = WTSRegisterSessionNotification(handle, NOTIFY_FOR_THIS_SESSION);
            SetWinEventHook(
                EVENT_SYSTEM_DESKTOPSWITCH,
                EVENT_SYSTEM_DESKTOPSWITCH,
                None,
                Some(desktop_switched),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        let mut window = Self {
            handle,
            devices: Vec::new(),
            desktops,
        };
        let devices = devices(kinds, handle);
        if !devices.is_empty() {
            // SAFETY: whole structures of the size given, for a window that
            // lives until they are removed.
            unsafe { RegisterRawInputDevices(&devices, size_of_u32::<RAWINPUTDEVICE>()) }.ok()?;
        }
        window.devices = devices;
        Some(window)
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        for device in &mut self.devices {
            device.dwFlags = RIDEV_REMOVE;
            // What `RIDEV_REMOVE` asks for.
            device.hwndTarget = HWND::default();
        }
        // SAFETY: what this thread registered, and its own window.
        unsafe {
            if !self.devices.is_empty() {
                let _ = RegisterRawInputDevices(&self.devices, size_of_u32::<RAWINPUTDEVICE>());
            }
            let _ = UnhookWinEvent(self.desktops);
            let _ = WTSUnRegisterSessionNotification(self.handle);
            let _ = DestroyWindow(self.handle);
        }
    }
}

/// What to register for `kinds`. The gamepads are only to be told of as
/// they come and go: their buttons are read through XInput.
fn devices(kinds: InputKinds, window: HWND) -> Vec<RAWINPUTDEVICE> {
    let device = |usage, flags: RAWINPUTDEVICE_FLAGS| RAWINPUTDEVICE {
        usUsagePage: DESKTOP_PAGE,
        usUsage: usage,
        dwFlags: flags,
        hwndTarget: window,
    };
    let mut devices = Vec::new();
    if kinds.keyboard {
        devices.push(device(KEYBOARD, RIDEV_INPUTSINK));
    }
    if kinds.mouse {
        devices.push(device(MOUSE, RIDEV_INPUTSINK));
    }
    if kinds.gamepads {
        devices.push(device(GAMEPAD, RIDEV_DEVNOTIFY));
        devices.push(device(JOYSTICK, RIDEV_DEVNOTIFY));
    }
    devices
}

fn size_of_u32<T>() -> u32 {
    u32::try_from(size_of::<T>()).unwrap_or(0)
}

/// A window that takes messages and is never shown.
fn hidden_window() -> Option<HWND> {
    static CLASS_REGISTERED: OnceLock<bool> = OnceLock::new();
    // SAFETY: the handle of this program's own module.
    let instance = unsafe { GetModuleHandleW(None) }.ok()?;
    let registered = *CLASS_REGISTERED.get_or_init(|| {
        let class = WNDCLASSEXW {
            cbSize: size_of_u32::<WNDCLASSEXW>(),
            lpfnWndProc: Some(procedure),
            hInstance: instance.into(),
            lpszClassName: CLASS,
            ..WNDCLASSEXW::default()
        };
        // SAFETY: a complete class whose name and procedure are static.
        unsafe { RegisterClassExW(&raw const class) != 0 }
    });
    if !registered {
        return None;
    }
    // SAFETY: a registered class, static strings and no data.
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            w!(""),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(instance.into()),
            None,
        )
    }
    .ok()
}

/// The window's procedure.
///
/// # Safety
///
/// Called by Windows alone, for a window of [`CLASS`].
unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_INPUT => read(HRAWINPUT(lparam.0 as *mut _)),
        WM_INPUT_DEVICE_CHANGE => {
            look_for_pads(window);
            // SAFETY: a timer of this thread's window, without a procedure.
            unsafe { SetTimer(Some(window), LOOK_AGAIN, LOOK_AFTER, None) };
        }
        WM_TIMER if wparam.0 == READ_PADS => watched(|watched| {
            let Watched { pads, sink, .. } = watched;
            if let Some(pads) = pads {
                pads.read(sink.as_ref());
            }
        }),
        WM_TIMER if wparam.0 == LOOK_AGAIN => {
            // SAFETY: the timer set above.
            let _ = unsafe { KillTimer(Some(window), LOOK_AGAIN) };
            look_for_pads(window);
        }
        WM_WTSSESSION_CHANGE => {
            let change = u32::try_from(wparam.0).unwrap_or(0);
            if matches!(change, WTS_SESSION_LOCK | WTS_SESSION_UNLOCK) {
                watched(|watched| watched.privacy.locked(change == WTS_SESSION_LOCK));
                look_at_the_desktop();
            }
        }
        _ => {}
    }
    // SAFETY: the arguments this procedure was called with. Windows frees
    // what `WM_INPUT` holds there.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// Tell what `input` holds.
fn read(input: HRAWINPUT) {
    let mut raw = RAWINPUT::default();
    let mut size = size_of_u32::<RAWINPUT>();
    // SAFETY: `raw` has the `size` bytes said, and the header its own size.
    let read = unsafe {
        GetRawInputData(
            input,
            RID_INPUT,
            Some((&raw mut raw).cast()),
            &raw mut size,
            size_of_u32::<RAWINPUTHEADER>(),
        )
    };
    // `u32::MAX` is an error.
    if read == 0 || read > size_of_u32::<RAWINPUT>() {
        return;
    }
    if raw.header.dwType == RIM_TYPEKEYBOARD.0 {
        // SAFETY: the header says that it is of a keyboard.
        let key = unsafe { raw.data.keyboard };
        let key = RawKey {
            scan: key.MakeCode,
            flags: key.Flags,
            virtual_key: key.VKey,
            from_a_device: !raw.header.hDevice.0.is_null(),
        };
        if let Some(event) = keys::event(key) {
            watched(|watched| watched.sink.event(event));
        }
    } else if raw.header.dwType == RIM_TYPEMOUSE.0 {
        // SAFETY: the header says that it is of a mouse, whose buttons are
        // plain numbers however they are read.
        let (mouse, buttons) = unsafe {
            let mouse = raw.data.mouse;
            (mouse, mouse.Anonymous.Anonymous)
        };
        let moved = RawMove {
            flags: mouse.usFlags.0,
            buttons: buttons.usButtonFlags,
            wheel: buttons.usButtonData.cast_signed(),
            x: mouse.lLastX,
            y: mouse.lLastY,
        };
        // SAFETY: plain queries.
        let screen = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        watched(|watched| {
            for event in watched.mouse.events(moved, screen) {
                watched.sink.event(event);
            }
        });
    }
}

/// See which gamepads are connected, and read them from now on while one is.
fn look_for_pads(window: HWND) {
    watched(|watched| {
        let Watched { pads, sink, .. } = watched;
        let Some(pads) = pads else {
            return;
        };
        // SAFETY: a timer of this thread's window, without a procedure.
        unsafe {
            if pads.look(sink.as_ref()) {
                SetTimer(Some(window), READ_PADS, PADS_EVERY, None);
            } else {
                let _ = KillTimer(Some(window), READ_PADS);
            }
        }
    });
}

/// Called by Windows as another desktop is shown.
///
/// # Safety
///
/// Called by Windows alone, on the thread that reads the messages.
unsafe extern "system" fn desktop_switched(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    look_at_the_desktop();
}

/// Say whether the desktop shown is the one of this program.
fn look_at_the_desktop() {
    // SAFETY: plain queries; the desktop opened is closed, and the one of a
    // thread is not to be.
    let ours = unsafe {
        let shown = OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS);
        // Refused for the one that asks for a password.
        shown.is_ok_and(|shown| {
            let name = name_of(shown);
            let _ = CloseDesktop(shown);
            let own = GetThreadDesktop(GetCurrentThreadId());
            name.is_some() && name == own.ok().and_then(name_of)
        })
    };
    watched(|watched| watched.privacy.other_desktop(!ours));
}

fn name_of(desktop: HDESK) -> Option<Vec<u16>> {
    let mut name = vec![0_u16; 128];
    let bytes = u32::try_from(size_of_val(name.as_slice())).ok()?;
    let mut needed = 0;
    // SAFETY: a desktop that is open and a buffer of `bytes` bytes.
    unsafe {
        GetUserObjectInformationW(
            HANDLE(desktop.0),
            UOI_NAME,
            Some(name.as_mut_ptr().cast()),
            bytes,
            Some(&raw mut needed),
        )
    }
    .ok()?;
    let end = name.iter().position(|unit| *unit == 0)?;
    name.truncate(end);
    Some(name)
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::input_watch::InputEvent;

    use super::*;

    struct Deaf;

    impl InputSink for Deaf {
        fn event(&self, _: InputEvent) {
            panic!("nothing was to be watched");
        }

        fn private(&self, _: bool) {}
    }

    #[test]
    fn each_kind_registers_its_own_devices() {
        let usages = |kinds| {
            let devices = devices(kinds, HWND::default());
            devices
                .iter()
                .map(|device| (device.usUsage, device.dwFlags))
                .collect::<Vec<_>>()
        };
        let none = InputKinds::default();
        assert_eq!(usages(none), []);
        let keyboard = InputKinds {
            keyboard: true,
            ..none
        };
        assert_eq!(usages(keyboard), [(KEYBOARD, RIDEV_INPUTSINK)]);
        let gamepads = InputKinds {
            gamepads: true,
            ..none
        };
        // Never their reports: only that they come and go.
        assert_eq!(
            usages(gamepads),
            [(GAMEPAD, RIDEV_DEVNOTIFY), (JOYSTICK, RIDEV_DEVNOTIFY)]
        );
    }

    /// Registers no keyboard, no mouse and no gamepad: it reads nothing the
    /// user does.
    #[test]
    #[ignore = "asks UI Automation of this computer whether a password field has the focus"]
    fn a_watch_of_nothing_starts_and_ends() {
        for _ in 0..3 {
            let watch = watch(InputKinds::default(), Arc::new(Deaf));
            assert!(watch.is_ok());
        }
    }
}
