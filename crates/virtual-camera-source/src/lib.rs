//! Open Record — the camera media source DLL (ADR-0016).
//!
//! On Windows 11, Open Record creates a virtual camera with
//! `MFCreateVirtualCamera`, pointing at this DLL's CLSID. The Windows
//! Camera Frame Server loads the DLL, as Local Service in Session 0, and
//! activates the media source it exports. The source reads frames from
//! the shared frame ring that Open Record writes and hands them to every
//! application using the camera.
//!
//! Layout, following Microsoft's Frame Server documentation
//! (<https://learn.microsoft.com/en-us/windows-hardware/drivers/stream/frame-server-custom-media-source>)
//! and, where the documentation is silent, its VirtualCamera sample
//! (`VirtualCameraMediaSourceActivate.cpp`,
//! <https://raw.githubusercontent.com/microsoft/Windows-Camera/master/Samples/VirtualCamera/VirtualCameraMediaSource/VirtualCameraMediaSourceActivate.cpp>):
//!
//! - `exports`: `DllGetClassObject` and `DllCanUnloadNow`, the only two
//!   exports, backed by object and lock counters;
//! - `factory`: the class factory, which creates the activation object;
//! - `activate`: `IMFActivate`, whose attributes are copied into the
//!   source when it is activated;
//! - `source`: `IMFMediaSourceEx`, `IKsControl` and `IMFGetService`;
//! - `stream`: `IMFMediaStream2` and its frame pacing thread;
//! - `media_types`, `sample`, `ring_reader`, `clock`: helpers.
//!
//! This DLL runs inside a system service shared by every application
//! using a camera, and the release profile aborts on panic, so a panic
//! would take the camera service down. The crate denies the lints that
//! introduce panics, keeps arithmetic checked, and treats everything read
//! from the shared memory as untrusted (see `shared::ring`).
//!
//! Off Windows the crate is empty.

#![deny(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::unreachable,
    clippy::todo,
    clippy::unimplemented
)]
// windows-core's `#[implement]` expands to `#[inline(always)]` helpers.
#![allow(clippy::inline_always)]

/// The frame ring protocol, compiled from the app crate's sources: the two
/// crates are adapters and may not depend on each other (ADR-0002).
#[cfg(windows)]
#[allow(dead_code, missing_docs)]
#[path = "../../virtual-camera/src/shared/mod.rs"]
mod shared;

#[cfg(windows)]
mod activate;
#[cfg(windows)]
mod clock;
#[cfg(windows)]
mod com;
#[cfg(windows)]
mod events;
#[cfg(windows)]
mod exports;
#[cfg(windows)]
mod factory;
#[cfg(windows)]
mod media_types;
#[cfg(windows)]
mod ring_reader;
#[cfg(windows)]
mod sample;
#[cfg(windows)]
mod source;
#[cfg(windows)]
mod stream;

#[cfg(windows)]
pub use exports::{DllCanUnloadNow, DllGetClassObject};
