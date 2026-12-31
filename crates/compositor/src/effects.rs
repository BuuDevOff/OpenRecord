//! The shaders of plugins, made ready for the Direct3D 11 compositor
//! (ADR-0455).

use std::sync::Arc;

use openrecord_application::ports::compositor::EffectCompiler;
use openrecord_gpu::d3d11::compile_effect;
use openrecord_gpu::effect::EffectShader;

/// Reads, checks and compiles WGSL for [`crate::D3d11Compositor`].
#[derive(Debug, Clone, Copy, Default)]
pub struct D3d11EffectCompiler;

impl EffectCompiler for D3d11EffectCompiler {
    fn compile(&self, shader: &str) -> Result<Arc<[u8]>, String> {
        EffectShader::new(shader)
            .and_then(|shader| compile_effect(&shader))
            .map(Arc::from)
            .map_err(|error| error.to_string())
    }
}
