//! CPU images as textures that shaders can read: still images, test
//! patterns, and CPU frames handed to the GPU compositor. The capture path
//! never uploads (ADR-0017).

use openrecord_media_core::PixelFormat;
use windows::Win32::Graphics::Direct3D11::D3D11_BIND_SHADER_RESOURCE;

use super::context::ContextGuard;
use super::pool::{dxgi_format, PooledTexture};
use super::readback::write_texture;
use crate::GpuError;

/// A new texture of the guard's device holding `data`: a BGRA8 or RGBA8
/// image of `width` × `height`, rows `stride` bytes apart. Shaders can read
/// it; it is not part of any pool.
pub fn upload_image(
    guard: &ContextGuard<'_>,
    width: u32,
    height: u32,
    format: PixelFormat,
    data: &[u8],
    stride: u32,
) -> Result<PooledTexture, GpuError> {
    let dxgi = image_format(format)?;
    let device = guard.device();
    let texture = device.create_texture(
        width,
        height,
        dxgi,
        D3D11_BIND_SHADER_RESOURCE.0.cast_unsigned(),
        0,
    )?;
    write_texture(guard, &texture, data, stride)?;
    Ok(PooledTexture::standalone(device, texture))
}

fn image_format(
    format: PixelFormat,
) -> Result<windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT, GpuError> {
    match format {
        PixelFormat::Bgra8 | PixelFormat::Rgba8 => dxgi_format(format)
            .ok_or_else(|| GpuError::Invalid(format!("no texture format for {format:?}"))),
        other => Err(GpuError::Invalid(format!(
            "only BGRA8 and RGBA8 images can be uploaded, not {other:?}"
        ))),
    }
}

/// One reusable upload texture: re-created only when the image size,
/// format or device changes.
#[derive(Debug, Default)]
pub struct UploadSlot {
    texture: Option<PooledTexture>,
}

impl UploadSlot {
    /// An empty slot.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The texture of the last upload, if any.
    #[must_use]
    pub fn texture(&self) -> Option<&PooledTexture> {
        self.texture.as_ref()
    }

    /// The slot's texture, holding `data` (see [`upload_image`]).
    pub fn upload(
        &mut self,
        guard: &ContextGuard<'_>,
        width: u32,
        height: u32,
        format: PixelFormat,
        data: &[u8],
        stride: u32,
    ) -> Result<&PooledTexture, GpuError> {
        let reusable = self.texture.as_ref().is_some_and(|texture| {
            texture.device_id() == guard.device().id()
                && texture.size() == (width, height)
                && texture.pixel_format() == Some(format)
        });
        if reusable {
            if let Some(texture) = &self.texture {
                write_texture(guard, texture.texture(), data, stride)?;
            }
        } else {
            self.texture = None;
            self.texture = Some(upload_image(guard, width, height, format, data, stride)?);
        }
        self.texture
            .as_ref()
            .ok_or_else(|| GpuError::Invalid("upload slot is empty".into()))
    }
}
