//! Open Record — platform integration.
//!
//! Houses the per-OS implementations of file dialogs, notifications,
//! clipboard, global and in-app hotkeys, DPI scaling, multi-monitor
//! awareness, accessibility hooks and window lifecycle, the resource
//! monitor ([`SystemResourceMonitor`]), the clock recordings are named
//! after ([`clock::local_time`]) and the compositor settings that keep the
//! window's blurred backdrop ([`SystemWindowBackdrop`]).
//!
//! See `TASK.md` sections 3 and 13.
//!
//! `unsafe` is denied crate-wide. Only the FFI modules of the resource
//! monitor (`resources/windows/ffi.rs`, `resources/macos/ffi.rs`), of the
//! clock (`clock/win32.rs`) and of the window backdrop (`backdrop/win32.rs`)
//! allow it, with `clippy::undocumented_unsafe_blocks` enabled (ADR-0015,
//! ADR-0027, ADR-0032, same policy as ADR-0008 for the capture crate).

#![deny(unsafe_code)]
#![deny(missing_docs)]

pub mod backdrop;
pub mod clock;
pub mod resources;

pub use backdrop::SystemWindowBackdrop;
pub use resources::SystemResourceMonitor;

#[cfg(target_os = "windows")]
pub mod windows;

#[cfg(target_os = "linux")]
pub mod linux;

#[cfg(target_os = "macos")]
pub mod macos;
