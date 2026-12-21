//! P010 to and from 8-bit BGRA or RGBA on Direct3D 11, with SDR, PQ or
//! HLG on the P010 side (ADR-0105).
//!
//! The caller resolves every constant ([`P010Params`]); the safe
//! compositor crate derives them from the same `HdrConversion` its CPU
//! reference computes with (`crates/compositor/src/hdr`), so both sides
//! run the same steps, the GPU in `f32`.
//!
//! - [`P010Engine::decode`]: a P010 texture (read through `R16_UINT` and
//!   `R16G16_UINT` views) to a BGRA8 or RGBA8 UNORM texture.
//! - [`P010Engine::encode`]: a BGRA8 or RGBA8 UNORM texture to a P010
//!   texture, its planes written through `R16_UINT` and `R16G16_UINT`
//!   render-target views, chroma from the average of each 2×2 block.
//!
//! Like the compositor's passes, each pass binds everything it uses after
//! `ClearState` and leaves nothing bound, because the immediate context
//! is shared (ADR-0017).

use std::sync::{Arc, OnceLock};

use windows::core::Interface;
use windows::Win32::Graphics::Direct3D::{
    D3D11_SRV_DIMENSION_TEXTURE2D, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Buffer, ID3D11PixelShader, ID3D11RasterizerState, ID3D11RenderTargetView, ID3D11Resource,
    ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader, D3D11_BIND_CONSTANT_BUFFER,
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BUFFER_DESC, D3D11_CPU_ACCESS_READ,
    D3D11_CPU_ACCESS_WRITE, D3D11_CULL_NONE, D3D11_FILL_SOLID, D3D11_FORMAT_SUPPORT,
    D3D11_FORMAT_SUPPORT_RENDER_TARGET, D3D11_FORMAT_SUPPORT_SHADER_LOAD,
    D3D11_FORMAT_SUPPORT_TEXTURE2D, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ,
    D3D11_MAP_WRITE_DISCARD, D3D11_RASTERIZER_DESC, D3D11_RENDER_TARGET_VIEW_DESC,
    D3D11_RENDER_TARGET_VIEW_DESC_0, D3D11_RTV_DIMENSION_TEXTURE2D,
    D3D11_SHADER_RESOURCE_VIEW_DESC, D3D11_SHADER_RESOURCE_VIEW_DESC_0, D3D11_SUBRESOURCE_DATA,
    D3D11_TEX2D_RTV, D3D11_TEX2D_SRV, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
    D3D11_USAGE_DYNAMIC, D3D11_USAGE_STAGING, D3D11_VIEWPORT,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_P010, DXGI_FORMAT_R16G16_UINT,
    DXGI_FORMAT_R16_UINT, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC,
};

use super::context::ContextGuard;
use super::copy::{check_owner as check_device, texture_desc};
use super::device::D3d11Device;
use super::shader::{compile_all, Compiled, ShaderSource};
use crate::GpuError;

const FULLSCREEN_HLSL: &str = include_str!("shaders/fullscreen.hlsl");
const P010_HLSL: &str = include_str!("shaders/p010.hlsl");

const VS_FULLSCREEN: usize = 0;
const PS_DECODE: usize = 1;
const PS_ENCODE_LUMA: usize = 2;
const PS_ENCODE_CHROMA: usize = 3;
const SHADER_COUNT: usize = 4;

const SHADERS: [ShaderSource; SHADER_COUNT] = [
    ShaderSource {
        name: c"fullscreen.hlsl",
        text: FULLSCREEN_HLSL,
        entry: c"main",
        target: c"vs_5_0",
        defines: &[],
    },
    ShaderSource {
        name: c"p010.hlsl",
        text: P010_HLSL,
        entry: c"decode_main",
        target: c"ps_5_0",
        defines: &[],
    },
    ShaderSource {
        name: c"p010.hlsl",
        text: P010_HLSL,
        entry: c"encode_luma_main",
        target: c"ps_5_0",
        defines: &[],
    },
    ShaderSource {
        name: c"p010.hlsl",
        text: P010_HLSL,
        entry: c"encode_chroma_main",
        target: c"ps_5_0",
        defines: &[],
    },
];

