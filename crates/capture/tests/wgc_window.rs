//! Window capture through Windows.Graphics.Capture (TASK.md 4.1b).
//!
//! Every test uses a plain Win32 window of its own, a popup filled with
//! one colour, never an Open Record window. The listing tests place it off
//! the desktop. The capture test places it on the primary display behind
//! every other window: GDI does not paint the parts of a window outside
//! the desktop, so an off-desktop window is captured black. The listing and opening tests run everywhere; the
//! capture test needs an interactive desktop session, so it is ignored
//! by default. Run it with:
//!
//! ```text
//! cargo test -p openrecord-capture --test wgc_window -- --ignored --nocapture
//! ```
//!
//! Window titles are user content: these tests never print one, not even
//! their own window's.

#![cfg(windows)]

use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{
    CaptureError, CaptureEvent, VideoCaptureConfig, VideoCapturePort, VideoSourceKind,
};
use openrecord_application::services::window_keys::{self, WindowIdentity};
use openrecord_capture::windows::WindowsCapturePort;
use openrecord_media_core::{PixelFormat, SystemMediaClock, VideoFrame};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, UpdateWindow};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, PostMessageW, PostQuitMessage,
    RegisterClassW, SetWindowPos, ShowWindow, TranslateMessage, HWND_BOTTOM, MSG, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_SHOWNOACTIVATE, WM_CLOSE, WM_DESTROY, WNDCLASSW,
    WS_EX_NOACTIVATE, WS_POPUP,
};

const CLASS: PCWSTR = w!("OpenRecordCaptureTestWindow");
const TITLE: &str = "Open Record capture test window";
const TITLE_W: PCWSTR = w!("Open Record capture test window");
/// The fill colour, `0x00BBGGRR`: red 0x20, green 0xC0, blue 0x60.
const FILL: COLORREF = COLORREF(0x0060_C020);
const FILL_BGR: [u8; 3] = [0x60, 0xC0, 0x20];
const WIDTH: i32 = 320;
const HEIGHT: i32 = 240;
/// Where the test window goes.
#[derive(Debug, Clone, Copy)]
enum Place {
    /// Far outside any desktop, so the window never shows on screen.
    OffScreen,
    /// On the primary display, behind every other window.
    Behind,
}
const WAIT: Duration = Duration::from_secs(5);

/// A popup window of this test, filled with [`FILL`], with its own
/// message loop on a thread of its own. Closed when dropped.
struct TestWindow {
    handle: isize,
    thread: Option<JoinHandle<()>>,
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_DESTROY {
        // SAFETY: called on the window's own thread, which runs the loop.
        unsafe { PostQuitMessage(0) };
        return LRESULT(0);
    }
    // SAFETY: the arguments are the ones Windows passed to this procedure.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

impl TestWindow {
    fn open(place: Place) -> Self {
        let (sender, receiver) = crossbeam_channel::bounded(1);
        let origin = match place {
            Place::OffScreen => -20_000,
            Place::Behind => 64,
        };
        let thread = std::thread::spawn(move || {
            // SAFETY: plain Win32 window creation on this thread, which then
            // runs the window's message loop until the window is destroyed.
            unsafe {
                let instance = GetModuleHandleW(None).expect("module handle");
                let class = WNDCLASSW {
                    lpfnWndProc: Some(window_proc),
                    hInstance: instance.into(),
                    lpszClassName: CLASS,
                    hbrBackground: CreateSolidBrush(FILL),
                    ..Default::default()
                };
                // Fails harmlessly when an earlier test registered it.
                let _ = RegisterClassW(&raw const class);
                let hwnd = CreateWindowExW(
                    WS_EX_NOACTIVATE,
                    CLASS,
                    TITLE_W,
                    WS_POPUP,
                    origin,
                    origin,
                    WIDTH,
                    HEIGHT,
                    None,
                    None,
                    Some(instance.into()),
                    None,
                )
                .expect("create the test window");
                match place {
                    Place::OffScreen => {
                        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    }
                    Place::Behind => {
                        SetWindowPos(
                            hwnd,
                            Some(HWND_BOTTOM),
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        )
                        .expect("show the test window behind the others");
                    }
                }
                // Paint now, so the window is filled before anyone sees it.
                let _ = UpdateWindow(hwnd);
                sender.send(hwnd.0 as isize).expect("send the handle");
                let mut message = MSG::default();
                while GetMessageW(&raw mut message, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&raw const message);
                    DispatchMessageW(&raw const message);
                }
            }
        });
        let handle = receiver.recv_timeout(WAIT).expect("the test window opened");
        Self {
            handle,
            thread: Some(thread),
        }
    }

