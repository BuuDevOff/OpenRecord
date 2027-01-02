//! CPU access to textures, for tests, diagnostics and the bounded CPU
//! fallback: the zero-copy pipeline itself never reads a texture back
//! (ADR-0017). Every readback and upload is counted on the device, with
//! its bytes and the time it took (ADR-0128).
//!
//! [`TextureReader`] is for a consumer on the CPU that needs every frame:
//! it keeps its staging texture and lets other threads use the device while
//! the GPU draws (ADR-0430).

use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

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
use super::device::D3d11Device;
use super::done::{Done, Patience};
use super::preview::Mapped;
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
    let source = readable(guard, texture)?;
    let device = guard.device();
    let started = Instant::now();
    let staging = staging_for(device, &source)?;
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

/// [`read_texture`] that waits for the GPU at most `limit`, without holding
/// the context meanwhile: other threads draw while this one waits. Fails
/// saying so when the copy is not there in time, as on a card that
/// stopped answering; the texture is untouched either way.
pub fn read_texture_within(
    device: &D3d11Device,
    texture: &ID3D11Texture2D,
    limit: Duration,
) -> Result<CpuImage, GpuError> {
    let started = Instant::now();
    let (source, staging) = {
        let guard = device.lock_context();
        let source = readable(&guard, texture)?;
        let staging = staging_for(device, &source)?;
        // SAFETY: both textures belong to the guard's device (checked above
        // for the source, created from it for the staging one) and have the
        // same size, format, mips and slices, as CopyResource requires. The
        // guard gives this thread the context. The flush sends the copy to
        // the card now: nothing else would before this thread looks.
        unsafe {
            guard.context().CopyResource(&staging, texture);
            guard.context().Flush();
        }
        (source, staging)
    };
    let mapped = within(limit, "a texture to be read", || {
        Mapped::try_map(device, &staging)
    })?;
    let len = mapped.row_pitch * rows(source.Format, source.Height) as usize;
    // SAFETY: a mapped staging texture exposes `RowPitch` bytes for each of
    // its rows at `pData`, valid until `mapped` is dropped, below.
    let data = unsafe { std::slice::from_raw_parts(mapped.data, len) }.to_vec();
    let stride = u32::try_from(mapped.row_pitch)
        .map_err(|_| GpuError::Invalid("a row of the texture is too long".into()))?;
    drop(mapped);
    device
        .transfer_counters()
        .record_readback(data.len() as u64, started.elapsed());
    Ok(CpuImage {
        width: source.Width,
        height: source.Height,
        stride,
        format: source.Format,
        data,
    })
}

/// Time between two looks at something the GPU has not finished.
const LOOK_EVERY: Duration = Duration::from_millis(1);

