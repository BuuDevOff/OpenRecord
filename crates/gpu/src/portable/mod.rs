//! The graphics card on Linux (Vulkan) and macOS (Metal), through `wgpu`
//! (ADR-0393): the device a pipeline draws with ([`WgpuDevice`]), sources
//! uploaded to it ([`UploadSlot`]) and the compositor's passes
//! ([`SceneEngine`]), the ports of the Direct3D 11 ones to WGSL.
//!
//! Frames come from CPU memory and go back to it: no capture gives textures
//! here yet. Only the effects of plugins ([`EffectEngine`], ADR-0455) give
//! theirs to the compositor of the same device. A texture imported from the system (a DMA-BUF, an IOSurface)
//! would be one more way to make a [`SourceTexture`]; nothing after it would
//! change.
//!
//! The system's Vulkan loader is opened when a device is asked for: without
//! one there is no adapter, and the callers say so and draw on the CPU.
//!
//! The passes are compute shaders on storage buffers. Blending on 32-bit
//! float render targets, which the Direct3D 11 passes use, is not something
//! every card offers there, and a buffer is read back without the row
//! padding textures have.

mod device;
mod effect;
mod engine;
mod frames;
mod layout;
mod passes;
mod upload;

pub use device::{
    enumerate_adapters, AdapterInfo, AdapterPreference, DeviceId, WgpuDevice, WgpuDeviceFactory,
};
pub use effect::{Effect, EffectEngine, EffectStep, TextureStore};
pub use engine::{LayerDraw, OutputFormat, SceneEngine};
pub use frames::{Rows, BACKEND};
pub use upload::{SourceTexture, UploadSlot};

pub use crate::effect::EffectParams;
pub use crate::params::{
    ClipLines, FitPlacement, LayerBlend, LayerFilter, LayerParams, TransitionMix, YuvMatrix,
};
