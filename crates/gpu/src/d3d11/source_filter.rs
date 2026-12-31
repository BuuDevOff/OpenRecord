//! Source filters on Direct3D 11 (`TASK.md` 4.7): color correction, chroma
//! key and image mask, each one full-viewport pass from a BGRA8 or RGBA8
//! UNORM source to a texture of the same size and format, and the passes
//! of a blurred background, whose output is smaller (ADR-0446).
//!
//! The caller derives every constant; the safe compositor crate keeps them
//! and the CPU reference that computes the same thing
//! (`crates/compositor/src/filters`). Like the compositor's passes, each
//! pass binds everything it uses after `ClearState` and leaves nothing
//! bound, because the immediate context is shared (ADR-0017).

use std::sync::{Arc, OnceLock};

use windows::core::Interface;
use windows::Win32::Graphics::Direct3D::{
    D3D11_SRV_DIMENSION_TEXTURE2D, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Buffer, ID3D11PixelShader, ID3D11RasterizerState, ID3D11RenderTargetView, ID3D11Resource,
    ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader, D3D11_BIND_CONSTANT_BUFFER,
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BUFFER_DESC,
    D3D11_CPU_ACCESS_WRITE, D3D11_CULL_NONE, D3D11_FILL_SOLID, D3D11_MAPPED_SUBRESOURCE,
    D3D11_MAP_WRITE_DISCARD, D3D11_RASTERIZER_DESC, D3D11_RENDER_TARGET_VIEW_DESC,
    D3D11_RENDER_TARGET_VIEW_DESC_0, D3D11_RTV_DIMENSION_TEXTURE2D,
    D3D11_SHADER_RESOURCE_VIEW_DESC, D3D11_SHADER_RESOURCE_VIEW_DESC_0, D3D11_TEX2D_RTV,
    D3D11_TEX2D_SRV, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DYNAMIC, D3D11_VIEWPORT,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM,
};

use super::context::ContextGuard;
use super::copy::texture_desc;
use super::device::D3d11Device;
use super::effect::{Effect, EffectInputs};
use super::pool::PooledTexture;
use super::shader::{compile_all, Compiled, ShaderSource};
use crate::effect::EffectParams;
use crate::GpuError;

/// Constants of the color correction pass (`filter_color.hlsl`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ColorFilterParams {
    /// Rows of the color matrix; the fourth column is unused.
    pub matrix: [[f32; 4]; 3],
    /// `1 / gamma`.
    pub inverse_gamma: f32,
    /// 1 to apply gamma, 0 when gamma is 1.
    pub apply_gamma: u32,
    /// Contrast factor around 0.5.
    pub contrast: f32,
    /// Brightness offset.
    pub brightness: f32,
}

/// Constants of the chroma key pass (`filter_chroma_key.hlsl`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ChromaKeyParams {
    /// BT.709 luma weights of R, G, B; the fourth is unused.
    pub luma: [f32; 4],
    /// B − Y and R − Y to Cb and Cr.
    pub to_chroma: [f32; 2],
    /// Cb and Cr back to B − Y and R − Y.
    pub from_chroma: [f32; 2],
    /// The key's Cb and Cr.
    pub key_chroma: [f32; 2],
    /// The key's (Cb, Cr) as a unit vector.
    pub spill_direction: [f32; 2],
    /// Distance at or below which pixels are removed.
    pub similarity: f32,
    /// `1 / smoothness`, or 0 for a hard edge.
    pub inverse_smoothness: f32,
    /// Spill reduction, 0 for none.
    pub spill: f32,
    /// `1 / 0.7152`.
    pub inverse_green: f32,
}

/// Constants of the image mask pass (`filter_mask.hlsl`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MaskParams {
    /// BT.709 luma weights of R, G, B; the fourth is unused.
    pub luma: [f32; 4],
    /// 0: the mask's alpha; 1: its luma times its alpha.
    pub channel: u32,
    /// 1 to invert the mask.
    pub invert: u32,
    /// Source width and height.
    pub source_size: [u32; 2],
    /// Mask width and height.
    pub mask_size: [u32; 2],
    /// Padding to 16 bytes.
    pub unused: [u32; 2],
}