/// The P010 shaders, compiled on first use, once per process.
fn bytecode() -> Result<&'static Compiled<SHADER_COUNT>, GpuError> {
    static BYTECODE: OnceLock<Result<Compiled<SHADER_COUNT>, GpuError>> = OnceLock::new();
    BYTECODE
        .get_or_init(|| {
            let compiled = compile_all(&SHADERS)?;
            tracing::info!(took = ?compiled.took, "P010 shaders compiled");
            Ok(compiled)
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// Transfer curves as `p010.hlsl` numbers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum HdrCurve {
    /// BT.1886 display, gamma 2.4.
    Bt1886 = 0,
    /// IEC 61966-2-1 sRGB.
    Srgb = 1,
    /// SMPTE ST 2084 (PQ).
    Pq = 2,
    /// BT.2100 HLG.
    Hlg = 3,
}

/// What a P010 pass computes. Values are in the units of the CPU
/// reference: 10-bit codes, nits, normalized signals.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct P010Params {
    /// Luma code of `Y' = 0` and codes from 0 to 1.
    pub luma: [f32; 2],
    /// Chroma code of `C' = 0` and codes from −0.5 to 0.5.
    pub chroma: [f32; 2],
    /// `Kr`, `Kb` of the Y'CbCr matrix.
    pub kr_kb: [f32; 2],
    /// R'G'B' carried over unchanged (SDR on both sides, same primaries).
    pub passthrough: bool,
    /// Curve of the P010 side.
    pub p010_curve: HdrCurve,
    /// Curve of the 8-bit side (read when encoding).
    pub rgb_curve: HdrCurve,
    /// BT.2390 knee and target peak in the normalized PQ domain, and the
    /// PQ signal and nits of the source peak; `None` when the tone mapping
    /// is the identity.
    pub tone_map: Option<[f32; 3]>,
    /// Source peak in nits (light above it is brought down to it).
    pub source_peak_nits: f32,
    /// SDR white, nits.
    pub sdr_white_nits: f32,
    /// HLG display peak, nits.
    pub hlg_peak_nits: f32,
    /// HLG system gamma for that peak.
    pub hlg_gamma: f32,
    /// Luminance weights of the HLG side's primaries.
    pub hlg_luma: [f32; 3],
    /// Linear-light primaries conversion, rows first.
    pub gamut: [[f32; 3]; 3],
}

/// `p010.hlsl`'s constant buffer.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
struct Constants {
    range: [f32; 4],
    matrix: [f32; 4],
    mode: [i32; 4],
    tone: [f32; 4],
    light: [f32; 4],
    hlg_luma: [f32; 4],
    gamut: [[f32; 4]; 3],
}

const CONSTANTS_SIZE: u32 = 144;
const _: () = assert!(std::mem::size_of::<Constants>() == CONSTANTS_SIZE as usize);

/// Largest 10-bit code.
const MAX_CODE: f32 = 1023.0;

impl From<&P010Params> for Constants {
    fn from(params: &P010Params) -> Self {
        let [kr, kb] = params.kr_kb;
        let tone = params.tone_map.unwrap_or([0.0, 1.0, 1.0]);
        let row = |r: [f32; 3]| [r[0], r[1], r[2], 0.0];
        Self {
            range: [
                params.luma[0],
                params.luma[1],
                params.chroma[0],
                params.chroma[1],
            ],
            matrix: [kr, kb, 1.0 - kr - kb, MAX_CODE],
            mode: [
                i32::from(params.passthrough),
                params.p010_curve as i32,
                params.rgb_curve as i32,
                i32::from(params.tone_map.is_some()),
            ],
            tone: [tone[0], tone[1], tone[2], params.source_peak_nits],
            light: [
                params.sdr_white_nits,
                params.hlg_peak_nits,
                params.hlg_gamma,
                0.0,
            ],
            hlg_luma: row(params.hlg_luma),
            gamut: params.gamut.map(row),
        }
    }
}

/// Bind flags of P010 textures the engine decodes from and encodes into:
/// shader resource and render target.
#[must_use]
pub fn p010_bind_flags() -> u32 {
    bind(D3D11_BIND_RENDER_TARGET.0) | bind(D3D11_BIND_SHADER_RESOURCE.0)
}

