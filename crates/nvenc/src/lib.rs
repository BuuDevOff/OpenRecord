//! Open Record — NVIDIA NVENC encoder backend (ADR-0018).
//!
//! Encodes H.264 and HEVC from NV12 Direct3D 11 textures of the pipeline's
//! shared device (ADR-0017), behind the encoder port of ADR-0005.
//!
//! - [`bitstream`], [`config`], [`timing`] and [`error`] are pure and
//!   compile on every platform: Annex B and parameter-set parsing, the
//!   `avcC`/`hvcC` records, the mapping of a `VideoEncoderConfig` to NVENC
//!   settings, decoding timestamps and status codes.
//! - The driver interface (loaded from `nvEncodeAPI64.dll` at run time)
//!   is Windows-only. Only those modules may use `unsafe`, and every block
//!   states why it is sound.

#![deny(unsafe_code)]
#![deny(missing_docs)]

pub mod bitstream;
pub mod config;
pub mod error;
#[cfg(windows)]
pub mod library;
pub mod timing;

/// Identifier of this backend.
pub const NVENC_BACKEND_ID: &str = "hardware.nvenc";