/// Constants of the passes of a blurred background
/// (`filter_backdrop.hlsl`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BackdropParams {
    /// Left and top of the part of the source averaged.
    pub origin: [u32; 2],
    /// Its width and height.
    pub part: [u32; 2],
    /// Width and height of the output.
    pub cells: [u32; 2],
    /// 0, 0 to average the source into the output; 1, 0 or 0, 1 to blur
    /// a picture of the output's size along its rows or its columns.
    pub step: [u32; 2],
    /// Blur weights of a pixel and of those one to six pixels away, which
    /// add up to 4096 with both sides; the last is unused.
    pub weights: [u32; 8],
}

/// Bind flags of textures a filter pass can write and later passes read.
#[must_use]
pub fn filter_output_bind_flags() -> u32 {
    bind(D3D11_BIND_RENDER_TARGET.0) | bind(D3D11_BIND_SHADER_RESOURCE.0)
}

const FULLSCREEN_HLSL: &str = include_str!("shaders/fullscreen.hlsl");
const COLOR_HLSL: &str = include_str!("shaders/filter_color.hlsl");
const CHROMA_KEY_HLSL: &str = include_str!("shaders/filter_chroma_key.hlsl");
const MASK_HLSL: &str = include_str!("shaders/filter_mask.hlsl");
const BACKDROP_HLSL: &str = include_str!("shaders/filter_backdrop.hlsl");

const VS_FULLSCREEN: usize = 0;
const PS_COLOR: usize = 1;
const PS_CHROMA_KEY: usize = 2;
const PS_MASK: usize = 3;
const PS_BACKDROP: usize = 4;
const SHADER_COUNT: usize = 5;

const SHADERS: [ShaderSource; SHADER_COUNT] = [
    ShaderSource {
        name: c"fullscreen.hlsl",
        text: FULLSCREEN_HLSL,
        entry: c"main",
        target: c"vs_5_0",
        defines: &[],
    },
    ShaderSource {
        name: c"filter_color.hlsl",
        text: COLOR_HLSL,
        entry: c"main",
        target: c"ps_5_0",
        defines: &[],
    },
    ShaderSource {
        name: c"filter_chroma_key.hlsl",
        text: CHROMA_KEY_HLSL,
        entry: c"main",
        target: c"ps_5_0",
        defines: &[],
    },
    ShaderSource {
        name: c"filter_mask.hlsl",
        text: MASK_HLSL,
        entry: c"main",
        target: c"ps_5_0",
        defines: &[],
    },
    ShaderSource {
        name: c"filter_backdrop.hlsl",
        text: BACKDROP_HLSL,
        entry: c"main",
        target: c"ps_5_0",
        defines: &[],
    },
];

/// Size of the one constant buffer: the largest constants, a multiple of
/// 16 bytes.
const CONSTANTS_SIZE: u32 = 432;

/// Textures a pass reads at most.
const INPUTS: usize = 4;

const _: () = {
    assert!(std::mem::size_of::<ColorFilterParams>() <= CONSTANTS_SIZE as usize);
    assert!(std::mem::size_of::<ChromaKeyParams>() <= CONSTANTS_SIZE as usize);
    assert!(std::mem::size_of::<MaskParams>() <= CONSTANTS_SIZE as usize);
    assert!(std::mem::size_of::<BackdropParams>() <= CONSTANTS_SIZE as usize);
    assert!(std::mem::size_of::<EffectParams>() <= CONSTANTS_SIZE as usize);
};

/// The filter shaders, compiled on first use, once per process.
fn bytecode() -> Result<&'static Compiled<SHADER_COUNT>, GpuError> {
    static BYTECODE: OnceLock<Result<Compiled<SHADER_COUNT>, GpuError>> = OnceLock::new();
    BYTECODE
        .get_or_init(|| {
            let compiled = compile_all(&SHADERS)?;
            tracing::info!(took = ?compiled.took, "source filter shaders compiled");
            Ok(compiled)
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// The source filter passes on one device.
pub struct SourceFilterEngine {
    device: Arc<D3d11Device>,
    vertex: ID3D11VertexShader,
    color: ID3D11PixelShader,
    chroma_key: ID3D11PixelShader,
    mask: ID3D11PixelShader,
    backdrop: ID3D11PixelShader,
    rasterizer: ID3D11RasterizerState,
    constants: ID3D11Buffer,
}

impl std::fmt::Debug for SourceFilterEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SourceFilterEngine")
            .field("device", &self.device.id())
            .finish_non_exhaustive()
    }
}

