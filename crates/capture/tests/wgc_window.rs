//! Window capture through Windows.Graphics.Capture (TASK.md 4.1b).
//!
//! Every test uses a plain Win32 window of its own, a popup filled with
//! one colour, never an Open Record window. The listing tests place it off
//! the desktop, and so does the resize test, which reads the frames' sizes
//! and not their pixels, on the WARP software device. On a window station
//! that shows no window, a service's, and on the CI runner, Windows refuses
//! to capture one: the resize test then says so and captures nothing. The
//! colour test places it on the primary display behind every other window:
//! GDI does not paint the parts of a window outside the desktop, so an
//! off-desktop window is captured black. The tests that show nothing run by
//! default; the colour test needs an interactive desktop session, so it is
//! ignored. Run it with:
//!
//! ```text
//! cargo test -p openrecord-capture --test wgc_window -- --ignored --nocapture
//! ```
//!
//! Window titles are user content: these tests never print one, not even
//! their own window's.

#![cfg(windows)]

use std::io::Write;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{
    CaptureError, CaptureEvent, VideoCaptureConfig, VideoCapturePort, VideoSourceKind,
};
use openrecord_application::services::window_keys::{self, WindowIdentity};
use openrecord_capture::windows::WindowsCapturePort;
use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device};
use openrecord_media_core::{PixelFormat, SystemMediaClock, VideoFrame};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, UpdateWindow};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::StationsAndDesktops::{
    GetProcessWindowStation, GetUserObjectInformationW, UOI_FLAGS, USEROBJECTFLAGS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, IsWindowVisible, PostMessageW,
    PostQuitMessage, RegisterClassW, SetWindowPos, ShowWindow, TranslateMessage, HWND_BOTTOM, MSG,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_SHOWNOACTIVATE,
    WM_CLOSE, WM_DESTROY, WNDCLASSW, WS_EX_NOACTIVATE, WS_POPUP,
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

    /// Resize the window where it is, without activating it.
    fn resize(&self, width: i32, height: i32) {
        // SAFETY: the window is open; the call is sent to its own thread,
        // which is in its message loop.
        unsafe {
            SetWindowPos(
                HWND(self.handle as *mut std::ffi::c_void),
                None,
                0,
                0,
                width,
                height,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        }
        .expect("resize the test window");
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

/// The flag of a window station that shows its windows (`WSF_VISIBLE`,
/// winuser.h).
const STATION_VISIBLE: u32 = 1;

/// Whether this process's window station shows windows: a service's does
/// not.
fn station_shows_windows() -> bool {
    let mut flags = USEROBJECTFLAGS::default();
    // SAFETY: the station's handle belongs to the process and is not
    // closed; `flags` is the structure `UOI_FLAGS` writes, with its size.
    unsafe {
        let station = GetProcessWindowStation().expect("a window station");
        GetUserObjectInformationW(
            windows::Win32::Foundation::HANDLE(station.0),
            UOI_FLAGS,
            Some((&raw mut flags).cast()),
            u32::try_from(std::mem::size_of::<USEROBJECTFLAGS>()).unwrap(),
            None,
        )
        .expect("the window station's flags");
    }
    flags.dwFlags & STATION_VISIBLE != 0
}

/// Whether `error` is the refusal of the CI runner, whose Windows captures
/// no window: `CreateForWindow` answers `E_INVALIDARG` for one that is open
/// and shown, on a station that shows windows. Anywhere else that answer is
/// a failure.
fn ci_captures_no_window(error: &CaptureError) -> bool {
    std::env::var_os("CI").is_some() && error.to_string().contains("0x80070057")
}

/// What decides whether Windows captures `window`, for a message.
fn seen(window: &TestWindow) -> String {
    let mut session = 0;
    // SAFETY: plain queries; the out-pointer is valid.
    let visible = unsafe {
        let _ = ProcessIdToSessionId(std::process::id(), &raw mut session);
        IsWindowVisible(HWND(window.handle as *mut std::ffi::c_void)).as_bool()
    };
    format!(
        "session {session}, its window station shows windows: {}, the test window is shown: \
         {visible}",
        station_shows_windows()
    )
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

/// A window grown, then shrunk, then closed while it is captured (TASK.md
/// 4.5b): the session makes its buffers again at each new size, frames go
/// on at that size, and closing ends the capture as a lost source.
#[test]
fn a_window_resized_while_captured_goes_on_at_its_new_size_until_it_closes() {
    if !WindowsCapturePort::is_supported() {
        println!("WGC is not supported here; nothing to capture");
        return;
    }
    let mut window = TestWindow::open(Place::OffScreen);
    let descriptor =
        WindowsCapturePort::describe_window(window.handle).expect("the window is described");
    let device = D3d11Device::create(AdapterPreference::Warp).expect("a WARP device");
    let port = WindowsCapturePort::with_gpu(Arc::new(SystemMediaClock::new()), device);
    let mut opened = match block_on(port.open(&descriptor, VideoCaptureConfig::default())) {
        Ok(opened) => opened,
        Err(error) if !station_shows_windows() || ci_captures_no_window(&error) => {
            // Past the test harness, which keeps the output of a test that
            // passes: a run that captured nothing must show in its log.
            let _ = writeln!(
                std::io::stderr(),
                "SKIPPED the resized window: Windows captures none here: {error} ({})",
                seen(&window)
            );
            return;
        }
        Err(error) => panic!("open the window: {error:?} ({})", seen(&window)),
    };
    opened.session.start().expect("start capture");

    let mut last_pts = None;
    for (width, height) in [(WIDTH, HEIGHT), (480, 300), (200, 150)] {
        window.resize(width, height);
        let wanted = (width.unsigned_abs(), height.unsigned_abs());
        let deadline = Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let captured = opened
                .frames
                .recv_timeout(left)
                .unwrap_or_else(|error| panic!("no frame of {wanted:?}: {error}"));
            assert!(
                last_pts <= Some(captured.capture_pts.ticks),
                "time went back"
            );
            last_pts = Some(captured.capture_pts.ticks);
            if captured.frame.size() == wanted {
                break;
            }
        }
    }

    window.close();
    let deadline = Instant::now() + WAIT;
    let mut events = Vec::new();
    while !events.contains(&CaptureEvent::SourceClosed) {
        let left = deadline.saturating_duration_since(Instant::now());
        events.push(
            opened
                .events
                .recv_timeout(left)
                .unwrap_or_else(|error| panic!("no SourceClosed after {events:?}: {error}")),
        );
    }
    assert_eq!(
        events,
        [CaptureEvent::Started, CaptureEvent::SourceClosed],
        "a resize is not a loss"
    );
    opened.session.stop().expect("stop capture");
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
