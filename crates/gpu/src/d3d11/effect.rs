//! A plugin's effect on Direct3D 11 (ADR-0455).

use windows::Win32::Graphics::Direct3D11::ID3D11PixelShader;

use super::shader::compile_text;
use crate::effect::{EffectShader, MAX_PARAM_VECTORS};
use crate::GpuError;

/// Constants of a pass of an effect: `OrFrame` of its WGSL.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EffectParams {
    /// Width and height of the picture made, in pixels.
    pub size: [f32; 2],
    /// Seconds since the effect was put on the source.
    pub time: f32,
    /// Which pass this is, from 0.
    pub pass_index: u32,
    /// What the user set, in the plugin's order.
    pub params: [[f32; 4]; MAX_PARAM_VECTORS],
}

/// An effect ready to run on one device.
pub struct Effect {
    pub(super) shader: ID3D11PixelShader,
}

impl std::fmt::Debug for Effect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Effect").finish_non_exhaustive()
    }
}

/// `effect` in the bytecode of Direct3D 11. It is of no device: keep it.
///
/// # Errors
///
/// [`GpuError::Invalid`] or the compiler's.
pub fn compile_effect(effect: &EffectShader) -> Result<Vec<u8>, GpuError> {
    compile_text(&effect.hlsl()?, c"or_main", c"ps_5_0")
}
