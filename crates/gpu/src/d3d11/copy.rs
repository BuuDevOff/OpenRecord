//! GPU-to-GPU copies between textures of one device, each counted on the
//! device (ADR-0128).

use windows::core::Interface;
use windows::Win32::Graphics::Direct3D11::{ID3D11Texture2D, D3D11_BOX, D3D11_TEXTURE2D_DESC};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_B8G8R8A8_UNORM_SRGB, DXGI_FORMAT_NV12,
    DXGI_FORMAT_P010, DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT,
    DXGI_FORMAT_R32G32B32A32_FLOAT, DXGI_FORMAT_R8G8B8A8_UINT, DXGI_FORMAT_R8G8B8A8_UNORM,
    DXGI_FORMAT_R8G8B8A8_UNORM_SRGB, DXGI_FORMAT_R8G8_UINT, DXGI_FORMAT_R8G8_UNORM,
    DXGI_FORMAT_R8_UINT, DXGI_FORMAT_R8_UNORM,
};

use super::context::ContextGuard;
use super::device::D3d11Device;
use crate::GpuError;

/// [`GpuError::WrongDevice`] unless `texture` was made by `device`.
pub(crate) fn check_owner(device: &D3d11Device, texture: &ID3D11Texture2D) -> Result<(), GpuError> {
    // SAFETY: GetDevice only returns the creating device, with a reference.
    let owner = unsafe { texture.GetDevice() }
        .map_err(|e| device.error("ID3D11DeviceChild::GetDevice", &e))?;
    if owner.as_raw() == device.device().as_raw() {
        Ok(())
    } else {
        Err(GpuError::WrongDevice(format!(
            "a texture of another Direct3D 11 device than {}",
            device.id()
        )))
    }
}

/// [`GpuError::WrongDevice`] unless `texture` was made by the guard's
/// device.
pub(crate) fn check_device(
    guard: &ContextGuard<'_>,
    texture: &ID3D11Texture2D,
) -> Result<(), GpuError> {
    check_owner(guard.device(), texture)
}

/// The description of `texture`.
pub(crate) fn texture_desc(texture: &ID3D11Texture2D) -> D3D11_TEXTURE2D_DESC {
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: `desc` is a valid out-parameter for the description.
    unsafe { texture.GetDesc(&raw mut desc) };
    desc
}

/// Bytes a `width` × `height` image of `format` holds without row padding:
/// what a copy of that region moves. 0 for a format this crate does not
/// size, so a copy of it is still counted, without its bytes.
#[must_use]
pub fn texture_bytes(format: DXGI_FORMAT, width: u32, height: u32) -> u64 {
    let pixels = u64::from(width) * u64::from(height);
    match format {
        DXGI_FORMAT_R32G32B32A32_FLOAT => pixels * 16,
        DXGI_FORMAT_R16G16B16A16_FLOAT => pixels * 8,
        DXGI_FORMAT_B8G8R8A8_UNORM
        | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
        | DXGI_FORMAT_R8G8B8A8_UNORM
        | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB
        | DXGI_FORMAT_R8G8B8A8_UINT
        | DXGI_FORMAT_R10G10B10A2_UNORM => pixels * 4,
        DXGI_FORMAT_R8G8_UNORM | DXGI_FORMAT_R8G8_UINT => pixels * 2,
        DXGI_FORMAT_R8_UNORM | DXGI_FORMAT_R8_UINT => pixels,
        // A luma sample per pixel plus a chroma pair per 2x2 block.
        DXGI_FORMAT_NV12 => {
            pixels + 2 * u64::from(width.div_ceil(2)) * u64::from(height.div_ceil(2))
        }
        // The same layout with 16-bit samples.
        DXGI_FORMAT_P010 => {
            2 * (pixels + 2 * u64::from(width.div_ceil(2)) * u64::from(height.div_ceil(2)))
        }
        _ => 0,
    }
}

/// Copy the top-left `width` × `height` pixels of `source` to the top-left
/// of `destination`. Both textures must belong to the guard's device
/// ([`GpuError::WrongDevice`] otherwise), have the same format and be
/// single-sampled, and the region must fit in both.
///
/// The copy is queued on the immediate context: later commands on the
/// context see its result, and `Flush` submits it to the GPU. It is counted
/// as one GPU copy on the device ([`D3d11Device::transfers`]).
pub fn copy_region(
    guard: &ContextGuard<'_>,
    destination: &ID3D11Texture2D,
    source: &ID3D11Texture2D,
    width: u32,
    height: u32,
) -> Result<(), GpuError> {
    copy_region_from(guard, destination, source, (0, 0), width, height)
}

/// Copy the `width` × `height` pixels of `source` whose top-left corner is
/// `origin` to the top-left of `destination`, such as the part of a
/// captured surface a region capture keeps (ADR-0107). Same rules as
/// [`copy_region`]; the region must lie inside `source` and fit in
/// `destination`.
pub fn copy_region_from(
    guard: &ContextGuard<'_>,
    destination: &ID3D11Texture2D,
    source: &ID3D11Texture2D,
    origin: (u32, u32),
    width: u32,
    height: u32,
) -> Result<(), GpuError> {
    check_device(guard, destination)?;
    check_device(guard, source)?;
    let (to, from) = (texture_desc(destination), texture_desc(source));
    let (x, y) = origin;
    let inside_source = x
        .checked_add(width)
        .is_some_and(|right| right <= from.Width)
        && y.checked_add(height)
            .is_some_and(|bottom| bottom <= from.Height);
    if to.Format != from.Format
        || to.SampleDesc.Count != 1
        || from.SampleDesc.Count != 1
        || width == 0
        || height == 0
        || !inside_source
        || width > to.Width
        || height > to.Height
    {
        return Err(GpuError::Invalid(format!(
            "cannot copy {width}x{height} at ({x}, {y}) from a {}x{} texture of format {} into \
             a {}x{} texture of format {}",
            from.Width, from.Height, from.Format.0, to.Width, to.Height, to.Format.0
        )));
    }
    let region = D3D11_BOX {
        left: x,
        top: y,
        front: 0,
        right: x + width,
        bottom: y + height,
        // A 2D box spans one slice: front 0, back 1 (an empty depth range
        // copies nothing).
        back: 1,
    };
    // SAFETY: both textures were checked to belong to the guard's device and
    // to share format and sample count, and the box lies inside `source`
    // with a size that fits `destination` at its origin; subresource 0
    // exists in every texture. The guard gives this thread the context.
    unsafe {
        guard.context().CopySubresourceRegion(
            destination,
            0,
            0,
            0,
            0,
            source,
            0,
            Some(&raw const region),
        );
    }
    guard
        .device()
        .transfer_counters()
        .record_gpu_copy(texture_bytes(from.Format, width, height));
    Ok(())
}

/// Copy all of `source` into `destination`, which must have the same size
/// and format. See [`copy_region`].
pub fn copy_texture(
    guard: &ContextGuard<'_>,
    destination: &ID3D11Texture2D,
    source: &ID3D11Texture2D,
) -> Result<(), GpuError> {
    let (to, from) = (texture_desc(destination), texture_desc(source));
    if (to.Width, to.Height) != (from.Width, from.Height) {
        return Err(GpuError::Invalid(format!(
            "cannot copy a {}x{} texture into a {}x{} one",
            from.Width, from.Height, to.Width, to.Height
        )));
    }
    copy_region(guard, destination, source, from.Width, from.Height)
}
