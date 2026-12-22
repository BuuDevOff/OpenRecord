//! The compositor's Direct3D 11 passes (ADR-0017): pixel shaders drawing
//! full-viewport triangles, from captured or uploaded BGRA/RGBA textures to
//! an NV12 texture the hardware encoder reads.
//!
//! Two pipelines share the NV12 conversion:
//!
//! - **Fit**: one source scaled to fit the canvas and centered on black,
//!   with the CPU converter's integer area average, into an `R8G8B8A8_UINT`
//!   canvas. Integer arithmetic throughout, so the result is bit-exact with
//!   `CpuConverter` (`crates/compositor`).
//! - **Scene**: layers drawn back to front onto an `R32G32B32A32_FLOAT`
//!   canvas (transform, crop, scale, rotation, opacity, and the Normal,
//!   Additive, Multiply or Screen blend of `blend.rs`), then quantized to 8
//!   bits.
//!
//! The conversion writes the NV12 planes through `R8_UINT` and `R8G8_UINT`
//! render-target views with the CPU converter's integer BT.709/BT.601
//! limited- or full-range arithmetic. The caller supplies the geometry and the
//! coefficients, so the safe compositor crate keeps one source of truth for
//! both and its CPU reference computes the same thing.
//!
//! Every pass binds the whole pipeline state it uses, after
//! `ClearState`, and unbinds its views at the end, because the immediate
//! context is shared (ADR-0017).
//!
//! Drawing layers is [`LayerPipeline`]'s job, shared with the program
//! preview's engine (`preview.rs`, ADR-0030), so both draw a scene the
//! same way.

use std::fmt;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use windows::core::Interface;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::{
    D3D11_SRV_DIMENSION_TEXTURE2D, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Buffer, ID3D11PixelShader, ID3D11RasterizerState, ID3D11RenderTargetView, ID3D11Resource,
    ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader, D3D11_BIND_CONSTANT_BUFFER,
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BUFFER_DESC,
    D3D11_CPU_ACCESS_WRITE, D3D11_CULL_NONE, D3D11_FILL_SOLID, D3D11_FORMAT_SUPPORT,
    D3D11_FORMAT_SUPPORT_BLENDABLE, D3D11_FORMAT_SUPPORT_RENDER_TARGET,
    D3D11_FORMAT_SUPPORT_SHADER_LOAD, D3D11_FORMAT_SUPPORT_TEXTURE2D, D3D11_MAPPED_SUBRESOURCE,
    D3D11_MAP_WRITE_DISCARD, D3D11_RASTERIZER_DESC, D3D11_RENDER_TARGET_VIEW_DESC,
    D3D11_RENDER_TARGET_VIEW_DESC_0, D3D11_RTV_DIMENSION_TEXTURE2D,
    D3D11_SHADER_RESOURCE_VIEW_DESC, D3D11_SHADER_RESOURCE_VIEW_DESC_0, D3D11_TEX2D_RTV,
    D3D11_TEX2D_SRV, D3D11_USAGE_DYNAMIC, D3D11_VIEWPORT,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_FORMAT_R32G32B32A32_FLOAT,
    DXGI_FORMAT_R8G8B8A8_UINT, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R8G8_UINT,
    DXGI_FORMAT_R8_UINT,
};

use super::blend::{BlendStates, LayerBlend};
use super::context::ContextGuard;
use super::copy::texture_desc;
use super::device::D3d11Device;
use super::pool::PooledTexture;
use super::shader::{compile_all, Compiled, ShaderSource};
use super::timing::{GpuTimer, TimerSpan};
use crate::GpuError;

const FULLSCREEN_HLSL: &str = include_str!("shaders/fullscreen.hlsl");
const FIT_SCALE_HLSL: &str = include_str!("shaders/fit_scale.hlsl");
const TO_NV12_HLSL: &str = include_str!("shaders/to_nv12.hlsl");
const LAYER_HLSL: &str = include_str!("shaders/layer.hlsl");
const TO_BGRA_HLSL: &str = include_str!("shaders/to_bgra.hlsl");
const MIX_HLSL: &str = include_str!("shaders/mix.hlsl");

/// Most source texels one canvas pixel may average (1024 × 1024). Scaling
/// down averages every texel under a pixel in one shader thread; past this,
/// a thread could run long enough for Windows to reset the GPU (TDR). Real
/// sources and canvases stay far below it.
pub const MAX_TEXELS_PER_PIXEL: f64 = 1_048_576.0;

/// [`GpuError::Invalid`] when averaging `per_pixel` source texels (per
/// axis) for each canvas pixel exceeds [`MAX_TEXELS_PER_PIXEL`].
fn check_downscale(per_pixel: [f64; 2], what: &str) -> Result<(), GpuError> {
    let taps = (per_pixel[0].ceil() + 1.0) * (per_pixel[1].ceil() + 1.0);
    if taps.is_finite() && taps <= MAX_TEXELS_PER_PIXEL {
        Ok(())
    } else {
        Err(GpuError::Invalid(format!(
            "{what} scales down by {:.0}x{:.0} source texels per pixel, more than one \
             shader thread may average",
            per_pixel[0], per_pixel[1]
        )))
    }
}

/// Index of each shader in [`SHADERS`].
const VS_FULLSCREEN: usize = 0;
const PS_FIT_SCALE: usize = 1;
const PS_LUMA: usize = 2;
const PS_CHROMA: usize = 3;
const PS_SCENE_LUMA: usize = 4;
const PS_SCENE_CHROMA: usize = 5;
const PS_LAYER: usize = 6;
/// The preview's float canvas to BGRA rows (`to_bgra.hlsl`).
pub(super) const PS_TO_BGRA: usize = 7;
/// Two scene canvases mixed by a transition (`mix.hlsl`).
pub(super) const PS_MIX: usize = 8;
const SHADER_COUNT: usize = 9;

