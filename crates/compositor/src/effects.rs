//! The shaders of plugins, made ready for the compositor of this system
//! (ADR-0455). Each is checked and bounded alone, so an error is that of one
//! file.

use std::sync::Arc;

use openrecord_application::ports::compositor::EffectCompiler;
#[cfg(windows)]
use openrecord_gpu::d3d11::compile_effect;
use openrecord_gpu::effect::EffectShader;

/// Reads, checks and compiles WGSL for [`crate::D3d11Compositor`].
#[cfg(windows)]
#[derive(Debug, Clone, Copy, Default)]
pub struct D3d11EffectCompiler;

#[cfg(windows)]
impl EffectCompiler for D3d11EffectCompiler {
    fn compile(&self, shader: &str) -> Result<Arc<[u8]>, String> {
        EffectShader::new(shader)
            .and_then(|shader| compile_effect(&shader))
            .map(Arc::from)
            .map_err(|error| error.to_string())
    }
}

/// Reads, checks and bounds WGSL for [`crate::WgpuCompositor`]. What it gives
/// is WGSL again: the driver compiles it at the first drawing.
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, Default)]
pub struct WgpuEffectCompiler;

#[cfg(not(windows))]
impl EffectCompiler for WgpuEffectCompiler {
    fn compile(&self, shader: &str) -> Result<Arc<[u8]>, String> {
        EffectShader::new(shader)
            .and_then(|shader| shader.wgsl())
            .map(|text| Arc::from(text.into_bytes()))
            .map_err(|error| error.to_string())
    }
}