impl SourceFilterEngine {
    /// The passes on `device`, compiling the shaders if no engine did.
    pub fn new(device: Arc<D3d11Device>) -> Result<Self, GpuError> {
        let compiled = bytecode()?;
        Ok(Self {
            vertex: vertex_shader(&device, &compiled.bytecode[VS_FULLSCREEN])?,
            color: pixel_shader(&device, &compiled.bytecode[PS_COLOR])?,
            chroma_key: pixel_shader(&device, &compiled.bytecode[PS_CHROMA_KEY])?,
            mask: pixel_shader(&device, &compiled.bytecode[PS_MASK])?,
            backdrop: pixel_shader(&device, &compiled.bytecode[PS_BACKDROP])?,
            rasterizer: create_rasterizer(&device)?,
            constants: create_constants(&device)?,
            device,
        })
    }

    /// The device of the passes.
    #[must_use]
    pub fn device(&self) -> &Arc<D3d11Device> {
        &self.device
    }

    /// Color-correct `source` into `output`.
    ///
    /// # Errors
    ///
    /// [`GpuError::WrongDevice`] for a guard or texture of another device;
    /// [`GpuError::Invalid`] unless `source` is a BGRA8 or RGBA8 UNORM
    /// texture shaders can read and `output` a distinct texture of its size
    /// and format with [`filter_output_bind_flags`]; device errors.
    pub fn color_correct(
        &self,
        guard: &ContextGuard<'_>,
        params: &ColorFilterParams,
        source: &PooledTexture,
        output: &PooledTexture,
    ) -> Result<(), GpuError> {
        self.run(
            guard,
            &self.color,
            params,
            &[Some(source)],
            output,
            source.size(),
        )
    }

    /// Key `source` into `output`.
    ///
    /// # Errors
    ///
    /// As [`Self::color_correct`].
    pub fn chroma_key(
        &self,
        guard: &ContextGuard<'_>,
        params: &ChromaKeyParams,
        source: &PooledTexture,
        output: &PooledTexture,
    ) -> Result<(), GpuError> {
        self.run(
            guard,
            &self.chroma_key,
            params,
            &[Some(source)],
            output,
            source.size(),
        )
    }

    /// Mask `source` by `mask` (a BGRA8 or RGBA8 UNORM texture of the sizes
    /// `params` names) into `output`.
    ///
    /// # Errors
    ///
    /// As [`Self::color_correct`], and [`GpuError::Invalid`] when the
    /// sizes in `params` are not those of `source` and `mask`.
    pub fn image_mask(
        &self,
        guard: &ContextGuard<'_>,
        params: &MaskParams,
        source: &PooledTexture,
        mask: &PooledTexture,
        output: &PooledTexture,
    ) -> Result<(), GpuError> {
        let sizes = (
            (params.source_size[0], params.source_size[1]),
            (params.mask_size[0], params.mask_size[1]),
        );
        if sizes != (source.size(), mask.size()) {
            return Err(GpuError::Invalid(format!(
                "mask constants for {sizes:?}, textures of {:?} and {:?}",
                source.size(),
                mask.size()
            )));
        }
        self.run(
            guard,
            &self.mask,
            params,
            &[Some(source), Some(mask)],
            output,
            source.size(),
        )
    }

