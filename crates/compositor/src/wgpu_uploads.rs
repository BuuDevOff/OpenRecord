//! The kept uploads ([`KeptUploads`]) on a Vulkan or Metal device, and what
//! its engine draws from them.

use openrecord_application::ports::compositor::CompositorError;
use openrecord_gpu::portable::{LayerDraw, SourceTexture, UploadSlot, WgpuDevice};
use openrecord_media_core::{PixelFormat, VideoFrame};

use crate::cpu_scene::RgbaImage;
use crate::engine_params::{gpu_error, layer_params};
use crate::kept_uploads::{Claimed, KeptUploads, Layers, Slot};
use crate::wgpu_effects::texture_of;

impl Slot for UploadSlot {
    type On<'a> = WgpuDevice;

    fn fits(&self, size: (u32, u32), format: PixelFormat) -> bool {
        self.texture()
            .is_some_and(|texture| texture.size() == size && texture.pixel_format() == format)
    }

    fn put(&mut self, on: &WgpuDevice, frame: &VideoFrame) -> Result<(), CompositorError> {
        upload(self, on, frame).map(|_| ())
    }
}

/// `frame`, a CPU frame, in the texture of `slot`.
pub(crate) fn upload<'a>(
    slot: &'a mut UploadSlot,
    device: &WgpuDevice,
    frame: &VideoFrame,
) -> Result<&'a SourceTexture, CompositorError> {
    check_on_cpu(frame)?;
    let image = RgbaImage::of(frame)?;
    slot.upload(
        device,
        (image.width, image.height),
        image.format,
        image.data,
        image.stride,
    )
    .map_err(gpu_error)
}

/// Only a CPU frame is uploaded.
fn check_on_cpu(frame: &VideoFrame) -> Result<(), CompositorError> {
    match frame {
        VideoFrame::Cpu { .. } => Ok(()),
        VideoFrame::Gpu { handle, .. } => Err(CompositorError::InvalidFrame(format!(
            "a \"{}\" texture; the Vulkan and Metal compositor reads CPU frames",
            handle.backend
        ))),
    }
}

impl KeptUploads<UploadSlot> {
    /// What the engine draws for the layers `geometries`, whose CPU sources
    /// were `claimed`. The others are textures effects of `device` gave.
    pub(crate) fn draws<'a>(
        &'a self,
        device: &WgpuDevice,
        sources: &'a [VideoFrame],
        claimed: &Claimed,
        geometries: &Layers,
    ) -> Result<Vec<LayerDraw<'a>>, CompositorError> {
        geometries
            .iter()
            .map(|(index, geometry)| {
                let source = match &sources[*index] {
                    frame @ VideoFrame::Gpu { .. } => texture_of(frame, device)?,
                    VideoFrame::Cpu { .. } => self
                        .of(claimed, *index)
                        .and_then(UploadSlot::texture)
                        .ok_or_else(|| {
                            CompositorError::Unsupported("a CPU source was not uploaded".into())
                        })?,
                };
                Ok(LayerDraw {
                    source,
                    params: layer_params(geometry),
                })
            })
            .collect()
    }
}