const SHADERS: [ShaderSource; SHADER_COUNT] = [
    ShaderSource {
        name: c"fullscreen.hlsl",
        text: FULLSCREEN_HLSL,
        entry: c"main",
        target: c"vs_5_0",
        defines: &[],
    },
    ShaderSource {
        name: c"fit_scale.hlsl",
        text: FIT_SCALE_HLSL,
        entry: c"main",
        target: c"ps_5_0",
        defines: &[],
    },
    ShaderSource {
        name: c"to_nv12.hlsl",
        text: TO_NV12_HLSL,
        entry: c"luma_main",
        target: c"ps_5_0",
        defines: &[],
    },
    ShaderSource {
        name: c"to_nv12.hlsl",
        text: TO_NV12_HLSL,
        entry: c"chroma_main",
        target: c"ps_5_0",
        defines: &[],
    },
    ShaderSource {
        name: c"to_nv12.hlsl",
        text: TO_NV12_HLSL,
        entry: c"luma_main",
        target: c"ps_5_0",
        defines: &[(c"FLOAT_CANVAS", c"1")],
    },
    ShaderSource {
        name: c"to_nv12.hlsl",
        text: TO_NV12_HLSL,
        entry: c"chroma_main",
        target: c"ps_5_0",
        defines: &[(c"FLOAT_CANVAS", c"1")],
    },
    ShaderSource {
        name: c"layer.hlsl",
        text: LAYER_HLSL,
        entry: c"main",
        target: c"ps_5_0",
        defines: &[],
    },
    ShaderSource {
        name: c"to_bgra.hlsl",
        text: TO_BGRA_HLSL,
        entry: c"main",
        target: c"ps_5_0",
        defines: &[],
    },
    ShaderSource {
        name: c"mix.hlsl",
        text: MIX_HLSL,
        entry: c"main",
        target: c"ps_5_0",
        defines: &[],
    },
];

/// The compositor's shaders, compiled on first use, once per process.
pub(super) fn bytecode() -> Result<&'static Compiled<SHADER_COUNT>, GpuError> {
    static BYTECODE: OnceLock<Result<Compiled<SHADER_COUNT>, GpuError>> = OnceLock::new();
    BYTECODE
        .get_or_init(|| {
            let compiled = compile_all(&SHADERS)?;
            tracing::info!(took = ?compiled.took, "compositor shaders compiled");
            Ok(compiled)
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// Compile the compositor's shaders now, if no engine did yet, and report
/// how long compiling took (once per process; later calls return the same
/// duration).
pub fn compile_compositor_shaders() -> Result<Duration, GpuError> {
    bytecode().map(|compiled| compiled.took)
}

/// The f32 nearest to 1 / 255, which the layer shader writes as the bits
/// `0x3B808081` so that both sides use the same constant.
pub const ALPHA_SCALE: f32 = 1.0 / 255.0;

/// Integer R'G'B' to Y'CbCr coefficients scaled by 65536, as the CPU
/// converter uses them: `Y = ((luma · rgb + 32768) >> 16) + luma_offset`,
/// `Cb = ((cb · rgb + 32768) >> 16) + 128`, likewise Cr. Limited range has
/// a luma offset of 16 and scaled coefficients, full range an offset of 0
/// (ADR-0238).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct YuvMatrix {
    /// Luma coefficients for R', G', B'.
    pub luma: [i32; 3],
    /// Cb coefficients.
    pub cb: [i32; 3],
    /// Cr coefficients.
    pub cr: [i32; 3],
    /// Code of black luma: 16 in limited range, 0 in full range.
    pub luma_offset: i32,
}

/// Where the fit pipeline puts the scaled source on the canvas, in pixels.
/// All four values must be even (4:2:0 chroma blocks never straddle an
/// edge), and the rectangle must lie inside the canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FitPlacement {
    /// Left edge.
    pub x: u32,
    /// Top edge.
    pub y: u32,
    /// Width of the scaled image.
    pub width: u32,
    /// Height of the scaled image.
    pub height: u32,
}

/// How a layer samples its source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerFilter {
    /// Area average over each pixel's footprint: for axis-aligned layers
    /// drawn at their source size or smaller, exact at any size. The
    /// footprint is a square turned with the layer.
    Area,
    /// Bilinear interpolation, for rotated layers and upscaling.
    Bilinear,
    /// The texel under the pixel's centre.
    Nearest,
    /// A Catmull-Rom curve through the sixteen texels around the pixel's
    /// centre, kept in the range of a premultiplied colour.
    Bicubic,
}

/// Most lines one layer can be cut along.
pub const MAX_CLIP_LINES: usize = 8;

/// The lines a layer is cut along, on the canvas.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ClipLines {
    /// `[x, y, offset]`: pixels whose center `p` has `x * p.x + y * p.y >=
    /// offset` are kept.
    pub lines: [[f32; 3]; MAX_CLIP_LINES],
    /// How many of them are used.
    pub count: usize,
}

/// One layer's geometry and appearance, as the layer shader reads it.
/// Values are computed by the caller (the compositor crate), which also
/// uses them for its CPU reference.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayerParams {
    /// Canvas position of the layer's center.
    pub center: [f32; 2],
    /// Cosine and sine of the clockwise rotation.
    pub rotation: [f32; 2],
    /// Half the layer size, in canvas pixels.
    pub half_size: [f32; 2],
    /// Layer size, in canvas pixels.
    pub size: [f32; 2],
    /// Source texels per layer pixel, horizontally and vertically;
    /// negative horizontally when the layer is mirrored left to right.
    pub to_source: [f32; 2],
    /// The source texel under the layer's top-left corner: the crop's
    /// top-left corner, or its top-right corner when mirrored.
    pub crop_origin: [f32; 2],
    /// Crop texel bounds: x0, y0, x1, y1 (end exclusive), inside the source.
    pub crop: [i32; 4],
    /// Opacity, 0 to 1.
    pub opacity: f32,
    /// Sampling filter.
    pub filter: LayerFilter,
    /// Canvas pixels the layer may cover: x0, y0, x1, y1 (end exclusive),
    /// inside the canvas. Pixels outside are not evaluated.
    pub bounds: [u32; 4],
    /// How the layer is mixed with the canvas under it (ADR-0103).
    pub blend: LayerBlend,
    /// How far the layer leans right per pixel below its center, before
    /// the rotation.
    pub skew: f32,
    /// The lines the layer is cut along.
    pub clip: ClipLines,
}

/// A layer to draw: its source texture and its parameters.
#[derive(Debug, Clone, Copy)]
pub struct LayerDraw<'a> {
    /// The source, a BGRA8 or RGBA8 UNORM texture of the engine's device
    /// that shaders may read.
    pub source: &'a PooledTexture,
    /// Where and how it is drawn.
    pub params: LayerParams,
}