    /// One pass of a blurred background: `source` averaged into `output`,
    /// or blurred along one axis when `params` has a step.
    ///
    /// # Errors
    ///
    /// As [`Self::color_correct`], but `output` has the size `params`
    /// gives; [`GpuError::Invalid`] when the part it names is not inside
    /// `source`, or a picture to blur is not of that size.
    pub fn backdrop(
        &self,
        guard: &ContextGuard<'_>,
        params: &BackdropParams,
        source: &PooledTexture,
        output: &PooledTexture,
    ) -> Result<(), GpuError> {
        let (width, height) = source.size();
        let read = if params.step == [0, 0] {
            [0, 1].map(|axis| params.origin[axis].saturating_add(params.part[axis]))
        } else {
            params.cells
        };
        if read[0] > width || read[1] > height || params.part.contains(&0) {
            return Err(GpuError::Invalid(format!(
                "background constants {params:?} for a {width}x{height} texture"
            )));
        }
        let size = (params.cells[0], params.cells[1]);
        self.run(guard, &self.backdrop, params, &[Some(source)], output, size)
    }

    /// Ready the bytecode of [`super::compile_effect`] for this device.
    ///
    /// # Errors
    ///
    /// Device errors.
    pub fn effect(&self, bytecode: &[u8]) -> Result<Effect, GpuError> {
        Ok(Effect {
            shader: pixel_shader(&self.device, bytecode)?,
        })
    }

    /// One pass of a plugin's effect without past nor picture: `source`,
    /// and `original` as it was before the first pass, into `output`, whose
    /// size `params` gives.
    ///
    /// # Errors
    ///
    /// As [`Self::color_correct`], but `output` has the size of `params`.
    pub fn run_effect(
        &self,
        guard: &ContextGuard<'_>,
        effect: &Effect,
        params: &EffectParams,
        source: &PooledTexture,
        original: &PooledTexture,
        output: &PooledTexture,
    ) -> Result<(), GpuError> {
        let inputs = EffectInputs {
            picture: source,
            original,
            before: None,
            image: None,
        };
        self.effect_pass(guard, effect, params, inputs, output)?;
        guard.flush();
        Ok(())
    }

    /// One pass of a plugin's effect, queued: flush after the last.
    ///
    /// # Errors
    ///
    /// As [`Self::run_effect`].
    pub fn effect_pass(
        &self,
        guard: &ContextGuard<'_>,
        effect: &Effect,
        params: &EffectParams,
        inputs: EffectInputs<'_>,
        output: &PooledTexture,
    ) -> Result<(), GpuError> {
        let (width, height) = output.size();
        #[allow(clippy::cast_precision_loss)] // A texture has 16384 pixels a side at most.
        let size = [width as f32, height as f32];
        if params.size.map(f32::to_bits) != size.map(f32::to_bits) {
            return Err(GpuError::Invalid(format!(
                "effect constants for {:?}, an output of {size:?}",
                params.size
            )));
        }
        // `or_picture`, `or_original`, `or_before` and `or_image`, in the
        // registers of `EffectShader::hlsl`. Without a texture a register
        // reads zero.
        let inputs = [
            Some(inputs.picture),
            Some(inputs.original),
            inputs.before,
            inputs.image,
        ];
        let written = output.texture().as_raw();
        if inputs
            .iter()
            .flatten()
            .any(|input| input.texture().as_raw() == written)
        {
            return Err(GpuError::Invalid(
                "an effect cannot write a texture it reads".into(),
            ));
        }
        self.draw(
            guard,
            &effect.shader,
            params,
            &inputs,
            output,
            (width, height),
        )
    }

    /// [`Self::draw`], sent to the card at once.
    fn run<T: Copy>(
        &self,
        guard: &ContextGuard<'_>,
        shader: &ID3D11PixelShader,
        constants: &T,
        inputs: &[Option<&PooledTexture>],
        output: &PooledTexture,
        size: (u32, u32),
    ) -> Result<(), GpuError> {
        self.draw(guard, shader, constants, inputs, output, size)?;
        guard.flush();
        Ok(())
    }

