//! Open Record — platform integration.
//!
//! Houses the per-OS implementations of file dialogs, notifications,
//! clipboard, global and in-app hotkeys, DPI scaling, multi-monitor
//! awareness, accessibility hooks and window lifecycle.
//!
//! See `TASK.md` section 3.
//!
//! `unsafe` is denied crate-wide. Only FFI modules may allow it, with
//! `clippy::undocumented_unsafe_blocks` enabled, the policy ADR-0008 set
//! for the capture crate (ADR-0015).

#![deny(unsafe_code)]
#![deny(missing_docs)]

mod resources;

#[cfg(target_os = "windows")]
pub mod windows;

#[cfg(target_os = "linux")]
pub mod linux;

#[cfg(target_os = "macos")]
pub mod macos;
