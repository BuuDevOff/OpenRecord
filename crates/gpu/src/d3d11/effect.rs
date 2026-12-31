//! A plugin's effect on Direct3D 11 (ADR-0455).

use windows::Win32::Graphics::Direct3D11::ID3D11PixelShader;

use super::pool::PooledTexture;
use super::shader::compile_text;
use crate::effect::EffectShader;
use crate::GpuError;

/// What a pass of an effect reads.
#[derive(Debug, Clone, Copy)]
pub struct EffectInputs<'a> {
    /// What the pass before gave; the source for the first.
    pub picture: &'a PooledTexture,
    /// The source, as it was before the first pass.
    pub original: &'a PooledTexture,
    /// What the pass remembered gave last. Transparent without one.
    pub before: Option<&'a PooledTexture>,
    /// The user's picture. Transparent without one.
    pub image: Option<&'a PooledTexture>,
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
