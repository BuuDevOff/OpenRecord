//! The program's Direct3D 11 frames as a graphics card's encoder reads
//! them through Media Foundation (ADR-0330): the device the program is
//! composed on is handed to the encoder and each composed texture goes to
//! it as it is, with no copy to the CPU.

use std::sync::Arc;

use openrecord_application::ports::compositor::{CanvasFormat, FrameConverter};
use openrecord_compositor::D3d11Compositor;
use openrecord_encoding::media_foundation::{ComRef, TextureDevice, TextureFrames};
use openrecord_encoding::MediaFoundationBackend;
use openrecord_gpu::d3d11::{D3d11Device, PooledTexture, BACKEND};
use openrecord_media_core::{ColorSpace, GpuTextureHandle, PixelFormat, Timestamp, VideoFrame};

/// `backend`, its sessions reading the textures of `device`; reading CPU
/// frames when the device cannot be shared, which no device does.
pub(super) fn reading(
    backend: MediaFoundationBackend,
    device: &Arc<D3d11Device>,
) -> MediaFoundationBackend {
    match ComRef::new(device.device()) {
        Some(shared) => backend.reading_textures(TextureDevice::new(
            shared,
            BACKEND,
            Arc::new(DeviceFrames(Arc::clone(device))),
        )),
        None => backend,
    }
}

/// The frames of one device.
struct DeviceFrames(Arc<D3d11Device>);

impl TextureFrames for DeviceFrames {
    fn texture(&self, handle: &GpuTextureHandle) -> Result<ComRef, String> {
        let texture = PooledTexture::from_handle(handle, &self.0).map_err(|e| e.to_string())?;
        ComRef::new(texture.texture()).ok_or_else(|| "the texture cannot be shared".to_owned())
    }

    /// Drawn by the compositor, so that it is a texture like the
    /// program's.
    fn grey(&self, width: u32, height: u32) -> Result<VideoFrame, String> {
        let color_space = ColorSpace::BT709_SDR;
        let canvas = CanvasFormat {
            width,
            height,
            pixel_format: PixelFormat::Nv12,
            color_space,
        };
        let grey = VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 2,
            height: 2,
            stride: 8,
            data: Arc::from([128_u8; 16].as_slice()),
            color_space,
            pts: Timestamp::from_nanos(0),
        };
        D3d11Compositor::new(Arc::clone(&self.0), canvas)
            .and_then(|mut compositor| compositor.convert(&grey))
            .map_err(|error| error.to_string())
    }
}
