//! A window that asks Windows to keep it out of captures is captured the
//! way Windows delivers it, and Open Record says which protection it has
//! (ADR-0132, `TASK.md` 4.9).
//!
//! Each test opens a plain window of its own far outside the desktop, as
//! `protected_surface.rs` does, and sets the affinity of that window only.
//! This is the one file of the workspace that may name the call which sets
//! it (`protected_content_policy.rs`): the application reads the affinity
//! of a window and never changes it. The same picture is read once without
//! a protection, so black means the protection.
//!
//! The capture of a whole display is tried too, with windows that show on
//! it. `cargo test` skips that one: it runs on a machine made for the run, by
//! `.github/workflows/desktop-session.yml`.

#![cfg(windows)]

#[path = "support/picture.rs"]
mod picture;
#[path = "support/session.rs"]
mod session;

use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{
    VideoCaptureConfig, VideoCapturePort, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::ports::source_status::{CaptureProtection, ContentProtectionProbe};
use openrecord_capture::windows::duplication::DxgiDuplicationPort;
use openrecord_capture::windows::{WindowsCapturePort, WindowsContentProtection};
use openrecord_media_core::{SystemMediaClock, VideoFrame};
use picture::{captured, is_drawn};
use windows::core::w;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dxgi::DXGI_SWAP_CHAIN_FLAG;
use windows::Win32::Graphics::Gdi::UpdateWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_MONITOR,
    WDA_NONE, WINDOW_DISPLAY_AFFINITY, WINDOW_STYLE, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

/// How long a protected window is watched.
const WATCHED: Duration = Duration::from_secs(3);
/// Pictures that may have been on their way as the protection was set.
const ON_THEIR_WAY: usize = 2;

fn protect(window: isize, affinity: WINDOW_DISPLAY_AFFINITY) {
    let window = HWND(window as *mut std::ffi::c_void);
    // SAFETY: a window of this process, open until its capture ends.
    unsafe { SetWindowDisplayAffinity(window, affinity) }.expect("Windows takes the affinity");
}

/// What is captured of a window that has `affinity` before its capture
/// opens; Open Record must say it is `said`.
fn protected_before(
    affinity: WINDOW_DISPLAY_AFFINITY,
    said: CaptureProtection,
    enough: impl FnMut(&[[u8; 3]], Duration) -> bool,
) -> Option<Vec<[u8; 3]>> {
    captured(
        DXGI_SWAP_CHAIN_FLAG(0),
        |window| protect(window.handle, affinity),
        |key| assert_eq!(WindowsContentProtection::new().window_protection(key), said),
        enough,
    )
}

/// What is captured of a window after it took `affinity` while its picture
/// was being captured.
fn protected_during(
    affinity: WINDOW_DISPLAY_AFFINITY,
    said: CaptureProtection,
) -> Option<Vec<[u8; 3]>> {
    let (window, key) = (Cell::new(0), RefCell::new(String::new()));
    let mut protected = None;
    let seen = captured(
        DXGI_SWAP_CHAIN_FLAG(0),
        |opened| window.set(opened.handle),
        |named| named.clone_into(&mut key.borrow_mut()),
        |seen, ran| {
            if protected.is_none() && seen.last().copied().is_some_and(is_drawn) {
                protect(window.get(), affinity);
                let probe = WindowsContentProtection::new();
                assert_eq!(probe.window_protection(&key.borrow()), said);
                protected = Some((ran, seen.len()));
            }
            protected.is_some_and(|(at, _)| ran > at + WATCHED)
        },
    )?;
    let (_, before) = protected.expect("the picture was captured first");
    Some(seen[before..].to_vec())
}

fn is_black(bgr: [u8; 3]) -> bool {
    bgr == [0, 0, 0]
}

#[test]
fn a_window_without_protection_is_captured_as_drawn_and_said_visible() {
    let _ = protected_before(WDA_NONE, CaptureProtection::Visible, |seen, _| {
        seen.last().copied().is_some_and(is_drawn)
    });
}

/// Windows may deliver black pictures or none at all (none, on Windows 11
/// build 26300): never what the window shows.
#[test]
fn a_window_protected_before_its_capture_is_never_seen_and_is_said_so() {
    for (affinity, said) in [
        (WDA_MONITOR, CaptureProtection::DrawnBlack),
        (WDA_EXCLUDEFROMCAPTURE, CaptureProtection::Excluded),
    ] {
        let Some(seen) = protected_before(affinity, said, |_, ran| ran > WATCHED) else {
            return;
        };
        println!("{said:?} before: {} pictures", seen.len());
        assert!(
            seen.iter().all(|bgr| is_black(*bgr)),
            "{said:?}: {seen:02x?}"
        );
    }
}

/// On the same build a window kept to the screen turns black, then sends
/// nothing; one left out sends nothing more.
#[test]
fn a_window_protected_during_its_capture_is_not_seen_any_more_and_is_said_so() {
    for (affinity, said) in [
        (WDA_MONITOR, CaptureProtection::DrawnBlack),
        (WDA_EXCLUDEFROMCAPTURE, CaptureProtection::Excluded),
    ] {
        let Some(seen) = protected_during(affinity, said) else {
            return;
        };
        println!("{said:?} during: {} pictures", seen.len());
        let shown = seen.iter().take_while(|bgr| !is_black(**bgr)).count();
        assert!(shown <= ON_THEIR_WAY, "{said:?}: {seen:02x?}");
        assert!(
            seen[shown..].iter().all(|bgr| is_black(*bgr)),
            "{said:?}: {seen:02x?}"
        );
    }
}

/// `SS_GRAYRECT` and `SS_WHITERECT` (winuser.h): a control filled with one
/// colour by Windows.
const GREY: WINDOW_STYLE = WINDOW_STYLE(5);
const WHITE: WINDOW_STYLE = WINDOW_STYLE(6);
/// Where the windows are on the display, and the size of the one in front.
const PLACE: i32 = 100;
const SIDE: i32 = 200;

/// A window of one colour above every ordinary one, destroyed on drop.
struct Shown(HWND);

impl Shown {
    fn new(colour: WINDOW_STYLE, place: i32, side: i32) -> Self {
        // SAFETY: a window of a system class, made, painted and destroyed on
        // this thread.
        unsafe {
            let window = CreateWindowExW(
                WS_EX_TOPMOST,
                w!("STATIC"),
                w!("Open Record protected test window"),
                WS_POPUP | WS_VISIBLE | colour,
                place,
                place,
                side,
                side,
                None,
                None,
                None,
                None,
            )
            .expect("create a window on the display");
            let _ = UpdateWindow(window);
            Self(window)
        }
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        // SAFETY: made on this thread, which still runs.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// The blue, green and red of the middle of the front window in each picture
/// of the display `port` delivers.
fn seen_on_display(port: &dyn VideoCapturePort) -> Vec<[u8; 3]> {
    let display: VideoCaptureSourceDescriptor = block_on(port.enumerate())
        .expect("enumerate")
        .into_iter()
        .find(|source| source.kind == VideoSourceKind::Display)
        .expect("a display");
    let mut opened =
        block_on(port.open(&display, VideoCaptureConfig::default())).expect("open the display");
    opened.session.start().expect("start capture");
    let started = Instant::now();
    let mut seen = Vec::new();
    while started.elapsed() < WATCHED || seen.is_empty() && started.elapsed() < WATCHED * 5 {
        let Ok(captured) = opened.frames.recv_timeout(Duration::from_millis(50)) else {
            continue;
        };
        let VideoFrame::Cpu { stride, data, .. } = &captured.frame else {
            panic!("expected a frame in memory");
        };
        let middle = usize::try_from(PLACE + SIDE / 2).expect("on the display");
        let at = middle * *stride as usize + middle * 4;
        seen.push([data[at], data[at + 1], data[at + 2]]);
    }
    opened.session.stop().expect("stop capture");
    seen
}

#[test]
#[ignore = "puts windows on the display; run by desktop-session.yml"]
fn a_protected_window_is_not_seen_in_the_capture_of_its_display() {
    assert!(
        std::env::var_os("OPENRECORD_THROWAWAY_DESKTOP").is_some_and(|value| value == "1"),
        "only on a machine made for the run"
    );
    let clock = Arc::new(SystemMediaClock::new());
    let ports: [(&str, Box<dyn VideoCapturePort>); 2] = [
        (
            "Windows.Graphics.Capture",
            Box::new(WindowsCapturePort::new(clock.clone())),
        ),
        (
            "desktop duplication",
            Box::new(DxgiDuplicationPort::new(clock)),
        ),
    ];
    // Behind the protected one, to be seen where it is left out.
    let _behind = Shown::new(GREY, PLACE / 2, SIDE * 2);
    for (name, port) in &ports {
        for affinity in [WDA_NONE, WDA_MONITOR, WDA_EXCLUDEFROMCAPTURE] {
            let front = Shown::new(WHITE, PLACE, SIDE);
            protect(front.0 .0 as isize, affinity);
            // Until the display shows it so.
            std::thread::sleep(Duration::from_millis(500));
            let seen = seen_on_display(port.as_ref());
            println!("{name}, {affinity:?}: {seen:02x?}");
            assert!(!seen.is_empty(), "{name}: no picture of the display");
            let expected = |bgr: &[u8; 3]| match affinity {
                WDA_NONE => *bgr == [0xFF; 3],
                WDA_MONITOR => is_black(*bgr),
                _ => !is_black(*bgr) && *bgr != [0xFF; 3],
            };
            assert!(
                seen.iter().all(expected),
                "{name}, {affinity:?}: {seen:02x?}"
            );
        }
    }
}