    /// Queue one pass from `inputs`, [`INPUTS`] at most, the first of them
    /// given, into `output`.
    fn draw<T: Copy>(
        &self,
        guard: &ContextGuard<'_>,
        shader: &ID3D11PixelShader,
        constants: &T,
        inputs: &[Option<&PooledTexture>],
        output: &PooledTexture,
        (width, height): (u32, u32),
    ) -> Result<(), GpuError> {
        if guard.device().id() != self.device.id() {
            return Err(GpuError::WrongDevice(format!(
                "the context guard of {}, expected {}",
                guard.device().id(),
                self.device.id()
            )));
        }
        let mut views: [Option<ID3D11ShaderResourceView>; INPUTS] = [const { None }; INPUTS];
        for (view, input) in views.iter_mut().zip(inputs) {
            *view = input.map(|input| self.source_view(input)).transpose()?;
        }
        let Some(Some(source)) = inputs.first() else {
            return Err(GpuError::Invalid("a filter reads a source".into()));
        };
        let target = self.output_view(output, source, (width, height))?;
        write_constants(guard, &self.constants, constants)?;
        let context = guard.context();
        // SAFETY: the shaders, state, buffer and views belong to the
        // guard's device (checked above for the textures); the output is
        // not one of the inputs (checked by `output_view` and by
        // `effect_pass`), so no resource is bound for reading and writing
        // at once; ClearState at the end leaves nothing of ours bound. The
        // guard gives this thread the context.
        unsafe {
            context.ClearState();
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.VSSetShader(&self.vertex, None);
            context.RSSetState(&self.rasterizer);
            context.RSSetViewports(Some(&[viewport(width, height)]));
            context.PSSetShader(shader, None);
            context.PSSetConstantBuffers(0, Some(&[Some(self.constants.clone())]));
            context.PSSetShaderResources(0, Some(&views));
            context.OMSetRenderTargets(Some(&[Some(target)]), None);
            context.Draw(3, 0);
            context.ClearState();
        }
        Ok(())
    }

    /// A shader view of a BGRA8 or RGBA8 UNORM input of this device.
    fn source_view(&self, input: &PooledTexture) -> Result<ID3D11ShaderResourceView, GpuError> {
        if input.device_id() != self.device.id() {
            return Err(GpuError::WrongDevice(format!(
                "an input texture of {}, expected {}",
                input.device_id(),
                self.device.id()
            )));
        }
        if let Some(view) = input.views().read.get() {
            return Ok(view.clone());
        }
        let desc = texture_desc(input.texture());
        if !is_rgba8(desc.Format)
            || desc.SampleDesc.Count != 1
            || desc.BindFlags & bind(D3D11_BIND_SHADER_RESOURCE.0) == 0
        {
            return Err(GpuError::Invalid(format!(
                "a filter input must be a single-sampled BGRA8 or RGBA8 UNORM texture that \
                 shaders can read, not format {} with bind flags {:#x}",
                desc.Format.0, desc.BindFlags
            )));
        }
        let view = shader_view(&self.device, input.texture(), desc.Format)?;
        // Another thread may have been first: its view serves as well.
        let _ = input.views().read.set(view.clone());
        Ok(view)
    }

    /// A render-target view of `output`, a texture of this device distinct
    /// from `source`, of its format and of `size`.
    fn output_view(
        &self,
        output: &PooledTexture,
        source: &PooledTexture,
        size: (u32, u32),
    ) -> Result<ID3D11RenderTargetView, GpuError> {
        if output.device_id() != self.device.id() {
            return Err(GpuError::WrongDevice(format!(
                "an output texture of {}, expected {}",
                output.device_id(),
                self.device.id()
            )));
        }
        if output.texture().as_raw() == source.texture().as_raw() {
            return Err(GpuError::Invalid(
                "a filter cannot write the texture it reads".into(),
            ));
        }
        let desc: D3D11_TEXTURE2D_DESC = texture_desc(output.texture());
        if output.size() != size
            || output.format() != source.format()
            || desc.SampleDesc.Count != 1
            || desc.BindFlags & bind(D3D11_BIND_RENDER_TARGET.0) == 0
        {
            return Err(GpuError::Invalid(format!(
                "a filter output must be a single-sampled render target of size \
                 {:?} and format {}, not {:?} of format {} with bind flags {:#x}",
                size,
                source.format().0,
                output.size(),
                output.format().0,
                desc.BindFlags
            )));
        }
        if let Some(view) = output.views().write.get() {
            return Ok(view.clone());
        }
        let view = render_view(&self.device, output.texture(), desc.Format)?;
        let _ = output.views().write.set(view.clone());
        Ok(view)
    }
}