/// GPU times of finished frames, oldest first. `None` marks a frame the GPU
/// could not time (its clock changed frequency). The two lists may differ
/// in length at a given poll.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GpuPassTimes {
    /// Drawing the canvas: the fit scale pass, or every layer of a scene.
    pub composite: Vec<Option<Duration>>,
    /// Converting the canvas to NV12; for the preview, to BGRA rows and
    /// their copy into the staging ring.
    pub convert: Vec<Option<Duration>>,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FitConstants {
    placement: [u32; 4],
    source: [u32; 4],
}

/// The incoming scene's weight at each pixel of a transition (ADR-0079),
/// computed once per frame on the CPU, as the CPU reference computes it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TransitionMix {
    /// The same weight everywhere: a fade.
    Uniform(f32),
    /// A wipe: with `s` the pixel center's coordinate on `axis` (0 for x,
    /// 1 for y), measured from the far side (`extent − coordinate`) when
    /// `reversed`, the weight is `clamp((front − s) · inverse_band, 0,
    /// 1)`, or for a hard edge (`inverse_band == 0`) 1 where `s < front`
    /// and 0 elsewhere.
    Wipe {
        /// 0 for x, 1 for y.
        axis: u32,
        /// Measured from the far side.
        reversed: bool,
        /// The canvas's size along the axis, in pixels.
        extent: f32,
        /// Where the front is, in pixels.
        front: f32,
        /// One over the soft band's width; 0 for a hard edge.
        inverse_band: f32,
    },
}

/// `cbuffer MixConstants` of mix.hlsl.
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct MixConstants {
    weight: f32,
    wipe: u32,
    axis: u32,
    reversed: u32,
    extent: f32,
    front: f32,
    inverse_band: f32,
    unused: f32,
}