/// A P010 texture of `width` × `height` (even, non-zero) with
/// [`p010_bind_flags`], holding `data` when given: luma rows then chroma
/// rows, `stride` bytes apart, samples `code << 6` little-endian.
pub fn create_p010_texture(
    device: &D3d11Device,
    width: u32,
    height: u32,
    data: Option<(&[u8], u32)>,
) -> Result<ID3D11Texture2D, GpuError> {
    if width == 0 || height == 0 || !width.is_multiple_of(2) || !height.is_multiple_of(2) {
        return Err(GpuError::Invalid(format!(
            "a P010 texture needs an even, non-empty size, not {width}x{height}"
        )));
    }
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_P010,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: p010_bind_flags(),
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let Some((bytes, stride)) = data else {
        return device.create_texture_from_desc(&desc);
    };
    let rows = height as usize + height as usize / 2;
    if (stride as usize) < width as usize * 2 || bytes.len() < stride as usize * rows {
        return Err(GpuError::Invalid(format!(
            "{} bytes with stride {stride} do not fill a {width}x{height} P010 texture",
            bytes.len()
        )));
    }
    let initial = D3D11_SUBRESOURCE_DATA {
        pSysMem: bytes.as_ptr().cast(),
        SysMemPitch: stride,
        SysMemSlicePitch: 0,
    };
    let mut texture = None;
    // SAFETY: `desc` is valid; `initial` points to `bytes`, which holds
    // every luma and chroma row at `stride` (checked above) and outlives
    // the call, which copies it; the out-parameter points to a local. The
    // device is free-threaded.
    unsafe {
        device.device().CreateTexture2D(
            &raw const desc,
            Some(&raw const initial),
            Some(&raw mut texture),
        )
    }
    .map_err(|e| device.error("CreateTexture2D(P010)", &e))?;
    texture.ok_or_else(|| missing("CreateTexture2D(P010)"))
}

/// A P010 texture copied to the CPU: luma rows then chroma rows, `stride`
/// bytes apart. For tests and diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct P010Image {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels (of the luma plane).
    pub height: u32,
    /// Bytes from one row to the next.
    pub stride: u32,
    /// `stride` × `height · 3 / 2` bytes.
    pub data: Vec<u8>,
}

impl P010Image {
    /// The 10-bit code of luma sample `(x, y)`.
    #[must_use]
    pub fn luma(&self, x: u32, y: u32) -> u16 {
        self.sample(y as usize * self.stride as usize + x as usize * 2)
    }

    /// The 10-bit Cb and Cr codes of chroma sample `(x, y)` (half size).
    #[must_use]
    pub fn chroma(&self, x: u32, y: u32) -> [u16; 2] {
        let at = (self.height as usize + y as usize) * self.stride as usize + x as usize * 4;
        [self.sample(at), self.sample(at + 2)]
    }

    fn sample(&self, at: usize) -> u16 {
        u16::from_le_bytes([self.data[at], self.data[at + 1]]) >> 6
    }
}

/// Copy the P010 `texture` to the CPU. Waits for the GPU while holding
/// `guard`. Counted as one readback on the device (ADR-0128).
pub fn read_p010(
    guard: &ContextGuard<'_>,
    texture: &ID3D11Texture2D,
) -> Result<P010Image, GpuError> {
    check_device(guard.device(), texture)?;
    let source = texture_desc(texture);
    if source.Format != DXGI_FORMAT_P010 || source.MipLevels != 1 || source.ArraySize != 1 {
        return Err(GpuError::Invalid(format!(
            "cannot read back format {} as P010",
            source.Format.0
        )));
    }
    let device = guard.device();
    let started = std::time::Instant::now();
    let staging = device.create_texture_from_desc(&D3D11_TEXTURE2D_DESC {
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0.cast_unsigned(),
        MiscFlags: 0,
        ..source
    })?;
    let context = guard.context();
    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    // SAFETY: both textures belong to the guard's device and have the same
    // description but usage, as CopyResource requires; the staging texture
    // is CPU-readable. The guard gives this thread the context.
    unsafe {
        context.CopyResource(&staging, texture);
        context
            .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&raw mut mapped))
            .map_err(|e| device.error("Map(P010)", &e))?;
    }
    let rows = source.Height as usize + source.Height as usize / 2;
    let len = mapped.RowPitch as usize * rows;
    // SAFETY: a mapped planar staging texture exposes its luma rows then
    // its chroma rows, `RowPitch` bytes apart, at `pData`, valid until
    // Unmap below.
    let data = unsafe { std::slice::from_raw_parts(mapped.pData.cast::<u8>(), len) }.to_vec();
    // SAFETY: balances the Map above, under the same guard.
    unsafe { context.Unmap(&staging, 0) };
    device
        .transfer_counters()
        .record_readback(data.len() as u64, started.elapsed());
    Ok(P010Image {
        width: source.Width,
        height: source.Height,
        stride: mapped.RowPitch,
        data,
    })
}

