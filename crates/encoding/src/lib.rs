//! Open Record — encoder bindings.
//!
//! Planned bindings:
//!
//! - **Hardware:** NVENC (NVIDIA), AMF (AMD), Intel Quick Sync / oneVPL,
//!   VA-API (Linux), VideoToolbox (macOS).
//! - **Software:** x264, x265, libaom-av1, rav1e, libopus, FDK-AAC where
//!   licensing permits.
//!
//! The crate is only a reserved slot. See `TASK.md` section 7.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Placeholder for the encoder facade.
#[derive(Debug, Default)]
pub struct Encoders;
