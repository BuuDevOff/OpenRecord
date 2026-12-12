//! Open Record — capture adapters.
//!
//! This crate will contain platform adapters that implement
//! [`openrecord_application::ports::capture::CapturePort`]:
//!
//! - Windows: WGC + DXGI output duplication; Media Foundation for cameras.
//! - Linux: PipeWire + `xdg-desktop-portal` for Wayland; X11 fallback; V4L2.
//! - macOS: ScreenCaptureKit; AVFoundation for cameras.
//!
//! No adapter is implemented yet. The platform-specific modules are gated
//! by `cfg(target_os)` and start as empty stubs.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

#[cfg(target_os = "windows")]
pub mod windows;

#[cfg(target_os = "linux")]
pub mod linux;

#[cfg(target_os = "macos")]
pub mod macos;
