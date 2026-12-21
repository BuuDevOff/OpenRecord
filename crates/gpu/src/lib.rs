//! Open Record — GPU interop shared by adapters (ADR-0017).
//!
//! Capture, compositor and hardware encoder adapters must hand textures to
//! one another without a CPU round trip, yet adapters may not depend on
//! each other (ADR-0002). This crate, in its own `GpuInterop` layer, holds
//! what they share: one Direct3D 11 device per pipeline, the guard that
//! serializes its immediate context, texture pools, and the concrete type
//! behind [`openrecord_media_core::GpuTextureHandle`] for the `"d3d11"`
//! backend.
//!
//! Only the `d3d11` module (Windows) may use `unsafe`, for COM and
//! Direct3D 11 calls; every block states why it is sound. On Linux and
//! macOS only the error types and the device loss recovery
//! ([`DeviceSupervisor`], ADR-0106) compile.

#![deny(unsafe_code)]
#![deny(missing_docs)]

mod device_loss;
mod error;
mod transfer;

#[cfg(windows)]
pub mod d3d11;

#[cfg(windows)]
pub use device_loss::D3d11DeviceFactory;
pub use device_loss::{
    DeviceEvent, DeviceFactory, DeviceHealth, DeviceLossStats, DeviceSupervisor, RecoveryPolicy,
};
pub use error::{
    is_device_lost_code, GpuError, DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED,
    DXGI_ERROR_DEVICE_RESET, DXGI_ERROR_DRIVER_INTERNAL_ERROR,
};
pub use transfer::{FrameTransfers, TransferCounters, TransferStats};
