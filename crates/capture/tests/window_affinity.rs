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

#![cfg(windows)]

#[path = "support/picture.rs"]
mod picture;
#[path = "support/session.rs"]
mod session;

use std::cell::{Cell, RefCell};
use std::time::Duration;

use openrecord_application::ports::source_status::{CaptureProtection, ContentProtectionProbe};
use openrecord_capture::windows::WindowsContentProtection;
use picture::{captured, is_drawn};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dxgi::DXGI_SWAP_CHAIN_FLAG;
use windows::Win32::UI::WindowsAndMessaging::{
    SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_MONITOR, WDA_NONE,
    WINDOW_DISPLAY_AFFINITY,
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
