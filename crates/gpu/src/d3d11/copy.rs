//! GPU-to-GPU copies between textures of one device.

use windows::core::Interface;
use windows::Win32::Graphics::Direct3D11::{ID3D11Texture2D, D3D11_BOX, D3D11_TEXTURE2D_DESC};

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

/// Copy the top-left `width` × `height` pixels of `source` to the top-left
/// of `destination`. Both textures must belong to the guard's device
/// ([`GpuError::WrongDevice`] otherwise), have the same format and be
/// single-sampled, and the region must fit in both.
///
/// The copy is queued on the immediate context: later commands on the
/// context see its result, and `Flush` submits it to the GPU.
pub fn copy_region(
    guard: &ContextGuard<'_>,
    destination: &ID3D11Texture2D,
    source: &ID3D11Texture2D,
    width: u32,
    height: u32,
) -> Result<(), GpuError> {
    check_device(guard, destination)?;
    check_device(guard, source)?;
    let (to, from) = (texture_desc(destination), texture_desc(source));
    if to.Format != from.Format
        || to.SampleDesc.Count != 1
        || from.SampleDesc.Count != 1
        || width == 0
        || height == 0
        || width > to.Width.min(from.Width)
        || height > to.Height.min(from.Height)
    {
        return Err(GpuError::Invalid(format!(
            "cannot copy {width}x{height} from a {}x{} texture of format {} into a {}x{} \
             texture of format {}",
            from.Width, from.Height, from.Format.0, to.Width, to.Height, to.Format.0
        )));
    }
    let region = D3D11_BOX {
        left: 0,
        top: 0,
        front: 0,
        right: width,
        bottom: height,
        // A 2D box spans one slice: front 0, back 1 (an empty depth range
        // copies nothing).
        back: 1,
    };
    // SAFETY: both textures were checked to belong to the guard's device and
    // to share format and sample count, and the box lies inside both;
    // subresource 0 exists in every texture. The guard gives this thread
    // the context.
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
