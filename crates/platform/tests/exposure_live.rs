//! The exposure tracker on a real desktop (`TASK.md` 13.2e, ADR-0034): a
//! window raised in Z order and nothing else, a display turned off and a
//! locked session.
//!
//! These tests put windows on the screen, turn the display off and lock
//! the session. They run on a machine made for the run and thrown away
//! after it, by `.github/workflows/desktop-session.yml`: `cargo test`
//! skips them, and they refuse to start without [`THROWAWAY`].
//!
//! The window that covers belongs to another process, a second run of this
//! test program, because the windows of the watched window's own process
//! never cover it.

#![cfg(windows)]
#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, TryRecvError};
use std::time::{Duration, Instant};

use openrecord_application::ports::exposure::{
    ClientRect, Exposure, ExposureTracker, ExposureWatch, NativeWindow,
};
use openrecord_platform::SystemExposureTracker;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::CreateSolidBrush;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, PeekMessageW,
    RegisterClassExW, SendMessageW, SetWindowPos, HWND_TOP, MSG, PM_REMOVE, SC_MONITORPOWER,
    SET_WINDOW_POS_FLAGS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, WM_SYSCOMMAND,
    WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

/// Set to 1 where nobody uses the desktop and the machine is thrown away.
const THROWAWAY: &str = "OPENRECORD_THROWAWAY_DESKTOP";
/// Set for the child to the window it covers.
const COVERED: &str = "OPENRECORD_TEST_COVERED_WINDOW";
/// How long an answer may take on a loaded machine.
const PATIENCE: Duration = Duration::from_secs(60);
/// How many times the window is raised.
const RAISES: usize = 15;

fn on_a_desktop_nobody_uses() {
    assert!(
        std::env::var_os(THROWAWAY).is_some_and(|value| value == "1"),
        "this test takes over the desktop: set {THROWAWAY}=1 only on a machine made for the run"
    );
}

/// A plain opaque window of this process above every ordinary one, never
/// activated, destroyed on drop.
struct Plain(HWND);

impl Plain {
    fn new() -> Self {
        unsafe extern "system" fn procedure(
            window: HWND,
            message: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            // SAFETY: the arguments the procedure was called with.
            unsafe { DefWindowProcW(window, message, wparam, lparam) }
        }
        // SAFETY: null asks for this executable's module.
        let instance = unsafe { GetModuleHandleW(None) }.expect("module handle");
        let class = WNDCLASSEXW {
            cbSize: u32::try_from(size_of::<WNDCLASSEXW>()).expect("a small structure"),
            lpfnWndProc: Some(procedure),
            hInstance: instance.into(),
            // SAFETY: a solid brush owned by the class for the process.
            hbrBackground: unsafe { CreateSolidBrush(COLORREF(0x0040_4040)) },
            lpszClassName: w!("OpenRecordExposureLiveTest"),
            ..WNDCLASSEXW::default()
        };
        // SAFETY: a fully initialised class; registering it twice fails
        // harmlessly.
        unsafe { RegisterClassExW(&raw const class) };
        // SAFETY: the class above; the window is destroyed in drop.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                w!("OpenRecordExposureLiveTest"),
                None,
                WS_POPUP,
                0,
                0,
                10,
                10,
                None,
                None,
                Some(instance.into()),
                None,
            )
        }
        .expect("a window");
        Self(window)
    }

    /// Show it over `(left, top, width, height)`, right below `after` in Z
    /// order.
    fn place(&self, (left, top, width, height): (i32, i32, i32, i32), after: HWND) {
        self.set(
            after,
            (left, top, width, height),
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }

    /// Change its Z order and nothing else.
    fn order(&self, after: HWND) {
        self.set(
            after,
            (0, 0, 0, 0),
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }

    fn set(&self, after: HWND, rect: (i32, i32, i32, i32), flags: SET_WINDOW_POS_FLAGS) {
        // SAFETY: a window this thread created and has not destroyed.
        unsafe { SetWindowPos(self.0, Some(after), rect.0, rect.1, rect.2, rect.3, flags) }
            .expect("the window takes its place");
    }

    /// Ask Windows for a display power state through this window: 2 turns
    /// the displays off, -1 on.
    fn display_power(&self, state: isize) {
        // SAFETY: a system command to a window of this thread, answered by
        // the default procedure.
        unsafe {
            SendMessageW(
                self.0,
                WM_SYSCOMMAND,
                Some(WPARAM(SC_MONITORPOWER as usize)),
                Some(LPARAM(state)),
            )
        };
    }
}

impl Drop for Plain {
    fn drop(&mut self) {
        // SAFETY: a window this thread created.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// Run the messages of this thread's windows.
fn pump() {
    let mut message = MSG::default();
    // SAFETY: a valid MSG to write to; messages of this thread's windows.
    unsafe {
        while PeekMessageW(&raw mut message, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&raw const message);
        }
    }
}

/// Wait for `watch` to answer `expected`, and say how long it took.
fn until(watch: &ExposureWatch, expected: Exposure) -> Duration {
    let start = Instant::now();
    while watch.exposure() != expected {
        assert!(
            start.elapsed() < PATIENCE,
            "still {:?} after {PATIENCE:?}, expected {expected:?}",
            watch.exposure()
        );
        pump();
        std::thread::sleep(Duration::from_millis(1));
    }
    start.elapsed()
}

/// A window of this process and the watch of its middle.
fn watched(tracker: &SystemExposureTracker) -> (Plain, ExposureWatch) {
    let window = Plain::new();
    window.place((100, 100, 200, 200), HWND_TOP);
    let watch = tracker.watch(
        NativeWindow::from_raw(window.0 .0 as isize),
        ClientRect::new(50, 50, 150, 150),
    );
    (window, watch)
}

/// The child: a window under the parent's, raised above it and put back
/// under it as the parent asks, until the parent closes its input.
#[test]
#[ignore = "run by the test below, in a process of its own"]
fn covering_child() {
    let Some(covered) = std::env::var(COVERED)
        .ok()
        .and_then(|raw| raw.parse::<isize>().ok())
    else {
        return;
    };
    let covered = HWND(covered as *mut _);
    let cover = Plain::new();
    cover.place((80, 80, 240, 240), covered);
    println!("placed");
    let (sender, orders) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            if sender.send(line).is_err() {
                break;
            }
        }
    });
    loop {
        pump();
        match orders.try_recv() {
            Ok(order) if order == "raise" => cover.order(HWND_TOP),
            Ok(_) => cover.order(covered),
            Err(TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(1)),
            Err(TryRecvError::Disconnected) => break,
        }
    }
}

