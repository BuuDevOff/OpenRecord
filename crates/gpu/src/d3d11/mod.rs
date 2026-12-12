//! Direct3D 11 interop (ADR-0017): the device shared by a pipeline, the
//! guard of its immediate context, texture pools, and the
//! [`PooledTexture`] behind `"d3d11"` `GpuTextureHandle`s.
//!
//! This is the only module of the crate that may use `unsafe`: COM and
//! Direct3D 11 calls require it. Every `unsafe` block states why it is
//! sound.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

mod context;
mod copy;
mod device;
mod pool;
mod readback;
mod timing;

pub use context::ContextGuard;
pub use copy::{copy_region, copy_texture};
pub use device::{
    enumerate_adapters, AdapterInfo, AdapterPreference, D3d11Device, DeviceId, NVIDIA_VENDOR_ID,
};
pub use pool::{PoolStats, PooledTexture, TexturePool, TexturePoolConfig};
pub use readback::{read_texture, write_texture, CpuImage};
pub use timing::{GpuTimer, TimerSpan};

/// `GpuTextureHandle::backend` of textures made by this module.
pub const BACKEND: &str = "d3d11";
