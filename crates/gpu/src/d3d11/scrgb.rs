//! An HDR desktop's half-float picture to 8-bit SDR on Direct3D 11
//! (ADR-0303): one full-viewport pass, from a region of a captured surface
//! into a pooled BGRA texture. The arithmetic is that of
//! `openrecord_media_core::hdr::ScrgbToBgra`.

use std::sync::{Arc, OnceLock};

use openrecord_media_core::hdr::ScrgbToBgra;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Buffer, ID3D11PixelShader, ID3D11RasterizerState, ID3D11Texture2D, ID3D11VertexShader,
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT,
};

use super::context::ContextGuard;
use super::copy::{check_device, texture_desc};
use super::device::D3d11Device;
use super::pool::PooledTexture;
use super::shader::{compile_all, Compiled, ShaderSource};
use super::source_filter::{
    bind, create_constants, create_rasterizer, pixel_shader, render_view, shader_view,
    vertex_shader, viewport, write_constants,
};
use crate::GpuError;

/// Constants of the pass (`scrgb_to_bgra.hlsl`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct Constants {
    origin: [i32; 2],
    gain: f32,
    unused: f32,
}

const SHADERS: [ShaderSource; 2] = [
    ShaderSource {
        name: c"fullscreen.hlsl",
        text: include_str!("shaders/fullscreen.hlsl"),
        entry: c"main",
        target: c"vs_5_0",
        defines: &[],
    },
    ShaderSource {
        name: c"scrgb_to_bgra.hlsl",
        text: include_str!("shaders/scrgb_to_bgra.hlsl"),
        entry: c"main",
        target: c"ps_5_0",
        defines: &[],
    },
];

/// The shaders, compiled on first use, once per process.
fn bytecode() -> Result<&'static Compiled<2>, GpuError> {
    static BYTECODE: OnceLock<Result<Compiled<2>, GpuError>> = OnceLock::new();
    BYTECODE
        .get_or_init(|| compile_all(&SHADERS))
        .as_ref()
        .map_err(Clone::clone)
}

/// The scRGB to SDR pass on one device.
pub struct ScrgbEngine {
    device: Arc<D3d11Device>,
    vertex: ID3D11VertexShader,
    pixel: ID3D11PixelShader,
    rasterizer: ID3D11RasterizerState,
    constants: ID3D11Buffer,
}

impl std::fmt::Debug for ScrgbEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScrgbEngine")
            .field("device", &self.device.id())
            .finish_non_exhaustive()
    }
}

impl ScrgbEngine {
    /// The pass on `device`, compiling its shaders if no engine did.
    ///
    /// # Errors
    ///
    /// A shader or state the device refuses.
    pub fn new(device: Arc<D3d11Device>) -> Result<Self, GpuError> {
        let compiled = bytecode()?;
        Ok(Self {
            vertex: vertex_shader(&device, &compiled.bytecode[0])?,
            pixel: pixel_shader(&device, &compiled.bytecode[1])?,
            rasterizer: create_rasterizer(&device)?,
            constants: create_constants(&device)?,
            device,
        })
    }

    /// Draw the part of `source` at `origin`, of `output`'s size, into
    /// `output`, with the display's SDR white at `sdr_white_nits`.
    ///
    /// # Errors
    ///
    /// [`GpuError::WrongDevice`] for a guard or texture of another device;
    /// [`GpuError::Invalid`] unless `source` is an RGBA half-float texture
    /// shaders can read that holds the region, and `output` a BGRA8 render
    /// target; device errors.
    pub fn draw(
        &self,
        guard: &ContextGuard<'_>,
        source: &ID3D11Texture2D,
        origin: (u32, u32),
        output: &PooledTexture,
        sdr_white_nits: f32,
    ) -> Result<(), GpuError> {
        if guard.device().id() != self.device.id() || output.device_id() != self.device.id() {
            return Err(GpuError::WrongDevice(format!(
                "a guard of {} and an output of {}, expected {}",
                guard.device().id(),
                output.device_id(),
                self.device.id()
            )));
        }
        check_device(guard, source)?;
        let from = texture_desc(source);
        let to = texture_desc(output.texture());
        let (width, height) = output.size();
        let end = (origin.0.checked_add(width), origin.1.checked_add(height));
        let inside = end.0.is_some_and(|right| right <= from.Width)
            && end.1.is_some_and(|bottom| bottom <= from.Height);
        if from.Format != DXGI_FORMAT_R16G16B16A16_FLOAT
            || from.SampleDesc.Count != 1
            || from.BindFlags & bind(D3D11_BIND_SHADER_RESOURCE.0) == 0
            || to.Format != DXGI_FORMAT_B8G8R8A8_UNORM
            || to.BindFlags & bind(D3D11_BIND_RENDER_TARGET.0) == 0
            || !inside
        {
            return Err(GpuError::Invalid(format!(
                "{width}x{height} at {origin:?} of a {}x{} texture of format {} with bind \
                 flags {:#x}, into format {} with bind flags {:#x}",
                from.Width, from.Height, from.Format.0, from.BindFlags, to.Format.0, to.BindFlags
            )));
        }
        let view = shader_view(&self.device, source, from.Format)?;
        let target = render_view(&self.device, output.texture(), to.Format)?;
        // Inside a texture, far below `i32::MAX`.
        let texel = |value: u32| i32::try_from(value).unwrap_or(i32::MAX);
        write_constants(
            guard,
            &self.constants,
            &Constants {
                origin: [texel(origin.0), texel(origin.1)],
                gain: ScrgbToBgra::gain(sdr_white_nits),
                unused: 0.0,
            },
        )?;
        let context = guard.context();
        // SAFETY: the shaders, state, buffer and views belong to the
        // guard's device (checked above); the source and the output have
        // different formats, so they are not one texture; ClearState at
        // the end leaves nothing of ours bound. The guard gives this
        // thread the context.
        unsafe {
            context.ClearState();
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.VSSetShader(&self.vertex, None);
            context.RSSetState(&self.rasterizer);
            context.RSSetViewports(Some(&[viewport(width, height)]));
            context.PSSetShader(&self.pixel, None);
            context.PSSetConstantBuffers(0, Some(&[Some(self.constants.clone())]));
            context.PSSetShaderResources(0, Some(&[Some(view)]));
            context.OMSetRenderTargets(Some(&[Some(target)]), None);
            context.Draw(3, 0);
            context.OMSetRenderTargets(None, None);
            context.ClearState();
        }
        Ok(())
    }
}