/// The P010 passes on one device.
pub struct P010Engine {
    device: Arc<D3d11Device>,
    vertex: ID3D11VertexShader,
    decode: ID3D11PixelShader,
    encode_luma: ID3D11PixelShader,
    encode_chroma: ID3D11PixelShader,
    rasterizer: ID3D11RasterizerState,
    constants: ID3D11Buffer,
}

impl std::fmt::Debug for P010Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("P010Engine")
            .field("device", &self.device.id())
            .finish_non_exhaustive()
    }
}

/// A format the engine needs and what for.
type FormatNeed<'a> = (DXGI_FORMAT, &'a str, &'a [D3D11_FORMAT_SUPPORT]);

impl P010Engine {
    /// The passes on `device`, compiling the shaders if no engine did.
    ///
    /// # Errors
    ///
    /// [`GpuError::Invalid`] when the device cannot sample P010 textures
    /// or render into them; compile and device errors.
    pub fn new(device: Arc<D3d11Device>) -> Result<Self, GpuError> {
        check_formats(
            &device,
            &[(
                DXGI_FORMAT_P010,
                "P010",
                &[
                    D3D11_FORMAT_SUPPORT_TEXTURE2D,
                    D3D11_FORMAT_SUPPORT_SHADER_LOAD,
                    D3D11_FORMAT_SUPPORT_RENDER_TARGET,
                ],
            )],
        )?;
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
            decode: pixel_shader(&device, &compiled.bytecode[PS_DECODE])?,
            encode_luma: pixel_shader(&device, &compiled.bytecode[PS_ENCODE_LUMA])?,
            encode_chroma: pixel_shader(&device, &compiled.bytecode[PS_ENCODE_CHROMA])?,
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

    /// Decode the P010 `source` into `output`, a BGRA8 or RGBA8 UNORM
    /// render target of its size.
    ///
    /// # Errors
    ///
    /// [`GpuError::WrongDevice`] for a guard or texture of another device;
    /// [`GpuError::Invalid`] for textures of the wrong format, size or bind
    /// flags; device errors.
    pub fn decode(
        &self,
        guard: &ContextGuard<'_>,
        params: &P010Params,
        source: &ID3D11Texture2D,
        output: &ID3D11Texture2D,
    ) -> Result<(), GpuError> {
        self.check_guard(guard)?;
        let (width, height) = self.check_p010(source, D3D11_BIND_SHADER_RESOURCE.0)?;
        let out = self.check_rgba8(output, D3D11_BIND_RENDER_TARGET.0, (width, height))?;
        let luma = shader_view(&self.device, source, DXGI_FORMAT_R16_UINT)?;
        let chroma = shader_view(&self.device, source, DXGI_FORMAT_R16G16_UINT)?;
        let target = render_view(&self.device, output, out.Format)?;
        self.write_constants(guard, &Constants::from(params))?;
        let context = guard.context();
        // SAFETY: the shaders, state, buffer and views belong to the
        // guard's device (checked above); the output is an RGBA8 texture and
        // the source a P010 one, so no resource is bound for reading and
        // writing at once; ClearState at the end leaves nothing of ours
        // bound. The guard gives this thread the context.
        unsafe {
            context.ClearState();
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.VSSetShader(&self.vertex, None);
            context.RSSetState(&self.rasterizer);
            context.RSSetViewports(Some(&[viewport(width, height)]));
            context.PSSetShader(&self.decode, None);
            context.PSSetConstantBuffers(0, Some(&[Some(self.constants.clone())]));
            context.PSSetShaderResources(0, Some(&[Some(luma), Some(chroma)]));
            context.OMSetRenderTargets(Some(&[Some(target)]), None);
            context.Draw(3, 0);
            context.ClearState();
        }
        guard.flush();
        Ok(())
    }

    /// Encode `source`, a BGRA8 or RGBA8 UNORM texture shaders can read,
    /// into `output`, a P010 render target of its size.
    ///
    /// # Errors
    ///
    /// As [`Self::decode`].
    pub fn encode(
        &self,
        guard: &ContextGuard<'_>,
        params: &P010Params,
        source: &ID3D11Texture2D,
        output: &ID3D11Texture2D,
    ) -> Result<(), GpuError> {
        self.check_guard(guard)?;
        let (width, height) = self.check_p010(output, D3D11_BIND_RENDER_TARGET.0)?;
        let input = self.check_rgba8(source, D3D11_BIND_SHADER_RESOURCE.0, (width, height))?;
        let rgb = shader_view(&self.device, source, input.Format)?;
        let luma = render_view(&self.device, output, DXGI_FORMAT_R16_UINT)?;
        let chroma = render_view(&self.device, output, DXGI_FORMAT_R16G16_UINT)?;
        self.write_constants(guard, &Constants::from(params))?;
        let context = guard.context();
        // SAFETY: as in `decode`; the 8-bit source is bound at slot 2, the
        // slot `p010.hlsl` reads it from, and the P010 output only as
        // render targets.
        unsafe {
            context.ClearState();
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.VSSetShader(&self.vertex, None);
            context.RSSetState(&self.rasterizer);
            context.PSSetConstantBuffers(0, Some(&[Some(self.constants.clone())]));
            context.PSSetShaderResources(2, Some(&[Some(rgb)]));

            context.RSSetViewports(Some(&[viewport(width, height)]));
            context.PSSetShader(&self.encode_luma, None);
            context.OMSetRenderTargets(Some(&[Some(luma)]), None);
            context.Draw(3, 0);

            context.RSSetViewports(Some(&[viewport(width / 2, height / 2)]));
            context.PSSetShader(&self.encode_chroma, None);
            context.OMSetRenderTargets(Some(&[Some(chroma)]), None);
            context.Draw(3, 0);
            context.ClearState();
        }
        guard.flush();
        Ok(())
    }

    fn check_guard(&self, guard: &ContextGuard<'_>) -> Result<(), GpuError> {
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

    /// The size of `texture`, a P010 texture of this device with `flag`.
    fn check_p010(&self, texture: &ID3D11Texture2D, flag: i32) -> Result<(u32, u32), GpuError> {
        check_device(&self.device, texture)?;
        let desc = texture_desc(texture);
        if desc.Format != DXGI_FORMAT_P010
            || desc.SampleDesc.Count != 1
            || desc.BindFlags & bind(flag) == 0
        {
            return Err(GpuError::Invalid(format!(
                "expected a single-sampled P010 texture with bind flag {flag:#x}, not format {} \
                 with bind flags {:#x}",
                desc.Format.0, desc.BindFlags
            )));
        }
        Ok((desc.Width, desc.Height))
    }

    /// The description of `texture`, a BGRA8 or RGBA8 UNORM texture of
    /// this device with `flag`, of `size`.
    fn check_rgba8(
        &self,
        texture: &ID3D11Texture2D,
        flag: i32,
        size: (u32, u32),
    ) -> Result<D3D11_TEXTURE2D_DESC, GpuError> {
        check_device(&self.device, texture)?;
        let desc = texture_desc(texture);
        let rgba8 = matches!(
            desc.Format,
            DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_R8G8B8A8_UNORM
        );
        if !rgba8
            || desc.SampleDesc.Count != 1
            || desc.BindFlags & bind(flag) == 0
            || (desc.Width, desc.Height) != size
        {
            return Err(GpuError::Invalid(format!(
                "expected a single-sampled {}x{} BGRA8 or RGBA8 UNORM texture with bind flag \
                 {flag:#x}, not a {}x{} texture of format {} with bind flags {:#x}",
                size.0, size.1, desc.Width, desc.Height, desc.Format.0, desc.BindFlags
            )));
        }
        Ok(desc)
    }

    fn write_constants(&self, guard: &ContextGuard<'_>, value: &Constants) -> Result<(), GpuError> {
        let context = guard.context();
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: the buffer is a dynamic, CPU-writable buffer of
        // CONSTANTS_SIZE bytes on the guard's device; WRITE_DISCARD maps a
        // fresh region of that size and `Constants` is exactly that size
        // (checked at compile time); Unmap balances the Map.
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
                CONSTANTS_SIZE as usize,
            );
            context.Unmap(&self.constants, 0);
        }
        Ok(())
    }
}

