//! Direct3D 11 interop (ADR-0017): the device shared by a pipeline, the
//! guard of its immediate context, texture pools, and the
//! [`PooledTexture`] behind `"d3d11"` `GpuTextureHandle`s, the
//! compositor's passes ([`ComposeEngine`]) and the program preview's
//! ([`PreviewEngine`], ADR-0030).
//!
//! This is the only module of the crate that may use `unsafe`: COM and
//! Direct3D 11 calls require it. Every `unsafe` block states why it is
//! sound.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

mod blend;
mod bridge;
mod compose;
mod context;
mod copy;
mod device;
mod done;
mod effect;
mod hdr;
mod inventory;
mod pool;
mod preview;
mod readback;
mod scrgb;
mod shader;
mod shown;
mod source_filter;
mod timing;
mod upload;

pub use bridge::{BridgeMode, DeviceBridge, DEFAULT_SYNC_TIMEOUT_MS};
pub use compose::{
    compile_compositor_shaders, nv12_bind_flags, ComposeEngine, GpuPassTimes, LayerDraw,
};
pub use context::ContextGuard;
pub use copy::{copy_region, copy_region_from, copy_texture, texture_bytes};
pub use device::{
    driver_version, enumerate_adapters, probe_feature_level, AdapterInfo, AdapterPreference,
    D3d11Device, DeviceId, NVIDIA_VENDOR_ID,
};
pub use effect::{compile_effect, Effect, EffectInputs};
pub use hdr::{
    create_p010_texture, p010_bind_flags, read_p010, HdrCurve, P010Engine, P010Image, P010Params,
};
pub use inventory::{live_devices, live_table, live_textures, live_video_memory, LiveTexture};
pub use pool::{dxgi_format, PoolStats, PooledTexture, TexturePool, TexturePoolConfig};
pub use preview::{
    PreviewEngine, PreviewStats, PreviewTicket, ReadWait, DEFAULT_RING_DEPTH, MAX_PREVIEW_SIDE,
    MAX_RING_DEPTH,
};
pub use readback::{read_texture, write_texture, CpuImage, TextureReader};
pub use scrgb::ScrgbEngine;
pub use shown::{presents_not_taken, PreviewSurface, ShownRows, SurfaceContent};
pub use source_filter::{
    filter_output_bind_flags, BackdropParams, ChromaKeyParams, ColorFilterParams, MaskParams,
    SourceFilterEngine,
};
pub use timing::{GpuTimer, TimerSpan};
pub use upload::{upload_image, UploadSlot};

pub use crate::effect::EffectParams;
pub use crate::params::{
    ClipLines, FitPlacement, LayerBlend, LayerFilter, LayerParams, TransitionMix, YuvMatrix,
    ALPHA_SCALE, MAX_CLIP_LINES, MAX_TEXELS_PER_PIXEL,
};

/// `GpuTextureHandle::backend` of textures made by this module.
pub const BACKEND: &str = "d3d11";