/// Write `value` into `buffer`, a buffer of [`create_constants`] on the
/// guard's device.
pub(super) fn write_constants<T: Copy>(
    guard: &ContextGuard<'_>,
    buffer: &ID3D11Buffer,
    value: &T,
) -> Result<(), GpuError> {
    let size = std::mem::size_of::<T>();
    debug_assert!(size <= CONSTANTS_SIZE as usize);
    let context = guard.context();
    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    // SAFETY: the buffer is a dynamic, CPU-writable buffer of
    // CONSTANTS_SIZE bytes on the guard's device; WRITE_DISCARD maps a
    // fresh region of that size, so copying `size` (at most
    // CONSTANTS_SIZE, checked at compile time for every params type)
    // bytes of the plain-data `T` stays inside it, and Unmap balances
    // the Map.
    unsafe {
        context
            .Map(buffer, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&raw mut mapped))
            .map_err(|e| guard.device().error("Map(constants)", &e))?;
        std::ptr::copy_nonoverlapping(
            std::ptr::from_ref(value).cast::<u8>(),
            mapped.pData.cast::<u8>(),
            size,
        );
        context.Unmap(buffer, 0);
    }
    Ok(())
}

fn is_rgba8(format: DXGI_FORMAT) -> bool {
    matches!(
        format,
        DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_R8G8B8A8_UNORM
    )
}

pub(super) fn bind(flag: i32) -> u32 {
    flag.cast_unsigned()
}

pub(super) fn vertex_shader(
    device: &D3d11Device,
    bytecode: &[u8],
) -> Result<ID3D11VertexShader, GpuError> {
    let mut shader = None;
    // SAFETY: the bytecode is a complete vs_5_0 DXBC container from
    // D3DCompile; the out-parameter points to a local.
    unsafe {
        device
            .device()
            .CreateVertexShader(bytecode, None, Some(&raw mut shader))
    }
    .map_err(|e| device.error("CreateVertexShader", &e))?;
    shader.ok_or_else(|| missing("CreateVertexShader"))
}

pub(super) fn pixel_shader(
    device: &D3d11Device,
    bytecode: &[u8],
) -> Result<ID3D11PixelShader, GpuError> {
    let mut shader = None;
    // SAFETY: the bytecode is a complete ps_5_0 DXBC container from
    // D3DCompile; the out-parameter points to a local.
    unsafe {
        device
            .device()
            .CreatePixelShader(bytecode, None, Some(&raw mut shader))
    }
    .map_err(|e| device.error("CreatePixelShader", &e))?;
    shader.ok_or_else(|| missing("CreatePixelShader"))
}

pub(super) fn create_rasterizer(device: &D3d11Device) -> Result<ID3D11RasterizerState, GpuError> {
    let desc = D3D11_RASTERIZER_DESC {
        FillMode: D3D11_FILL_SOLID,
        CullMode: D3D11_CULL_NONE,
        FrontCounterClockwise: false.into(),
        DepthBias: 0,
        DepthBiasClamp: 0.0,
        SlopeScaledDepthBias: 0.0,
        DepthClipEnable: true.into(),
        ScissorEnable: false.into(),
        MultisampleEnable: false.into(),
        AntialiasedLineEnable: false.into(),
    };
    let mut state = None;
    // SAFETY: `desc` is valid and outlives the call; the out-parameter
    // points to a local.
    unsafe {
        device
            .device()
            .CreateRasterizerState(&raw const desc, Some(&raw mut state))
    }
    .map_err(|e| device.error("CreateRasterizerState", &e))?;
    state.ok_or_else(|| missing("CreateRasterizerState"))
}

