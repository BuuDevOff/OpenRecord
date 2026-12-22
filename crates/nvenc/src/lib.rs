//! Open Record — NVIDIA NVENC encoder backend (ADR-0018).
//!
//! Encodes H.264 and HEVC from NV12 Direct3D 11 textures of the pipeline's
//! shared device (ADR-0017), behind the encoder port of ADR-0005.
//!
//! - [`config`], [`timing`] and [`error`] are pure and compile on every
//!   platform: the mapping of a `VideoEncoderConfig` to NVENC
//!   settings, decoding timestamps and status codes. [`bitstream`]
//!   re-exports the shared Annex B and parameter-set parsing and the
//!   `avcC`/`hvcC` records of `openrecord_media_core::bitstream`, and adds
//!   the conversion to length-prefixed NAL units.
//! - The driver interface (loaded from `nvEncodeAPI64.dll` at run time)
//!   is Windows-only: [`library`], the FFI declarations, the session, the
//!   encoder, the backend and the driver probe of the capability report
//!   ([`NvencDriverProbe`], ADR-0167). Only the loader, the FFI, the
//!   session and the encoder may use `unsafe`, and every block states why
//!   it is sound.

#![deny(unsafe_code)]
#![deny(missing_docs)]

#[cfg(windows)]
mod backend;
pub mod bitstream;
pub mod config;
#[cfg(windows)]
mod encoder;
pub mod error;
#[cfg(windows)]
pub mod library;
#[cfg(windows)]
mod presence;
#[cfg(windows)]
mod session;
#[cfg(windows)]
mod sys;
pub mod timing;

#[cfg(windows)]
pub use backend::{controls, descriptor, probe, CodecProbe, NvencBackend, PresetSummary, Probe};
#[cfg(windows)]
pub use encoder::NvencEncoder;
#[cfg(windows)]
pub use presence::NvencDriverProbe;

/// Identifier of this backend.
pub const NVENC_BACKEND_ID: &str = "hardware.nvenc";

/// `NV_ENC_BUFFER_FORMAT_NV12`, as listed in [`CodecProbe::input_formats`].
pub const BUFFER_FORMAT_NV12: u32 = 1;
