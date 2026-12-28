//! Open Record — NVIDIA NVENC encoder backend (ADR-0018).
//!
//! Encodes H.264, HEVC and AV1 behind the encoder port of ADR-0005: on
//! Windows from NV12 Direct3D 11 textures of the pipeline's shared device
//! (ADR-0017), on Linux from NV12 frames in CPU memory (ADR-0401).
//!
//! - [`config`], [`timing`] and [`error`] are pure and compile on every
//!   platform: the mapping of a `VideoEncoderConfig` to NVENC
//!   settings, decoding timestamps and status codes. [`bitstream`]
//!   re-exports the shared Annex B and parameter-set parsing and the
//!   `avcC`/`hvcC` records of `openrecord_media_core::bitstream`, and adds
//!   the conversion to length-prefixed NAL units.
//! - The driver interface exists on Windows and Linux, loaded at run time:
//!   [`library`], the FFI declarations, the session, the encoder, the
//!   backend and the driver probe of the capability report
//!   ([`NvencDriverProbe`], ADR-0167). Only the loader, the FFI, the
//!   session and the encoder may use `unsafe`, and every block states why
//!   it is sound.
//! - What differs between the two systems is behind three modules with the
//!   same names on both: `device` (Direct3D 11, or the CUDA context of
//!   [`cuda`]), and the inputs of the session and of the encoder.

#![deny(unsafe_code)]
#![deny(missing_docs)]

#[cfg(any(windows, target_os = "linux"))]
mod backend;
pub mod bitstream;
pub mod config;
#[cfg(target_os = "linux")]
pub mod cuda;
#[cfg(target_os = "linux")]
#[path = "device/cuda.rs"]
mod device;
#[cfg(windows)]
#[path = "device/direct3d.rs"]
mod device;
#[cfg(any(windows, target_os = "linux"))]
mod encoder;
pub mod error;
#[cfg(any(windows, target_os = "linux"))]
mod guid;
#[cfg(any(windows, target_os = "linux"))]
pub mod library;
#[cfg(any(windows, target_os = "linux"))]
mod presence;
#[cfg(any(windows, target_os = "linux"))]
mod session;
#[cfg(any(windows, target_os = "linux"))]
mod sys;
pub mod timing;

#[cfg(any(windows, target_os = "linux"))]
pub use backend::{controls, descriptor, probe, CodecProbe, NvencBackend, PresetSummary, Probe};
#[cfg(any(windows, target_os = "linux"))]
pub use encoder::NvencEncoder;
#[cfg(any(windows, target_os = "linux"))]
pub use presence::NvencDriverProbe;

/// Identifier of this backend.
pub const NVENC_BACKEND_ID: &str = "hardware.nvenc";

/// `NV_ENC_BUFFER_FORMAT_NV12`, as listed in [`CodecProbe::input_formats`].
pub const BUFFER_FORMAT_NV12: u32 = 1;