/// Fail unless `device` supports every format of `required` as needed.
fn check_formats(device: &D3d11Device, required: &[FormatNeed<'_>]) -> Result<(), GpuError> {
    for &(format, name, needs) in required {
        // SAFETY: CheckFormatSupport only reads the format; the device is
        // free-threaded.
        let support = unsafe { device.device().CheckFormatSupport(format) }.unwrap_or(0);
        for need in needs {
            if support & need.0.cast_unsigned() == 0 {
                return Err(GpuError::Invalid(format!(
                    "{} cannot use {name} as the P010 passes need (format support {support:#x}, \
                     missing {:#x})",
                    device.adapter().description,
                    need.0
                )));
            }
        }
    }
    Ok(())
}

fn bind(flag: i32) -> u32 {
    flag.cast_unsigned()
}

fn pixel_shader(device: &D3d11Device, bytecode: &[u8]) -> Result<ID3D11PixelShader, GpuError> {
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

fn create_rasterizer(device: &D3d11Device) -> Result<ID3D11RasterizerState, GpuError> {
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
    // flag (checked by the callers); `desc` names mip 0 in a format
    // compatible with the texture (its own, or for P010 R16_UINT for the
    // luma plane and R16G16_UINT for the chroma plane); the out-parameter
    // points to a local.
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
    // bind flag (checked by the callers); `desc` names its one mip in a
    // compatible format (its own, or a plane view of P010); the
    // out-parameter points to a local.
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
fn viewport(width: u32, height: u32) -> D3D11_VIEWPORT {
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
    fn every_p010_shader_compiles() {
        let compiled = bytecode().expect("the P010 shaders compile");
        for code in &compiled.bytecode {
            assert_eq!(&code[..4], b"DXBC");
        }
    }

    #[test]
    fn constants_have_the_shader_layout() {
        let params = P010Params {
            luma: [64.0, 876.0],
            chroma: [512.0, 896.0],
            kr_kb: [0.2627, 0.0593],
            passthrough: false,
            p010_curve: HdrCurve::Pq,
            rgb_curve: HdrCurve::Bt1886,
            tone_map: Some([0.66, 0.77, 0.75]),
            source_peak_nits: 1000.0,
            sdr_white_nits: 203.0,
            hlg_peak_nits: 1000.0,
            hlg_gamma: 1.2,
            hlg_luma: [0.2627, 0.678, 0.0593],
            gamut: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        };
        let constants = Constants::from(&params);
        assert_eq!(constants.mode, [0, 2, 0, 1]);
        assert_eq!(constants.tone, [0.66, 0.77, 0.75, 1000.0]);
        assert!((constants.matrix[2] - 0.678).abs() < 1e-6);
        assert_eq!(constants.matrix[3], 1023.0);
        let identity = Constants::from(&P010Params {
            tone_map: None,
            passthrough: true,
            ..params
        });
        assert_eq!(identity.mode, [1, 2, 0, 0]);
    }

    #[test]
    fn warp_can_sample_and_render_p010() {
        // WARP ships with every Windows installation; the hardware adapter
        // is never used here.
        let device = D3d11Device::create(super::super::AdapterPreference::Warp).expect("WARP");
        P010Engine::new(device).expect("WARP supports the P010 passes");
    }
}
