//! A protected picture is captured the way Windows delivers it (ADR-0132).
//!
//! A video player keeps its picture off captures with a swap chain Windows
//! shows on the screen only (`DXGI_SWAP_CHAIN_FLAG_DISPLAY_ONLY`). Each
//! test opens a plain Win32 window of its own far outside the desktop,
//! never an Open Record window, draws one colour in it on the WARP
//! software device and captures it through Windows.Graphics.Capture. The
//! same picture is read once without the protection and once with it, so
//! black means the protection and not a picture that was never drawn.
//!
//! A window that sets its display affinity is in `window_affinity.rs`. Not
//! covered: video decoded by a real DRM system.

#![cfg(windows)]

#[path = "support/picture.rs"]
mod picture;
#[path = "support/session.rs"]
mod session;

use picture::{captured, is_drawn};
use windows::Win32::Graphics::Dxgi::{DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_CHAIN_FLAG_DISPLAY_ONLY};

#[test]
fn an_open_picture_is_captured_as_drawn() {
    let _ = captured(
        DXGI_SWAP_CHAIN_FLAG(0),
        |_| {},
        |_| {},
        |seen, _| seen.last().copied().is_some_and(is_drawn),
    );
}

#[test]
fn a_picture_kept_to_the_screen_is_captured_black_and_is_not_a_loss() {
    let Some(seen) = captured(
        DXGI_SWAP_CHAIN_FLAG_DISPLAY_ONLY,
        |_| {},
        |_| {},
        |seen, _| seen.len() >= 10,
    ) else {
        return;
    };
    assert!(
        seen.iter().all(|bgr| *bgr == [0, 0, 0]),
        "a protected picture was captured: {seen:02x?}"
    );
}