impl From<TransitionMix> for MixConstants {
    fn from(mix: TransitionMix) -> Self {
        match mix {
            TransitionMix::Uniform(weight) => Self {
                weight,
                wipe: 0,
                axis: 0,
                reversed: 0,
                extent: 0.0,
                front: 0.0,
                inverse_band: 0.0,
                unused: 0.0,
            },
            TransitionMix::Wipe {
                axis,
                reversed,
                extent,
                front,
                inverse_band,
            } => Self {
                weight: 0.0,
                wipe: 1,
                axis,
                reversed: u32::from(reversed),
                extent,
                front,
                inverse_band,
                unused: 0.0,
            },
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct YuvConstants {
    luma: [i32; 4],
    cb: [i32; 4],
    cr: [i32; 4],
}

/// `cbuffer LayerConstants` of layer.hlsl, with HLSL packing (no vector
/// straddles a 16-byte register).
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct LayerConstants {
    center: [f32; 2],
    rotation: [f32; 2],
    half_size: [f32; 2],
    size: [f32; 2],
    to_source: [f32; 2],
    crop_origin: [f32; 2],
    crop: [i32; 4],
    opacity: f32,
    filter: u32,
    blend: u32,
    skew: f32,
    /// x and y of the line's normal, its offset, and in the first one how
    /// many lines there are.
    clip: [[f32; 4]; MAX_CLIP_LINES],
}

const _: () = {
    assert!(std::mem::size_of::<FitConstants>() == 32);
    assert!(std::mem::size_of::<YuvConstants>() == 48);
    assert!(std::mem::size_of::<LayerConstants>() == 80 + 16 * MAX_CLIP_LINES);
    assert!(std::mem::size_of::<MixConstants>() == 32);
    assert!(std::mem::offset_of!(LayerConstants, crop) == 48);
    assert!(std::mem::offset_of!(LayerConstants, opacity) == 64);
    assert!(std::mem::offset_of!(LayerConstants, blend) == 72);
};

/// Size of the one constant buffer every pass rewrites.
const CONSTANTS_SIZE: u32 = 256;

/// A texture an engine draws into and then reads.
pub(super) struct Target {
    pub(super) texture: ID3D11Texture2D,
    pub(super) rtv: ID3D11RenderTargetView,
    pub(super) srv: ID3D11ShaderResourceView,
}

/// Timers of the two halves of a frame.
pub(super) struct PassTimers {
    pub(super) composite: GpuTimer,
    pub(super) convert: GpuTimer,
}

/// A layer checked and ready to draw: the view of its source, its
/// constants and its scissor rectangle.
pub(super) struct PreparedLayer {
    view: ID3D11ShaderResourceView,
    constants: LayerConstants,
    scissor: RECT,
    blend: LayerBlend,
}

/// What drawing scene layers needs, shared by [`ComposeEngine`] and the
/// preview engine: the full-viewport vertex shader, the layer shader, the
/// blend state of every mode, the scissoring rasterizer and one constant
/// buffer.
pub(super) struct LayerPipeline {
    pub(super) device: Arc<D3d11Device>,
    vertex: ID3D11VertexShader,
    layer: ID3D11PixelShader,
    blends: BlendStates,
    rasterizer: ID3D11RasterizerState,
    constants: ID3D11Buffer,
}

impl LayerPipeline {
    /// The pipeline on `device`, compiling the shaders if no engine did.
    pub(super) fn new(device: Arc<D3d11Device>) -> Result<Self, GpuError> {
        let compiled = bytecode()?;
        let vertex = {
            let mut shader = None;
            // SAFETY: the bytecode is a complete vs_5_0 DXBC container from
            // D3DCompile; the out-parameter points to a local.
            unsafe {
                device.device().CreateVertexShader(
                    &compiled.bytecode[VS_FULLSCREEN],
                    None,
                    Some(&raw mut shader),
                )
            }
            .map_err(|e| device.error("CreateVertexShader", &e))?;
            shader.ok_or_else(|| missing("CreateVertexShader"))?
        };
        Ok(Self {
            vertex,
            layer: pixel_shader(&device, PS_LAYER)?,
            blends: BlendStates::new(&device)?,
            rasterizer: create_rasterizer(&device)?,
            constants: create_constants(&device)?,
            device,
        })
    }

    /// [`GpuError::WrongDevice`] unless `guard` is the context guard of
    /// the pipeline's device.
    pub(super) fn check_guard(&self, guard: &ContextGuard<'_>) -> Result<(), GpuError> {
        if guard.device().id() == self.device.id() {
            Ok(())
        } else {
            Err(GpuError::WrongDevice(format!(
                "the context guard of {}, expected {}",
                guard.device().id(),
                self.device.id()
            )))
        }
    }

    /// Check `layers` against a `width` × `height` canvas and make what
    /// drawing them needs. Layers that cover no pixel are left out.
    pub(super) fn prepare(
        &self,
        layers: &[LayerDraw<'_>],
        (width, height): (u32, u32),
    ) -> Result<Vec<PreparedLayer>, GpuError> {
        let mut prepared = Vec::with_capacity(layers.len());
        for layer in layers {
            let [x0, y0, x1, y1] = layer.params.bounds;
            if x0 > x1 || y0 > y1 || x1 > width || y1 > height {
                return Err(GpuError::Invalid(format!(
                    "layer bounds {:?} are not inside the {width}x{height} canvas",
                    layer.params.bounds
                )));
            }
            if x0 == x1 || y0 == y1 {
                continue;
            }
            // The other filters read at most sixteen texels at any scale;
            // only the area filter's loop grows with the footprint.
            if matches!(layer.params.filter, LayerFilter::Area) {
                check_downscale(
                    [
                        f64::from(layer.params.to_source[0]).abs(),
                        f64::from(layer.params.to_source[1]).abs(),
                    ],
                    "a layer",
                )?;
            }
            prepared.push(PreparedLayer {
                view: self.source_view(layer.source)?,
                constants: layer_constants(&layer.params),
                scissor: rect(x0, y0, x1, y1),
                blend: layer.params.blend,
            });
        }
        Ok(prepared)
    }

    /// Clear `canvas` (an `R32G32B32A32_FLOAT` target of `width` ×
    /// `height`) to `background` and draw `prepared` back to front. Leaves
    /// the vertex shader, rasterizer and constant buffer bound, and no
    /// render target or blend state.
    pub(super) fn draw(
        &self,
        guard: &ContextGuard<'_>,
        canvas: &ID3D11RenderTargetView,
        (width, height): (u32, u32),
        background: [u8; 3],
        prepared: &[PreparedLayer],
    ) -> Result<(), GpuError> {
        let context = guard.context();
        self.bind_common(guard);
        let clear = [
            f32::from(background[0]),
            f32::from(background[1]),
            f32::from(background[2]),
            1.0,
        ];
        // SAFETY: the canvas view, blend state and shader belong to the
        // guard's device and outlive the call; the guard gives this thread
        // the context.
        unsafe {
            context.OMSetRenderTargets(Some(&[Some(canvas.clone())]), None);
            context.ClearRenderTargetView(canvas, &clear);
            context.RSSetViewports(Some(&[viewport(width, height)]));
            context.PSSetShader(&self.layer, None);
        }
        let mut bound = None;
        for layer in prepared {
            self.write_constants(guard, &layer.constants)?;
            if bound != Some(layer.blend) {
                // SAFETY: as above.
                unsafe { context.OMSetBlendState(self.blends.get(layer.blend), None, u32::MAX) };
                bound = Some(layer.blend);
            }
            // SAFETY: as above; the source view is never a target.
            unsafe {
                context.RSSetScissorRects(Some(&[layer.scissor]));
                context.PSSetShaderResources(0, Some(&[Some(layer.view.clone())]));
                context.Draw(3, 0);
            }
        }
        // SAFETY: as above.
        unsafe {
            context.OMSetBlendState(None, None, u32::MAX);
            context.OMSetRenderTargets(None, None);
        }
        Ok(())
    }

    /// Reset the context and bind what every pass shares.
    pub(super) fn bind_common(&self, guard: &ContextGuard<'_>) {
        let context = guard.context();
        // SAFETY: ClearState only resets bindings; the shaders, states and
        // buffer belong to the guard's device; the guard gives this thread
        // the context.
        unsafe {
            context.ClearState();
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.VSSetShader(&self.vertex, None);
            context.RSSetState(&self.rasterizer);
            context.PSSetConstantBuffers(0, Some(&[Some(self.constants.clone())]));
        }
    }

    /// Leave nothing of ours bound to the shared context: no view, and no
    /// shader, state or buffer that would keep an engine's objects alive
    /// after it is dropped.
    pub(super) fn unbind(guard: &ContextGuard<'_>) {
        // SAFETY: ClearState only resets bindings; the guard gives this
        // thread the context.
        unsafe { guard.context().ClearState() };
    }

    /// Replace the content of the constant buffer with `value`.
    pub(super) fn write_constants<T: Copy>(
        &self,
        guard: &ContextGuard<'_>,
        value: &T,
    ) -> Result<(), GpuError> {
        let size = std::mem::size_of::<T>();
        debug_assert!(size <= CONSTANTS_SIZE as usize);
        let context = guard.context();
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: the buffer is a dynamic, CPU-writable buffer of
        // CONSTANTS_SIZE bytes on the guard's device; WRITE_DISCARD maps a
        // fresh region of that size, so copying `size` (at most
        // CONSTANTS_SIZE) bytes of the plain-data `T` stays inside it, and
        // Unmap balances the Map.
        unsafe {
            context
                .Map(
                    &self.constants,
                    0,
                    D3D11_MAP_WRITE_DISCARD,
                    0,
                    Some(&raw mut mapped),
                )
                .map_err(|e| self.device.error("Map(constants)", &e))?;
            std::ptr::copy_nonoverlapping(
                std::ptr::from_ref(value).cast::<u8>(),
                mapped.pData.cast::<u8>(),
                size,
            );
            context.Unmap(&self.constants, 0);
        }
        Ok(())
    }

    /// A shader view of a BGRA8 or RGBA8 UNORM source of this device.
    pub(super) fn source_view(
        &self,
        source: &PooledTexture,
    ) -> Result<ID3D11ShaderResourceView, GpuError> {
        if source.device_id() != self.device.id() {
            return Err(GpuError::WrongDevice(format!(
                "a source texture of {}, expected {}",
                source.device_id(),
                self.device.id()
            )));
        }
        let desc = texture_desc(source.texture());
        if !matches!(
            desc.Format,
            DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_R8G8B8A8_UNORM
        ) || desc.SampleDesc.Count != 1
            || desc.BindFlags & bind(D3D11_BIND_SHADER_RESOURCE.0) == 0
        {
            return Err(GpuError::Invalid(format!(
                "a source must be a single-sampled BGRA8 or RGBA8 UNORM texture that shaders can \
                 read, not format {} with bind flags {:#x}",
                desc.Format.0, desc.BindFlags
            )));
        }
        shader_view(&self.device, source.texture(), desc.Format)
    }
}

/// A pixel shader of [`SHADERS`] on `device`.
pub(super) fn pixel_shader(
    device: &D3d11Device,
    index: usize,
) -> Result<ID3D11PixelShader, GpuError> {
    let compiled = bytecode()?;
    let mut shader = None;
    // SAFETY: the bytecode is a complete ps_5_0 DXBC container from
    // D3DCompile; the out-parameter points to a local.
    unsafe {
        device
            .device()
            .CreatePixelShader(&compiled.bytecode[index], None, Some(&raw mut shader))
    }
    .map_err(|e| device.error("CreatePixelShader", &e))?;
    shader.ok_or_else(|| missing("CreatePixelShader"))
}

/// The compositor's Direct3D 11 passes on one device, for one canvas size.
pub struct ComposeEngine {
    pipeline: LayerPipeline,
    width: u32,
    height: u32,
    yuv: YuvConstants,
    fit_scale: ID3D11PixelShader,
    luma: ID3D11PixelShader,
    chroma: ID3D11PixelShader,
    scene_luma: ID3D11PixelShader,
    scene_chroma: ID3D11PixelShader,
    mix: ID3D11PixelShader,
    fit_canvas: Target,
    scene_canvas: Option<Target>,
    /// The incoming scene of a transition, and the two mixed.
    transition_canvases: Option<[Target; 2]>,
    timers: Option<PassTimers>,
}

impl fmt::Debug for ComposeEngine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ComposeEngine")
            .field("device", &self.pipeline.device.id())
            .field("size", &(self.width, self.height))
            .field("scene_canvas", &self.scene_canvas.is_some())
            .field("timing", &self.timers.is_some())
            .finish_non_exhaustive()
    }
}

impl ComposeEngine {
    /// An engine drawing `width` × `height` NV12 canvases (both even) with
    /// `matrix` on `device`.
    ///
    /// Fails with [`GpuError::Invalid`] when the device cannot render NV12
    /// or the canvas formats, or when the shaders do not compile.
    pub fn new(
        device: Arc<D3d11Device>,
        width: u32,
        height: u32,
        matrix: YuvMatrix,
    ) -> Result<Self, GpuError> {
        if width < 2 || height < 2 || !width.is_multiple_of(2) || !height.is_multiple_of(2) {
            return Err(GpuError::Invalid(format!(
                "an NV12 canvas needs an even width and height of at least 2, not {width}x{height}"
            )));
        }
        check_support(&device)?;
        let fit_scale = pixel_shader(&device, PS_FIT_SCALE)?;
        let luma = pixel_shader(&device, PS_LUMA)?;
        let chroma = pixel_shader(&device, PS_CHROMA)?;
        let scene_luma = pixel_shader(&device, PS_SCENE_LUMA)?;
        let scene_chroma = pixel_shader(&device, PS_SCENE_CHROMA)?;
        let mix = pixel_shader(&device, PS_MIX)?;
        let fit_canvas = create_target(&device, width, height, DXGI_FORMAT_R8G8B8A8_UINT)?;
        // Fail now, not on the first frame, when NV12 planes cannot be
        // render targets through integer views.
        let probe = device.create_texture(2, 2, DXGI_FORMAT_NV12, nv12_bind_flags(), 0)?;
        plane_views(&device, &probe)?;
        let widen = |c: [i32; 3]| [c[0], c[1], c[2], 0];
        Ok(Self {
            yuv: YuvConstants {
                // The shader reads the luma offset from the unused fourth
                // lane.
                luma: [
                    matrix.luma[0],
                    matrix.luma[1],
                    matrix.luma[2],
                    matrix.luma_offset,
                ],
                cb: widen(matrix.cb),
                cr: widen(matrix.cr),
            },
            pipeline: LayerPipeline::new(device)?,
            width,
            height,
            fit_scale,
            luma,
            chroma,
            scene_luma,
            scene_chroma,
            mix,
            fit_canvas,
            scene_canvas: None,
            transition_canvases: None,
            timers: None,
        })
    }

    /// The device the engine draws with.
    #[must_use]
    pub fn device(&self) -> &Arc<D3d11Device> {
        &self.pipeline.device
    }

    /// `(width, height)` of the canvas.
    #[must_use]
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Time the composite and convert halves of every following frame with
    /// timestamp queries; `depth` frames may be in flight before frames go
    /// untimed.
    pub fn enable_timing(&mut self, depth: usize) -> Result<(), GpuError> {
        self.timers = Some(PassTimers {
            composite: GpuTimer::new(&self.pipeline.device, depth)?,
            convert: GpuTimer::new(&self.pipeline.device, depth)?,
        });
        Ok(())
    }

    /// Times of frames whose GPU work finished, without waiting.
    pub fn poll_timing(&mut self, guard: &ContextGuard<'_>) -> Result<GpuPassTimes, GpuError> {
        self.pipeline.check_guard(guard)?;
        let Some(timers) = &mut self.timers else {
            return Ok(GpuPassTimes::default());
        };
        Ok(GpuPassTimes {
            composite: timers.composite.poll(guard)?,
            convert: timers.convert.poll(guard)?,
        })
    }

    /// Times of every frame submitted so far, waiting for the GPU. Blocks
    /// while holding `guard`: for measurements only.
    pub fn wait_timing(&mut self, guard: &ContextGuard<'_>) -> Result<GpuPassTimes, GpuError> {
        self.pipeline.check_guard(guard)?;
        let Some(timers) = &mut self.timers else {
            return Ok(GpuPassTimes::default());
        };
        Ok(GpuPassTimes {
            composite: timers.composite.wait_all(guard)?,
            convert: timers.convert.wait_all(guard)?,
        })
    }

    /// Fit pipeline: scale `source` into `placement` on a black canvas and
    /// convert it into `output`, an NV12 texture of the canvas size made
    /// with [`nv12_bind_flags`]. The commands are flushed to the GPU before
    /// returning.
    pub fn fit(
        &mut self,
        guard: &ContextGuard<'_>,
        source: &PooledTexture,
        placement: FitPlacement,
        output: &PooledTexture,
    ) -> Result<(), GpuError> {
        self.pipeline.check_guard(guard)?;
        let (width, height) = (self.width, self.height);
        if [placement.x, placement.y, placement.width, placement.height]
            .iter()
            .any(|value| !value.is_multiple_of(2))
            || placement.width == 0
            || placement.height == 0
            || placement
                .x
                .checked_add(placement.width)
                .is_none_or(|right| right > width)
            || placement
                .y
                .checked_add(placement.height)
                .is_none_or(|bottom| bottom > height)
        {
            return Err(GpuError::Invalid(format!(
                "placement {placement:?} is not an even rectangle inside the {width}x{height} canvas"
            )));
        }
        let (source_width, source_height) = source.size();
        check_downscale(
            [
                f64::from(source_width) / f64::from(placement.width),
                f64::from(source_height) / f64::from(placement.height),
            ],
            "the fit",
        )?;
        let source_view = self.pipeline.source_view(source)?;
        let (luma_view, chroma_view) = self.output_views(output)?;
        let constants = FitConstants {
            placement: [placement.x, placement.y, placement.width, placement.height],
            source: [source_width, source_height, 0, 0],
        };

        let context = guard.context();
        let mut timers = self.timers.take();
        let mut open = None;
        let result = (|| {
            open = begin(&mut timers, guard, Pass::Composite)?;
            self.pipeline.bind_common(guard);
            self.pipeline.write_constants(guard, &constants)?;
            // SAFETY: every view and shader was created on the guard's
            // device and outlives the call; the source view is not bound as
            // a target; the guard gives this thread the context.
            unsafe {
                context.OMSetRenderTargets(Some(&[Some(self.fit_canvas.rtv.clone())]), None);
                context.RSSetViewports(Some(&[viewport(width, height)]));
                context.RSSetScissorRects(Some(&[rect(0, 0, width, height)]));
                context.PSSetShader(&self.fit_scale, None);
                context.PSSetShaderResources(0, Some(&[Some(source_view.clone())]));
                context.Draw(3, 0);
                // The canvas is read next: it must not stay a target.
                context.OMSetRenderTargets(None, None);
            }
            end(&mut timers, guard, open.take())?;
            open = begin(&mut timers, guard, Pass::Convert)?;
            self.convert(
                guard,
                &self.fit_canvas.srv,
                [&self.luma, &self.chroma],
                &luma_view,
                &chroma_view,
            )?;
            end(&mut timers, guard, open.take())?;
            Ok(())
        })();
        abandon(&mut timers, guard, open);
        self.timers = timers;
        LayerPipeline::unbind(guard);
        result?;
        guard.flush();
        Ok(())
    }

    /// Scene pipeline: clear the canvas to `background` (R'G'B'), draw
    /// `layers` back to front, and convert the canvas into `output` (as in
    /// [`fit`](Self::fit)). The commands are flushed to the GPU before
    /// returning.
    pub fn compose(
        &mut self,
        guard: &ContextGuard<'_>,
        background: [u8; 3],
        layers: &[LayerDraw<'_>],
        output: &PooledTexture,
    ) -> Result<(), GpuError> {
        self.pipeline.check_guard(guard)?;
        let (width, height) = (self.width, self.height);
        let prepared = self.pipeline.prepare(layers, (width, height))?;
        let (luma_view, chroma_view) = self.output_views(output)?;
        if self.scene_canvas.is_none() {
            self.scene_canvas = Some(create_target(
                &self.pipeline.device,
                width,
                height,
                DXGI_FORMAT_R32G32B32A32_FLOAT,
            )?);
        }

        let mut timers = self.timers.take();
        let mut open = None;
        let result = (|| {
            let Some(canvas) = &self.scene_canvas else {
                unreachable!("created above");
            };
            open = begin(&mut timers, guard, Pass::Composite)?;
            self.pipeline
                .draw(guard, &canvas.rtv, (width, height), background, &prepared)?;
            end(&mut timers, guard, open.take())?;
            open = begin(&mut timers, guard, Pass::Convert)?;
            self.convert(
                guard,
                &canvas.srv,
                [&self.scene_luma, &self.scene_chroma],
                &luma_view,
                &chroma_view,
            )?;
            end(&mut timers, guard, open.take())?;
            Ok(())
        })();
        abandon(&mut timers, guard, open);
        self.timers = timers;
        LayerPipeline::unbind(guard);
        result?;
        guard.flush();
        Ok(())
    }

    /// Draw `from` and `to`, each a background and its layers, mix them
    /// with `mix` and convert the result into `output`, an NV12 texture
    /// of this engine's device and size (ADR-0079).
    ///
    /// # Errors
    ///
    /// As [`Self::compose`].
    pub fn compose_transition(
        &mut self,
        guard: &ContextGuard<'_>,
        from: ([u8; 3], &[LayerDraw<'_>]),
        to: ([u8; 3], &[LayerDraw<'_>]),
        mix: TransitionMix,
        output: &PooledTexture,
    ) -> Result<(), GpuError> {
        self.pipeline.check_guard(guard)?;
        let (width, height) = (self.width, self.height);
        let outgoing = self.pipeline.prepare(from.1, (width, height))?;
        let incoming = self.pipeline.prepare(to.1, (width, height))?;
        let (luma_view, chroma_view) = self.output_views(output)?;
        let float_target = |device: &D3d11Device| {
            create_target(device, width, height, DXGI_FORMAT_R32G32B32A32_FLOAT)
        };
        if self.scene_canvas.is_none() {
            self.scene_canvas = Some(float_target(&self.pipeline.device)?);
        }
        if self.transition_canvases.is_none() {
            self.transition_canvases = Some([
                float_target(&self.pipeline.device)?,
                float_target(&self.pipeline.device)?,
            ]);
        }
        let constants = MixConstants::from(mix);
        let mut timers = self.timers.take();
        let mut open = None;
        let result = (|| {
            let (Some(first), Some([second, mixed])) =
                (&self.scene_canvas, &self.transition_canvases)
            else {
                unreachable!("created above");
            };
            open = begin(&mut timers, guard, Pass::Composite)?;
            self.pipeline
                .draw(guard, &first.rtv, (width, height), from.0, &outgoing)?;
            self.pipeline
                .draw(guard, &second.rtv, (width, height), to.0, &incoming)?;
            self.pipeline.write_constants(guard, &constants)?;
            let context = guard.context();
            // SAFETY: neither scene canvas is bound as a target any more
            // (`draw` unbinds it); the mixed canvas, the views and the
            // shader belong to the guard's device; the guard gives this
            // thread the context.
            unsafe {
                context.OMSetBlendState(None, None, u32::MAX);
                context.OMSetRenderTargets(Some(&[Some(mixed.rtv.clone())]), None);
                context.RSSetViewports(Some(&[viewport(width, height)]));
                context.RSSetScissorRects(Some(&[rect(0, 0, width, height)]));
                context.PSSetShaderResources(
                    0,
                    Some(&[Some(first.srv.clone()), Some(second.srv.clone())]),
                );
                context.PSSetShader(&self.mix, None);
                context.Draw(3, 0);
                context.OMSetRenderTargets(None, None);
                context.PSSetShaderResources(0, Some(&[None, None]));
            }
            end(&mut timers, guard, open.take())?;
            open = begin(&mut timers, guard, Pass::Convert)?;
            self.convert(
                guard,
                &mixed.srv,
                [&self.scene_luma, &self.scene_chroma],
                &luma_view,
                &chroma_view,
            )?;
            end(&mut timers, guard, open.take())?;
            Ok(())
        })();
        abandon(&mut timers, guard, open);
        self.timers = timers;
        LayerPipeline::unbind(guard);
        result?;
        guard.flush();
        Ok(())
    }

    /// The NV12 passes: luma at canvas size, chroma at half size.
    fn convert(
        &self,
        guard: &ContextGuard<'_>,
        canvas: &ID3D11ShaderResourceView,
        [luma, chroma]: [&ID3D11PixelShader; 2],
        luma_view: &ID3D11RenderTargetView,
        chroma_view: &ID3D11RenderTargetView,
    ) -> Result<(), GpuError> {
        let (width, height) = (self.width, self.height);
        self.pipeline.write_constants(guard, &self.yuv)?;
        let context = guard.context();
        // SAFETY: the canvas view is no longer bound as a target (the
        // callers unbind it); the NV12 views and shaders belong to the
        // guard's device; the guard gives this thread the context.
        unsafe {
            context.OMSetBlendState(None, None, u32::MAX);
            context.PSSetShaderResources(0, Some(&[Some(canvas.clone())]));
            context.OMSetRenderTargets(Some(&[Some(luma_view.clone())]), None);
            context.RSSetViewports(Some(&[viewport(width, height)]));
            context.RSSetScissorRects(Some(&[rect(0, 0, width, height)]));
            context.PSSetShader(luma, None);
            context.Draw(3, 0);
            context.OMSetRenderTargets(Some(&[Some(chroma_view.clone())]), None);
            context.RSSetViewports(Some(&[viewport(width / 2, height / 2)]));
            context.RSSetScissorRects(Some(&[rect(0, 0, width / 2, height / 2)]));
            context.PSSetShader(chroma, None);
            context.Draw(3, 0);
        }
        Ok(())
    }

    /// The luma and chroma render-target views of an NV12 output of this
    /// device and of the canvas size.
    fn output_views(
        &self,
        output: &PooledTexture,
    ) -> Result<(ID3D11RenderTargetView, ID3D11RenderTargetView), GpuError> {
        if output.device_id() != self.pipeline.device.id() {
            return Err(GpuError::WrongDevice(format!(
                "an output texture of {}, expected {}",
                output.device_id(),
                self.pipeline.device.id()
            )));
        }
        let desc = texture_desc(output.texture());
        if desc.Format != DXGI_FORMAT_NV12
            || (desc.Width, desc.Height) != (self.width, self.height)
            || desc.BindFlags & bind(D3D11_BIND_RENDER_TARGET.0) == 0
        {
            return Err(GpuError::Invalid(format!(
                "the output must be a {}x{} NV12 render target, not {}x{} format {} with bind \
                 flags {:#x}",
                self.width, self.height, desc.Width, desc.Height, desc.Format.0, desc.BindFlags
            )));
        }
        plane_views(&self.pipeline.device, output.texture())
    }
}

#[derive(Clone, Copy)]
pub(super) enum Pass {
    Composite,
    Convert,
}

/// A pass being timed.
pub(super) type OpenSpan = (Pass, TimerSpan);

fn timer(timers: &mut PassTimers, pass: Pass) -> &mut GpuTimer {
    match pass {
        Pass::Composite => &mut timers.composite,
        Pass::Convert => &mut timers.convert,
    }
}

/// Start timing `pass`, when timing is on and a slot is free.
pub(super) fn begin(
    timers: &mut Option<PassTimers>,
    guard: &ContextGuard<'_>,
    pass: Pass,
) -> Result<Option<OpenSpan>, GpuError> {
    let Some(timers) = timers.as_mut() else {
        return Ok(None);
    };
    Ok(timer(timers, pass).begin(guard)?.map(|span| (pass, span)))
}

/// Stop timing a pass that ran.
pub(super) fn end(
    timers: &mut Option<PassTimers>,
    guard: &ContextGuard<'_>,
    open: Option<OpenSpan>,
) -> Result<(), GpuError> {
    let (Some(timers), Some((pass, span))) = (timers.as_mut(), open) else {
        return Ok(());
    };
    timer(timers, pass).end(guard, span)
}

/// Close the span of a pass that failed, so its slot is not lost. The
/// guard was checked when the span began, so closing cannot fail.
pub(super) fn abandon(
    timers: &mut Option<PassTimers>,
    guard: &ContextGuard<'_>,
    open: Option<OpenSpan>,
) {
    if let (Some(timers), Some((pass, span))) = (timers.as_mut(), open) {
        let _ = timer(timers, pass).abandon(guard, span);
    }
}

/// Bind flags of NV12 textures the engine renders into and the encoder
/// reads: render target and shader resource.
#[must_use]
pub fn nv12_bind_flags() -> u32 {
    bind(D3D11_BIND_RENDER_TARGET.0) | bind(D3D11_BIND_SHADER_RESOURCE.0)
}

fn bind(flag: i32) -> u32 {
    flag.cast_unsigned()
}

fn layer_constants(params: &LayerParams) -> LayerConstants {
    let mut clip = params.clip.lines.map(|[x, y, offset]| [x, y, offset, 0.0]);
    #[allow(clippy::cast_precision_loss)] // at most MAX_CLIP_LINES
    {
        clip[0][3] = params.clip.count.min(MAX_CLIP_LINES) as f32;
    }
    LayerConstants {
        center: params.center,
        rotation: params.rotation,
        half_size: params.half_size,
        size: params.size,
        to_source: params.to_source,
        crop_origin: params.crop_origin,
        crop: params.crop,
        opacity: params.opacity,
        filter: match params.filter {
            LayerFilter::Area => 0,
            LayerFilter::Bilinear => 1,
            LayerFilter::Nearest => 2,
            LayerFilter::Bicubic => 3,
        },
        blend: params.blend.shader_value(),
        skew: params.skew,
        clip,
    }
}

/// A format an engine needs, its name for errors, and what it needs it for.
pub(super) type FormatNeed<'a> = (DXGI_FORMAT, &'a str, &'a [D3D11_FORMAT_SUPPORT]);

/// Fail unless the device renders every format the NV12 engine uses.
fn check_support(device: &D3d11Device) -> Result<(), GpuError> {
    let required: [FormatNeed<'_>; 3] = [
        (
            DXGI_FORMAT_NV12,
            "NV12",
            &[
                D3D11_FORMAT_SUPPORT_TEXTURE2D,
                D3D11_FORMAT_SUPPORT_RENDER_TARGET,
            ],
        ),
        (
            DXGI_FORMAT_R8G8B8A8_UINT,
            "R8G8B8A8_UINT",
            &[
                D3D11_FORMAT_SUPPORT_RENDER_TARGET,
                D3D11_FORMAT_SUPPORT_SHADER_LOAD,
            ],
        ),
        (
            DXGI_FORMAT_R32G32B32A32_FLOAT,
            "R32G32B32A32_FLOAT",
            &[
                D3D11_FORMAT_SUPPORT_RENDER_TARGET,
                D3D11_FORMAT_SUPPORT_BLENDABLE,
                D3D11_FORMAT_SUPPORT_SHADER_LOAD,
            ],
        ),
    ];
    check_formats(device, &required)
}

/// Fail unless `device` supports every format of `required` as needed.
pub(super) fn check_formats(
    device: &D3d11Device,
    required: &[FormatNeed<'_>],
) -> Result<(), GpuError> {
    for &(format, name, needs) in required {
        // SAFETY: CheckFormatSupport only reads the format; the device is
        // free-threaded.
        let support = unsafe { device.device().CheckFormatSupport(format) }.unwrap_or(0);
        for need in needs {
            if support & need.0.cast_unsigned() == 0 {
                return Err(GpuError::Invalid(format!(
                    "{} cannot use {name} as the compositor needs (format support {support:#x}, \
                     missing {:#x})",
                    device.adapter().description,
                    need.0
                )));
            }
        }
    }
    Ok(())
}

fn create_rasterizer(device: &D3d11Device) -> Result<ID3D11RasterizerState, GpuError> {
    let desc = D3D11_RASTERIZER_DESC {
        FillMode: D3D11_FILL_SOLID,
        CullMode: D3D11_CULL_NONE,
        FrontCounterClockwise: false.into(),
        DepthBias: 0,
        DepthBiasClamp: 0.0,
        SlopeScaledDepthBias: 0.0,
        DepthClipEnable: true.into(),
        ScissorEnable: true.into(),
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

fn create_constants(device: &D3d11Device) -> Result<ID3D11Buffer, GpuError> {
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

pub(super) fn create_target(
    device: &D3d11Device,
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
) -> Result<Target, GpuError> {
    let texture = device.create_texture(
        width,
        height,
        format,
        bind(D3D11_BIND_RENDER_TARGET.0) | bind(D3D11_BIND_SHADER_RESOURCE.0),
        0,
    )?;
    let rtv = render_view(device, &texture, format)?;
    let srv = shader_view(device, &texture, format)?;
    Ok(Target { texture, rtv, srv })
}

fn render_view(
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
    // flag; `desc` names mip 0 in a format compatible with the texture (for
    // NV12, R8_UINT selects the luma plane and R8G8_UINT the chroma plane);
    // the out-parameter points to a local.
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

fn shader_view(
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
    // bind flag (checked by the callers); `desc` names its one mip in its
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

/// Luma (`R8_UINT`) and chroma (`R8G8_UINT`) render-target views of an
/// NV12 texture.
fn plane_views(
    device: &D3d11Device,
    texture: &ID3D11Texture2D,
) -> Result<(ID3D11RenderTargetView, ID3D11RenderTargetView), GpuError> {
    Ok((
        render_view(device, texture, DXGI_FORMAT_R8_UINT)?,
        render_view(device, texture, DXGI_FORMAT_R8G8_UINT)?,
    ))
}

#[allow(clippy::cast_precision_loss)] // canvas sizes are far below 2^24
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

pub(super) fn rect(x0: u32, y0: u32, x1: u32, y1: u32) -> RECT {
    let signed = |value: u32| i32::try_from(value).unwrap_or(i32::MAX);
    RECT {
        left: signed(x0),
        top: signed(y0),
        right: signed(x1),
        bottom: signed(y1),
    }
}

fn missing(call: &str) -> GpuError {
    GpuError::Invalid(format!("{call} returned no object"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extreme_downscales_are_refused_before_drawing() {
        // A 16384-texel source on 64 pixels, the largest texture on a small
        // canvas, stays allowed.
        assert!(check_downscale([256.0, 256.0], "the fit").is_ok());
        assert!(check_downscale([16384.0 / 18.0, 1.0], "a layer").is_ok());
        // A whole 16384x16384 texture on 8x8 pixels is not.
        let error = check_downscale([2048.0, 2048.0], "the fit").unwrap_err();
        assert!(matches!(error, GpuError::Invalid(_)), "{error:?}");
        assert!(check_downscale([f64::NAN, 1.0], "a layer").is_err());
        assert!(check_downscale([f64::INFINITY, 1.0], "a layer").is_err());
    }

    #[test]
    fn the_alpha_scale_matches_the_bits_the_shader_uses() {
        assert_eq!(ALPHA_SCALE.to_bits(), 0x3B80_8081);
        assert!(LAYER_HLSL.contains("asfloat(0x3B808081)"));
    }

    #[test]
    fn every_compositor_shader_compiles() {
        let took = compile_compositor_shaders().expect("shaders compile");
        println!("compositor shaders compiled in {took:?}");
    }
}
