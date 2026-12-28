//! The kept uploads ([`KeptUploads`]) on the Direct3D 11 device, and what
//! its engines draw from them.

use openrecord_application::ports::compositor::CompositorError;
use openrecord_gpu::d3d11::{ContextGuard, D3d11Device, LayerDraw, PooledTexture, UploadSlot};
use openrecord_media_core::{PixelFormat, VideoFrame};

use crate::d3d11::{gpu_source, upload};
use crate::engine_params::layer_params;
use crate::kept_uploads::{Claimed, KeptUploads, Layers, Slot};

impl Slot for UploadSlot {
    type On<'a> = ContextGuard<'a>;

    fn fits(&self, size: (u32, u32), format: PixelFormat) -> bool {
        self.texture()
            .is_some_and(|texture| texture.size() == size && texture.pixel_format() == Some(format))
    }

    fn put(&mut self, on: &ContextGuard<'_>, frame: &VideoFrame) -> Result<(), CompositorError> {
        upload(self, on, frame).map(|_| ())
    }
}

impl KeptUploads<UploadSlot> {
    /// What the engine draws for the layers `geometries`: each source's
    /// texture (a GPU frame's own, or the one `claimed` for a CPU frame)
    /// and its parameters.
    pub(crate) fn draws<'a>(
        &'a self,
        device: &D3d11Device,
        sources: &'a [VideoFrame],
        claimed: &Claimed,
        geometries: &Layers,
    ) -> Result<Vec<LayerDraw<'a>>, CompositorError> {
        let mut draws = Vec::with_capacity(geometries.len());
        for (source, geometry) in geometries {
            let texture: &PooledTexture = match &sources[*source] {
                VideoFrame::Gpu { .. } => gpu_source(&sources[*source], device)?,
                VideoFrame::Cpu { .. } => self
                    .of(claimed, *source)
                    .and_then(UploadSlot::texture)
                    .ok_or_else(|| {
                    CompositorError::Unsupported("a CPU source was not uploaded".into())
                })?,
            };
            draws.push(LayerDraw {
                source: texture,
                params: layer_params(geometry),
            });
        }
        Ok(draws)
    }
}
