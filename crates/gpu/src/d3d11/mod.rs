//! Direct3D 11 interop (ADR-0017).

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

/// `GpuTextureHandle::backend` of textures made by this module.
pub const BACKEND: &str = "d3d11";
