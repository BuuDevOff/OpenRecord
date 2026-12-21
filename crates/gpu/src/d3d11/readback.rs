//! CPU access to textures, for tests, diagnostics and the bounded CPU
//! fallback: the zero-copy pipeline itself never reads a texture back
//! (ADR-0017). Every readback and upload is counted on the device, with
//! its bytes and the time it took (ADR-0128).

use std::time::Instant;

use windows::Win32::Graphics::Direct3D11::{
    ID3D11Texture2D, D3D11_CPU_ACCESS_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_FORMAT_R8G8B8A8_UINT,
    DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R8G8_UNORM, DXGI_FORMAT_R8_UNORM,
};

use super::context::ContextGuard;
use super::copy::check_device;
use crate::GpuError;

/// A texture copied to CPU memory. Rows keep the GPU row pitch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CpuImage {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels (of the luma plane for NV12).
    pub height: u32,
    /// Bytes from one row to the next.
    pub stride: u32,
    /// DXGI format of the texture.
    pub format: DXGI_FORMAT,
    /// `stride` × rows bytes; for NV12 the interleaved chroma rows follow
    /// the luma rows.
    pub data: Vec<u8>,
}

impl CpuImage {
    /// The meaningful bytes of row `y` (`width` × bytes per pixel; for NV12
    /// rows past the luma plane are chroma rows).
    #[must_use]
    pub fn row(&self, y: u32) -> &[u8] {
        let start = y as usize * self.stride as usize;
        let len = self.width as usize * bytes_per_pixel(self.format).unwrap_or(1);
        &self.data[start..start + len]
    }
}

/// Bytes per pixel (per luma sample for NV12) of the formats this module
/// copies.
fn bytes_per_pixel(format: DXGI_FORMAT) -> Option<usize> {
    match format {
        DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_R8G8B8A8_UINT => {
            Some(4)
        }
        DXGI_FORMAT_R8G8_UNORM => Some(2),
        DXGI_FORMAT_R8_UNORM | DXGI_FORMAT_NV12 => Some(1),
        _ => None,
    }
}

/// Rows of the CPU layout: chroma rows follow luma rows for NV12.
fn rows(format: DXGI_FORMAT, height: u32) -> u32 {
    if format == DXGI_FORMAT_NV12 {
        height + height / 2
    } else {
        height
    }
}

fn texture_desc(texture: &ID3D11Texture2D) -> D3D11_TEXTURE2D_DESC {
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: `desc` is a valid out-parameter for the description.
    unsafe { texture.GetDesc(&raw mut desc) };
    desc
}

/// Copy `texture` (one mip, one slice, BGRA/RGBA 8-bit, R8, R8G8 or NV12)
/// to the CPU. Waits for the GPU while holding `guard`. Counted as one
/// readback on the device.
pub fn read_texture(
    guard: &ContextGuard<'_>,
    texture: &ID3D11Texture2D,
) -> Result<CpuImage, GpuError> {
    check_device(guard, texture)?;
    let source = texture_desc(texture);
    if bytes_per_pixel(source.Format).is_none() || source.MipLevels != 1 || source.ArraySize != 1 {
        return Err(GpuError::Invalid(format!(
            "cannot read back format {} with {} mips and {} slices",
            source.Format.0, source.MipLevels, source.ArraySize
        )));
    }
    let device = guard.device();
    let started = Instant::now();
    let staging = device.create_texture_from_desc(&D3D11_TEXTURE2D_DESC {
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0.cast_unsigned(),
        MiscFlags: 0,
        ..source
    })?;
    let context = guard.context();
    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    // SAFETY: both textures belong to the guard's device (checked above for
    // the source, created from it for the staging one) and have the same
    // size, format, mips and slices, as CopyResource requires; the staging
    // texture is CPU-readable, so it can be mapped for reading. The guard
    // gives this thread the context.
    unsafe {
        context.CopyResource(&staging, texture);
        context
            .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&raw mut mapped))
            .map_err(|e| device.error("Map", &e))?;
    }
    let len = mapped.RowPitch as usize * rows(source.Format, source.Height) as usize;
    // SAFETY: a mapped staging texture exposes `RowPitch` bytes for each of
    // its rows (luma then chroma rows for NV12) at `pData`, valid until
    // Unmap below.
    let data = unsafe { std::slice::from_raw_parts(mapped.pData.cast::<u8>(), len) }.to_vec();
    // SAFETY: balances the Map above, under the same guard.
    unsafe { context.Unmap(&staging, 0) };
    device
        .transfer_counters()
        .record_readback(data.len() as u64, started.elapsed());
    Ok(CpuImage {
        width: source.Width,
        height: source.Height,
        stride: mapped.RowPitch,
        format: source.Format,
        data,
    })
}

/// Replace the content of `texture` (default usage, one mip, one slice,
/// BGRA/RGBA 8-bit, R8 or R8G8; not NV12) with `data`, rows `stride` bytes
/// apart. For tests, still images and CPU frames: the capture path never
/// uploads. Counted as one upload on the device.
pub fn write_texture(
    guard: &ContextGuard<'_>,
    texture: &ID3D11Texture2D,
    data: &[u8],
    stride: u32,
) -> Result<(), GpuError> {
    check_device(guard, texture)?;
    let desc = texture_desc(texture);
    let bytes = bytes_per_pixel(desc.Format).filter(|_| desc.Format != DXGI_FORMAT_NV12);
    let Some(bytes) = bytes else {
        return Err(GpuError::Invalid(format!(
            "cannot upload format {}",
            desc.Format.0
        )));
    };
    let needed = (rows(desc.Format, desc.Height) as usize).saturating_sub(1) * stride as usize
        + desc.Width as usize * bytes;
    if desc.Usage != D3D11_USAGE_DEFAULT
        || desc.MipLevels != 1
        || desc.ArraySize != 1
        || (stride as usize) < desc.Width as usize * bytes
        || data.len() < needed
    {
        return Err(GpuError::Invalid(format!(
            "{} bytes with stride {stride} do not fill a {}x{} texture of format {}",
            data.len(),
            desc.Width,
            desc.Height,
            desc.Format.0
        )));
    }
    let started = Instant::now();
    // SAFETY: `texture` is a default-usage texture of the guard's device and
    // `data` holds every row the copy reads (both checked above); `data`
    // outlives the call, which copies it before returning.
    unsafe {
        guard
            .context()
            .UpdateSubresource(texture, 0, None, data.as_ptr().cast(), stride, 0);
    }
    guard
        .device()
        .transfer_counters()
        .record_upload(needed as u64, started.elapsed());
    Ok(())
}
