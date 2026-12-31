//! Sources in the card's memory: CPU frames uploaded into textures the
//! passes read.

use std::fmt;
use std::time::Instant;

use openrecord_media_core::PixelFormat;

use super::device::{DeviceId, WgpuDevice};
use crate::GpuError;

/// Bytes of a BGRA8 or RGBA8 pixel.
const PIXEL: u32 = 4;

/// A BGRA8 or RGBA8 picture on a device, which its passes draw.
pub struct SourceTexture {
    device: DeviceId,
    texture: wgpu::Texture,
    /// The texture as the passes bind it.
    group: wgpu::BindGroup,
    format: PixelFormat,
}

impl fmt::Debug for SourceTexture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SourceTexture")
            .field("device", &self.device)
            .field("size", &self.size())
            .field("format", &self.format)
            .finish_non_exhaustive()
    }
}

impl SourceTexture {
    /// An empty texture for `size` pixels of `format`.
    fn new(device: &WgpuDevice, size: (u32, u32), format: PixelFormat) -> Result<Self, GpuError> {
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
        Self::with_usage(device, size, format, usage)
    }

    /// An empty texture that passes also draw into and that can be read
    /// back.
    pub(super) fn drawable(
        device: &WgpuDevice,
        size: (u32, u32),
        format: PixelFormat,
    ) -> Result<Self, GpuError> {
        let usage = wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::RENDER_ATTACHMENT;
        Self::with_usage(device, size, format, usage)
    }

    fn with_usage(
        device: &WgpuDevice,
        size: (u32, u32),
        format: PixelFormat,
        usage: wgpu::TextureUsages,
    ) -> Result<Self, GpuError> {
        let texture_format = match format {
            PixelFormat::Bgra8 => wgpu::TextureFormat::Bgra8Unorm,
            PixelFormat::Rgba8 => wgpu::TextureFormat::Rgba8Unorm,
            other => {
                return Err(GpuError::Invalid(format!(
                    "a source is BGRA8 or RGBA8, not {other:?}"
                )))
            }
        };
        let passes = device.passes()?;
        device.checked("making a source texture", || {
            let texture = device.device().create_texture(&wgpu::TextureDescriptor {
                label: Some("source"),
                size: extent(size),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: texture_format,
                usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let group = passes.source_group(device.device(), &texture);
            Self {
                device: device.id(),
                texture,
                group,
                format,
            }
        })
    }

    /// `(width, height)` in pixels.
    #[must_use]
    pub fn size(&self) -> (u32, u32) {
        (self.texture.width(), self.texture.height())
    }

    /// The device it belongs to.
    #[must_use]
    pub fn device_id(&self) -> DeviceId {
        self.device
    }

    /// Its pixel format.
    #[must_use]
    pub fn pixel_format(&self) -> PixelFormat {
        self.format
    }

    pub(super) fn texture(&self) -> &wgpu::Texture {
        &self.texture
    }

    pub(super) fn view(&self) -> wgpu::TextureView {
        self.texture
            .create_view(&wgpu::TextureViewDescriptor::default())
    }

    /// Replace its pixels with `data`, rows of `stride` bytes.
    ///
    /// # Errors
    ///
    /// Rows that do not fill it, or the device's.
    pub fn write(&self, device: &WgpuDevice, data: &[u8], stride: u32) -> Result<(), GpuError> {
        let (width, height) = self.size();
        let row = u64::from(width) * u64::from(PIXEL);
        let needed = u64::from(stride) * u64::from(height.saturating_sub(1)) + row;
        if width == 0 || height == 0 || u64::from(stride) < row || (data.len() as u64) < needed {
            return Err(GpuError::Invalid(format!(
                "a {width}x{height} picture with rows of {stride} bytes does not fit {} bytes",
                data.len()
            )));
        }
        let started = Instant::now();
        device.checked("uploading a source", || {
            device.queue().write_texture(
                self.texture.as_image_copy(),
                data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
                extent((width, height)),
            );
        })?;
        device
            .transfer_counters()
            .record_upload(row * u64::from(height), started.elapsed());
        Ok(())
    }

    pub(super) fn group(&self) -> &wgpu::BindGroup {
        &self.group
    }
}

fn extent((width, height): (u32, u32)) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    }
}

/// A texture that CPU frames are uploaded into, one after the other, made
/// again only when their size or format changes.
#[derive(Debug, Default)]
pub struct UploadSlot {
    texture: Option<SourceTexture>,
}

impl UploadSlot {
    /// A slot holding nothing.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The texture of the last upload.
    #[must_use]
    pub fn texture(&self) -> Option<&SourceTexture> {
        self.texture.as_ref()
    }

    /// Upload `size` pixels of `format` (BGRA8 or RGBA8), rows of `stride`
    /// bytes in `data`, to `device`. What was drawn from the slot before
    /// keeps the pixels it was drawn with.
    pub fn upload(
        &mut self,
        device: &WgpuDevice,
        (width, height): (u32, u32),
        format: PixelFormat,
        data: &[u8],
        stride: u32,
    ) -> Result<&SourceTexture, GpuError> {
        let kept = self.texture.take().filter(|kept| {
            kept.device == device.id() && kept.size() == (width, height) && kept.format == format
        });
        let texture = match kept {
            Some(kept) => kept,
            None => SourceTexture::new(device, (width, height), format)?,
        };
        texture.write(device, data, stride)?;
        Ok(self.texture.insert(texture))
    }
}