pub(super) fn create_constants(device: &D3d11Device) -> Result<ID3D11Buffer, GpuError> {
    let desc = D3D11_BUFFER_DESC {
        ByteWidth: CONSTANTS_SIZE,
        Usage: D3D11_USAGE_DYNAMIC,
        BindFlags: bind(D3D11_BIND_CONSTANT_BUFFER.0),
        CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0.cast_unsigned(),
        MiscFlags: 0,
        StructureByteStride: 0,
    };
    let mut buffer = None;
    // SAFETY: `desc` describes a dynamic constant buffer (size a multiple
    // of 16); no initial data; the out-parameter points to a local.
    unsafe {
        device
            .device()
            .CreateBuffer(&raw const desc, None, Some(&raw mut buffer))
    }
    .map_err(|e| device.error("CreateBuffer", &e))?;
    buffer.ok_or_else(|| missing("CreateBuffer"))
}

pub(super) fn render_view(
    device: &D3d11Device,
    texture: &ID3D11Texture2D,
    format: DXGI_FORMAT,
) -> Result<ID3D11RenderTargetView, GpuError> {
    let desc = D3D11_RENDER_TARGET_VIEW_DESC {
        Format: format,
        ViewDimension: D3D11_RTV_DIMENSION_TEXTURE2D,
        Anonymous: D3D11_RENDER_TARGET_VIEW_DESC_0 {
            Texture2D: D3D11_TEX2D_RTV { MipSlice: 0 },
        },
    };
    let resource: ID3D11Resource = texture
        .cast()
        .map_err(|e| device.error("QueryInterface(ID3D11Resource)", &e))?;
    let mut view = None;
    // SAFETY: `texture` belongs to `device` and has the render-target bind
    // flag (checked by the caller); `desc` names mip 0 in the texture's own
    // format; the out-parameter points to a local.
    unsafe {
        device.device().CreateRenderTargetView(
            &resource,
            Some(&raw const desc),
            Some(&raw mut view),
        )
    }
    .map_err(|e| device.error("CreateRenderTargetView", &e))?;
    view.ok_or_else(|| missing("CreateRenderTargetView"))
}

pub(super) fn shader_view(
    device: &D3d11Device,
    texture: &ID3D11Texture2D,
    format: DXGI_FORMAT,
) -> Result<ID3D11ShaderResourceView, GpuError> {
    let desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
        Format: format,
        ViewDimension: D3D11_SRV_DIMENSION_TEXTURE2D,
        Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture2D: D3D11_TEX2D_SRV {
                MostDetailedMip: 0,
                MipLevels: 1,
            },
        },
    };
    let resource: ID3D11Resource = texture
        .cast()
        .map_err(|e| device.error("QueryInterface(ID3D11Resource)", &e))?;
    let mut view = None;
    // SAFETY: `texture` belongs to `device` and has the shader-resource
    // bind flag (checked by the caller); `desc` names its one mip in its
    // own format; the out-parameter points to a local.
    unsafe {
        device.device().CreateShaderResourceView(
            &resource,
            Some(&raw const desc),
            Some(&raw mut view),
        )
    }
    .map_err(|e| device.error("CreateShaderResourceView", &e))?;
    view.ok_or_else(|| missing("CreateShaderResourceView"))
}

#[allow(clippy::cast_precision_loss)] // texture sides are far below 2^24
pub(super) fn viewport(width: u32, height: u32) -> D3D11_VIEWPORT {
    D3D11_VIEWPORT {
        TopLeftX: 0.0,
        TopLeftY: 0.0,
        Width: width as f32,
        Height: height as f32,
        MinDepth: 0.0,
        MaxDepth: 1.0,
    }
}

fn missing(call: &str) -> GpuError {
    GpuError::Invalid(format!("{call} returned no object"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_filter_shader_compiles() {
        let compiled = bytecode().expect("the filter shaders compile");
        for code in &compiled.bytecode {
            assert_eq!(&code[..4], b"DXBC");
        }
    }

    #[test]
    fn constants_have_the_shader_layouts() {
        assert_eq!(std::mem::size_of::<ColorFilterParams>(), 64);
        assert_eq!(std::mem::size_of::<ChromaKeyParams>(), 64);
        assert_eq!(std::mem::size_of::<MaskParams>(), 48);
    }
}