/// The covering window's process.
struct Cover {
    child: Child,
    orders: Option<ChildStdin>,
    /// Kept open: the test harness of the child writes to it as it ends.
    _said: BufReader<ChildStdout>,
}

impl Cover {
    fn under(window: &Plain) -> Self {
        let mut child = Command::new(std::env::current_exe().expect("this program"))
            .args(["covering_child", "--exact", "--ignored", "--nocapture"])
            .env(COVERED, (window.0 .0 as isize).to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the covering process");
        let mut said = BufReader::new(child.stdout.take().expect("its output"));
        let placed = said
            .by_ref()
            .lines()
            .map_while(Result::ok)
            .any(|line| line.ends_with("placed"));
        assert!(placed, "the covering window is there");
        let orders = child.stdin.take();
        Self {
            child,
            orders,
            _said: said,
        }
    }

    fn order(&mut self, order: &str) {
        let orders = self.orders.as_mut().expect("still open");
        writeln!(orders, "{order}").expect("the covering process listens");
    }
}

impl Drop for Cover {
    fn drop(&mut self) {
        drop(self.orders.take());
        let _ = self.child.wait();
    }
}

/// While everything is drawn the tracker sleeps until an event, so a
/// window raised without being shown, moved, resized or activated is only
/// noticed if Windows reports the new order. One such event could be
/// another window's; fifteen in a row, half of them within a second, are
/// not.
#[test]
#[ignore = "takes over the desktop: desktop-session.yml runs it on a throwaway machine"]
fn a_window_raised_in_z_order_alone_is_noticed() {
    on_a_desktop_nobody_uses();
    let tracker = SystemExposureTracker::new();
    let (window, watch) = watched(&tracker);
    let mut cover = Cover::under(&window);
    let mut took: Vec<Duration> = (0..RAISES)
        .map(|_| {
            until(&watch, Exposure::Visible);
            // Let the events of the way down pass.
            let quiet = Instant::now();
            while quiet.elapsed() < Duration::from_millis(300) {
                pump();
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(watch.exposure(), Exposure::Visible);
            cover.order("raise");
            let took = until(&watch, Exposure::Covered);
            cover.order("lower");
            took
        })
        .collect();
    took.sort_unstable();
    println!(
        "raised {RAISES} times: noticed after {:?} at the median, {:?} at most",
        took[RAISES / 2],
        took[RAISES - 1]
    );
    assert!(took[RAISES / 2] < Duration::from_secs(1), "{took:?}");
}

#[test]
#[ignore = "turns the display off: desktop-session.yml runs it on a throwaway machine"]
fn a_display_turned_off_stops_the_drawing_until_it_is_on_again() {
    on_a_desktop_nobody_uses();
    let tracker = SystemExposureTracker::new();
    let (window, watch) = watched(&tracker);
    until(&watch, Exposure::Visible);
    window.display_power(2);
    let off = until(&watch, Exposure::DisplayOff);
    window.display_power(-1);
    let on = until(&watch, Exposure::Visible);
    println!("display off noticed after {off:?}, on after {on:?}");
}

/// Last of all: nothing here can unlock the session again.
#[test]
#[ignore = "locks the session: desktop-session.yml runs it on a throwaway machine"]
fn a_locked_session_stops_the_drawing() {
    on_a_desktop_nobody_uses();
    let tracker = SystemExposureTracker::new();
    let (_window, watch) = watched(&tracker);
    until(&watch, Exposure::Visible);
    let asked = Command::new("rundll32.exe")
        .arg("user32.dll,LockWorkStation")
        .status()
        .expect("rundll32");
    assert!(asked.success());
    let locked = until(&watch, Exposure::SessionLocked);
    println!("session lock noticed after {locked:?}");
}