    /// Close the window and wait until it is destroyed.
    fn close(&mut self) {
        let Some(thread) = self.thread.take() else {
            return;
        };
        let hwnd = HWND(self.handle as *mut std::ffi::c_void);
        // SAFETY: posting to a window of this process; WM_CLOSE makes the
        // default procedure destroy it on its own thread.
        unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) }.expect("post WM_CLOSE");
        thread.join().expect("the window thread ended");
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        self.close();
    }
}

/// Blue, green and red of the centre pixel of a CPU BGRA frame.
fn centre_bgr(frame: &VideoFrame) -> [u8; 3] {
    let VideoFrame::Cpu {
        format,
        width,
        height,
        stride,
        data,
        ..
    } = frame
    else {
        panic!("expected a CPU frame");
    };
    assert_eq!(*format, PixelFormat::Bgra8);
    assert!(*width > 0 && *height > 0);
    let at = (*height as usize / 2) * *stride as usize + (*width as usize / 2) * 4;
    [data[at], data[at + 1], data[at + 2]]
}

/// Whether `bgr` is the fill colour, within 2 per channel.
fn is_fill(bgr: [u8; 3]) -> bool {
    bgr.iter()
        .zip(FILL_BGR)
        .all(|(got, want)| got.abs_diff(want) <= 2)
}

fn port() -> WindowsCapturePort {
    WindowsCapturePort::new(Arc::new(SystemMediaClock::new()))
}

#[test]
fn own_windows_are_described_but_not_listed() {
    let mut window = TestWindow::open(Place::OffScreen);
    let descriptor =
        WindowsCapturePort::describe_window(window.handle).expect("the window is described");
    assert_eq!(descriptor.kind, VideoSourceKind::Window);
    assert!(descriptor.id.as_str().starts_with("windows.window:"));
    assert!(
        window_keys::live_part(descriptor.id.as_str())
            .ends_with(&format!(":{}", std::process::id())),
        "the id names the owning process"
    );
    assert_eq!(
        window_keys::identity_of(descriptor.id.as_str()),
        Some(own_identity()),
        "the id carries the image and class"
    );
    assert!(descriptor.display_name == TITLE, "the title was not read");
    let (width, height) = descriptor.native_resolution.expect("a size");
    assert!(width > 0 && height > 0, "{width}x{height}");

    let sources = block_on(port().enumerate()).expect("enumerate");
    let own = format!(":{}", std::process::id());
    let windows: Vec<_> = sources
        .iter()
        .filter(|source| source.kind == VideoSourceKind::Window)
        .collect();
    assert!(
        windows
            .iter()
            .all(|source| !window_keys::live_part(source.id.as_str()).ends_with(&own)),
        "a window of this process was listed"
    );
    assert!(
        windows
            .iter()
            .all(|source| !source.display_name.trim().is_empty()),
        "an untitled window was listed"
    );
    // Displays come first, so the default source stays the primary display.
    let first_window = sources
        .iter()
        .position(|source| source.kind == VideoSourceKind::Window);
    let last_display = sources
        .iter()
        .rposition(|source| source.kind == VideoSourceKind::Display);
    if let (Some(first_window), Some(last_display)) = (first_window, last_display) {
        assert!(last_display < first_window, "displays are listed first");
    }
    println!(
        "{} displays, {} windows listed",
        sources.len() - windows.len(),
        windows.len()
    );

    window.close();
    assert!(
        WindowsCapturePort::describe_window(window.handle).is_none(),
        "a closed window is still described"
    );
}

/// The identity of this test's windows: the test binary and the test
/// window class.
fn own_identity() -> WindowIdentity {
    let exe = std::env::current_exe().expect("the test's own path");
    WindowIdentity::new(
        &exe.file_name().unwrap().to_string_lossy(),
        "OpenRecordCaptureTestWindow",
    )
}