/// What `look` gives once it gives something, looked for every
/// [`LOOK_EVERY`] for at most `limit`; an error naming `what` after that.
fn within<T>(
    limit: Duration,
    what: &str,
    mut look: impl FnMut() -> Result<Option<T>, GpuError>,
) -> Result<T, GpuError> {
    let started = Instant::now();
    loop {
        if let Some(found) = look()? {
            return Ok(found);
        }
        if started.elapsed() >= limit {
            return Err(GpuError::Invalid(format!(
                "the GPU did not finish {what} within {limit:?}"
            )));
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

/// The description of `texture`, when it can be read back on the device of
/// `guard`.
fn readable(
    guard: &ContextGuard<'_>,
    texture: &ID3D11Texture2D,
) -> Result<D3D11_TEXTURE2D_DESC, GpuError> {
    check_device(guard, texture)?;
    let source = texture_desc(texture);
    if bytes_per_pixel(source.Format).is_none() || source.MipLevels != 1 || source.ArraySize != 1 {
        return Err(GpuError::Invalid(format!(
            "cannot read back format {} with {} mips and {} slices",
            source.Format.0, source.MipLevels, source.ArraySize
        )));
    }
    Ok(source)
}

/// A texture the CPU can read, for copies of textures like `source`.
fn staging_for(
    device: &D3d11Device,
    source: &D3D11_TEXTURE2D_DESC,
) -> Result<ID3D11Texture2D, GpuError> {
    device.create_texture_from_desc(&D3D11_TEXTURE2D_DESC {
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0.cast_unsigned(),
        MiscFlags: 0,
        ..*source
    })
}

/// Reads the frames of one consumer, each whole and in the call that asks
/// for it, as [`read_texture`] does. The staging texture is used again while
/// the frames keep their size and format, the wait for the GPU does not hold
/// the context, and the rows are copied once.
pub struct TextureReader {
    device: Arc<D3d11Device>,
    /// With the description of the textures it takes copies of.
    staging: Option<(D3D11_TEXTURE2D_DESC, ID3D11Texture2D)>,
    done: Done,
    patience: Patience,
    allocations: u64,
}

impl fmt::Debug for TextureReader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TextureReader")
            .field("allocations", &self.allocations)
            .finish_non_exhaustive()
    }
}

impl TextureReader {
    /// A reader of textures of `device`. It takes no memory before its first
    /// frame.
    pub fn new(device: Arc<D3d11Device>) -> Result<Self, GpuError> {
        Ok(Self {
            device,
            staging: None,
            done: Done::new()?,
            patience: Patience::default(),
            allocations: 0,
        })
    }

    /// Staging textures made so far.
    #[must_use]
    pub fn allocations(&self) -> u64 {
        self.allocations
    }

    /// The bytes [`read_texture`] gives for `texture`, and their stride.
    /// Takes the device's context guard twice or more: the calling thread
    /// must not hold it. Counted as one readback on the device.
    pub fn read(&mut self, texture: &ID3D11Texture2D) -> Result<(Arc<[u8]>, u32), GpuError> {
        let device = Arc::clone(&self.device);
        let started = Instant::now();
        let source = {
            let guard = device.lock_context();
            let source = readable(&guard, texture)?;
            let fits = |of: &D3D11_TEXTURE2D_DESC| {
                (of.Width, of.Height, of.Format, of.SampleDesc)
                    == (
                        source.Width,
                        source.Height,
                        source.Format,
                        source.SampleDesc,
                    )
            };
            if !self.staging.as_ref().is_some_and(|(of, _)| fits(of)) {
                // The old one goes first: never two of them.
                self.staging = None;
                self.staging = Some((source, staging_for(&device, &source)?));
                self.allocations += 1;
            }
            if let Some((_, staging)) = &self.staging {
                // SAFETY: both textures belong to the guard's device and have
                // the same size, format, samples, mips and slices, as
                // CopyResource requires; the staging one is not mapped: each
                // map ends in the call that made it. The guard gives this
                // thread the context.
                unsafe { guard.context().CopyResource(staging, texture) };
            }
            guard.flush_then_set(&self.done);
            source
        };
        let Some((_, staging)) = &self.staging else {
            return Err(GpuError::Invalid("no staging texture".into()));
        };
        let mapped = loop {
            if let Some(mapped) = Mapped::try_map(&device, staging)? {
                break mapped;
            }
            // A device that is lost may never finish.
            device.removed_reason()?;
            self.patience.still_drawing();
            self.patience.sleep(&self.done);
        };
        self.patience.mapped();
        let len = mapped.row_pitch * rows(source.Format, source.Height) as usize;
        let stride = u32::try_from(mapped.row_pitch).unwrap_or(0);
        if mapped.data.is_null() || (stride as usize) < source.Width as usize {
            return Err(GpuError::Invalid(format!(
                "a mapped row holds {stride} bytes for {} pixels",
                source.Width
            )));
        }
        // SAFETY: a mapped staging texture exposes `row_pitch` bytes for each
        // of its rows (luma then chroma rows for NV12) at `data`, valid until
        // `mapped` drops, below. Nothing writes it meanwhile.
        let data: Arc<[u8]> = unsafe { std::slice::from_raw_parts(mapped.data, len) }.into();
        drop(mapped);
        device
            .transfer_counters()
            .record_readback(data.len() as u64, started.elapsed());
        Ok((data, stride))
    }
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

#[cfg(test)]
mod deadline_tests {
    use super::*;

    #[test]
    fn what_the_gpu_never_finishes_is_an_error_after_the_limit() {
        let limit = Duration::from_millis(40);
        let started = Instant::now();
        let mut looks = 0;
        let ended = within::<()>(limit, "a picture", || {
            looks += 1;
            Ok(None)
        });
        let took = started.elapsed();
        let Err(GpuError::Invalid(said)) = ended else {
            panic!("the wait ended with {ended:?}");
        };
        assert!(
            said.contains("a picture") && said.contains("40ms"),
            "{said}"
        );
        assert!(took >= limit, "gave up after {took:?}");
        assert!(took < Duration::from_secs(2), "waited {took:?}");
        assert!(looks > 1, "looked {looks} times");
    }

    #[test]
    fn what_the_gpu_finishes_late_is_given_and_an_error_of_the_card_ends_the_wait() {
        let mut looks = 0;
        let found = within(Duration::from_secs(2), "a picture", || {
            looks += 1;
            Ok((looks == 3).then_some(looks))
        });
        assert!(matches!(found, Ok(3)));
        let lost = within::<()>(Duration::from_secs(2), "a picture", || {
            Err(GpuError::Invalid("gone".into()))
        });
        assert!(matches!(lost, Err(GpuError::Invalid(said)) if said == "gone"));
    }
}