/// What a restart does to a window: the saved key names a handle that is
/// gone, and the same application window comes back with a new one. The
/// saved key and title find it among the windows open now; a window of
/// another class does not match.
#[test]
fn a_window_opened_again_is_found_by_its_saved_key() {
    let mut first = TestWindow::open(Place::OffScreen);
    let saved = WindowsCapturePort::describe_window(first.handle).expect("the window is described");
    first.close();
    let second = TestWindow::open(Place::OffScreen);
    let now = WindowsCapturePort::describe_window(second.handle).expect("the window is described");
    assert_ne!(
        window_keys::live_part(saved.id.as_str()),
        window_keys::live_part(now.id.as_str()),
        "the new window has a handle of its own"
    );
    let opened = block_on(port().open(&saved, VideoCaptureConfig::default()));
    assert!(opened.is_err(), "the saved handle still opened");

    // The desktop window: another image and class, listed first.
    // SAFETY: GetDesktopWindow has no preconditions.
    let desktop = unsafe { windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow() };
    let other = WindowsCapturePort::describe_window(desktop.0 as isize).expect("the desktop");
    let sources = [other, now.clone()];
    let found = window_keys::find_window_source(&sources, saved.id.as_str(), &saved.display_name)
        .expect("the window is found again");
    assert_eq!(found.id, now.id);
    // Without its window open, nothing else is taken for it.
    assert!(
        window_keys::find_window_source(&sources[..1], saved.id.as_str(), &saved.display_name)
            .is_none()
    );
}

#[test]
fn a_window_closed_before_opening_is_a_closed_source() {
    let mut window = TestWindow::open(Place::OffScreen);
    let descriptor =
        WindowsCapturePort::describe_window(window.handle).expect("the window is described");
    window.close();
    let opened = block_on(port().open(&descriptor, VideoCaptureConfig::default()));
    if WindowsCapturePort::is_supported() {
        assert!(
            matches!(opened, Err(CaptureError::SourceClosed)),
            "{:?}",
            opened.err()
        );
    } else {
        assert!(matches!(opened, Err(CaptureError::UnsupportedConfig(_))));
    }
}

#[test]
#[ignore = "needs an interactive Windows desktop session; run with --ignored"]
fn a_window_is_captured_until_it_closes() {
    assert!(WindowsCapturePort::is_supported(), "WGC not supported");
    let mut window = TestWindow::open(Place::Behind);
    let descriptor =
        WindowsCapturePort::describe_window(window.handle).expect("the window is described");
    let config = VideoCaptureConfig {
        frame_queue_capacity: 8,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(port().open(&descriptor, config)).expect("open the window");
    opened.session.start().expect("start capture");

    // WGC delivers when the content changes: wait for a frame showing the
    // fill colour.
    let deadline = Instant::now() + WAIT;
    let mut frames = 0_u32;
    let mut last = None;
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        let Ok(captured) = opened.frames.recv_timeout(left) else {
            break;
        };
        frames += 1;
        assert_eq!(captured.source, descriptor.id);
        let centre = centre_bgr(&captured.frame);
        last = Some(centre);
        if is_fill(centre) {
            break;
        }
    }
    println!("{frames} frames until the fill colour, last centre BGR {last:02x?}");
    assert!(
        last.is_some_and(is_fill),
        "the window's colour was not captured"
    );

    // Closing the window ends the capture as a lost source.
    let closing = Instant::now();
    window.close();
    let deadline = closing + WAIT;
    let mut closed = false;
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        match opened.events.recv_timeout(left) {
            Ok(CaptureEvent::SourceClosed) => {
                closed = true;
                break;
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    assert!(closed, "no SourceClosed after the window closed");
    println!("source closed {:?} after the window", closing.elapsed());
    opened.session.stop().expect("stop capture");
    let metrics = opened.session.metrics();
    println!(
        "delivered {}, dropped {}",
        metrics.frames_delivered, metrics.frames_dropped
    );
    assert!(metrics.frames_delivered >= 1);
}
