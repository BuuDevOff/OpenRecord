//! Source filters on the shared Direct3D 11 device (`TASK.md` 4.7): the
//! GPU passes of [`crate::filters`], from the constants the CPU reference
//! derives, so both compute the same thing.
//!
//! Input and output are `"d3d11"` GPU frames of the device, BGRA8 or
//! RGBA8 of straight alpha; a mask image may also be a CPU frame, which is
//! uploaded. Outputs come from a small pool per pixel format and size (a
//! pool holds one size, so sources of several sizes each keep their own);
//! a frame returns its texture to the pool when its last clone drops.

use std::sync::Arc;

use openrecord_application::ports::compositor::{CompositorError, LayerFilter};
use openrecord_gpu::d3d11::{
    dxgi_format, filter_output_bind_flags, ChromaKeyParams, ColorFilterParams, ContextGuard,
    D3d11Device, MaskParams, PooledTexture, SourceFilterEngine, TexturePool, TexturePoolConfig,
    UploadSlot,
};
use openrecord_media_core::{PixelFormat, VideoFrame};

use crate::d3d11::{gpu_error, gpu_source, upload};
use crate::filters::{
    image_mask_params, mask_image, ChromaKey, ChromaKeyConstants, ColorConstants, ColorCorrection,
    ImageMask, MaskChannel, MaskConstants,
};

/// Output textures kept per pixel format and size.
const POOL_CAPACITY: usize = 2;
/// Pools kept, one per pixel format and size; the least recently used
/// goes past this.
const MAX_POOLS: usize = 16;
/// Output textures of one format and size alive at once, in use or free.
/// A scene holds one per filtered GPU layer (both scenes, in a
/// transition) plus the one a chain is writing, so this bounds the
/// filtered GPU layers of one frame whose sources share a format and size
/// (ADR-0127).
pub const MAX_FILTER_OUTPUTS: usize = 64;

/// Color correction, chroma key and image mask on the Direct3D 11 device.
#[derive(Debug)]
pub struct D3d11SourceFilters {
    engine: SourceFilterEngine,
    /// Output pools by pixel format and size, created on first use, the
    /// most recently used last.
    pools: Vec<(PixelFormat, (u32, u32), TexturePool)>,
    /// Where a CPU mask image is uploaded.
    mask_upload: UploadSlot,
}

impl D3d11SourceFilters {
    /// The filters on `device`, compiling their shaders if needed.
    pub fn new(device: Arc<D3d11Device>) -> Result<Self, CompositorError> {
        Ok(Self {
            engine: SourceFilterEngine::new(device).map_err(gpu_error)?,
            pools: Vec::new(),
            mask_upload: UploadSlot::new(),
        })
    }

    /// The device the filters run on.
    #[must_use]
    pub fn device(&self) -> &Arc<D3d11Device> {
        self.engine.device()
    }

    /// `source` color-corrected, as [`crate::filters::color_correct`].
    pub fn color_correct(
        &mut self,
        correction: &ColorCorrection,
        source: &VideoFrame,
    ) -> Result<VideoFrame, CompositorError> {
        let params = color_params(&correction.constants()?);
        self.run(source, |engine, guard, input, output, _| {
            engine
                .color_correct(guard, &params, input, output)
                .map_err(gpu_error)
        })
    }

    /// `source` keyed, as [`crate::filters::chroma_key`].
    pub fn chroma_key(
        &mut self,
        key: &ChromaKey,
        source: &VideoFrame,
    ) -> Result<VideoFrame, CompositorError> {
        let params = chroma_key_params(&key.constants()?);
        self.run(source, |engine, guard, input, output, _| {
            engine
                .chroma_key(guard, &params, input, output)
                .map_err(gpu_error)
        })
    }

    /// `source` masked by `mask`, a BGRA8 or RGBA8 frame of any size, as
    /// [`crate::filters::image_mask`]: a GPU frame of the same device, or
    /// a CPU frame, which is uploaded first.
    pub fn image_mask(
        &mut self,
        params: &ImageMask,
        source: &VideoFrame,
        mask: &VideoFrame,
    ) -> Result<VideoFrame, CompositorError> {
        let device = Arc::clone(self.engine.device());
        if let VideoFrame::Gpu { .. } = mask {
            gpu_source(mask, &device)?;
        }
        let source_size = gpu_source(source, &device)?.size();
        let constants = params.constants(source_size, mask.size())?;
        let params = mask_params(&constants);
        self.run(source, |engine, guard, input, output, mask_upload| {
            let texture = match mask {
                VideoFrame::Gpu { .. } => gpu_source(mask, &device)?,
                VideoFrame::Cpu { .. } => upload(mask_upload, guard, mask)?,
            };
            engine
                .image_mask(guard, &params, input, texture, output)
                .map_err(gpu_error)
        })
    }

    /// `source`, a GPU frame of the device, through `filter` (ADR-0127): an
    /// image mask reads its image, a GPU frame of the device or a CPU
    /// frame, from `sources`.
    pub fn apply(
        &mut self,
        filter: &LayerFilter,
        source: &VideoFrame,
        sources: &[VideoFrame],
    ) -> Result<VideoFrame, CompositorError> {
        match *filter {
            LayerFilter::ColorCorrection(correction) => {
                self.color_correct(&correction.into(), source)
            }
            LayerFilter::ChromaKey(key) => self.chroma_key(&key.into(), source),
            LayerFilter::ImageMask {
                mask,
                channel,
                invert,
            } => self.image_mask(
                &image_mask_params(channel, invert),
                source,
                mask_image(sources, mask)?,
            ),
        }
    }

    /// Run `pass` from the texture of `source` into a pooled texture and
    /// wrap the result as a frame like `source`. The pass may upload a
    /// mask into the slot it is given.
    fn run(
        &mut self,
        source: &VideoFrame,
        pass: impl FnOnce(
            &SourceFilterEngine,
            &ContextGuard<'_>,
            &PooledTexture,
            &PooledTexture,
            &mut UploadSlot,
        ) -> Result<(), CompositorError>,
    ) -> Result<VideoFrame, CompositorError> {
        let device = Arc::clone(self.engine.device());
        let input = gpu_source(source, &device)?;
        let VideoFrame::Gpu {
            format,
            width,
            height,
            color_space,
            pts,
            ..
        } = source
        else {
            unreachable!("gpu_source accepts GPU frames only");
        };
        if !matches!(format, PixelFormat::Bgra8 | PixelFormat::Rgba8) {
            return Err(CompositorError::Unsupported(format!(
                "filters take BGRA8 or RGBA8 frames, not {format:?}"
            )));
        }
        let key = (*format, (*width, *height));
        if let Some(found) = self
            .pools
            .iter()
            .position(|(f, size, _)| (*f, *size) == key)
        {
            let entry = self.pools.remove(found);
            self.pools.push(entry);
        } else {
            let config = TexturePoolConfig {
                format: dxgi_format(*format).ok_or_else(|| {
                    CompositorError::Unsupported(format!("no texture format for {format:?}"))
                })?,
                bind_flags: filter_output_bind_flags(),
                misc_flags: 0,
                capacity: POOL_CAPACITY,
                max_textures: MAX_FILTER_OUTPUTS,
            };
            let pool = TexturePool::new(Arc::clone(&device), config).map_err(gpu_error)?;
            if self.pools.len() >= MAX_POOLS {
                self.pools.remove(0);
            }
            self.pools.push((key.0, key.1, pool));
        }
        let Some((_, _, pool)) = self.pools.last() else {
            unreachable!("pushed above");
        };
        let output = pool.acquire(*width, *height).map_err(gpu_error)?;
        {
            let guard = device.lock_context();
            pass(&self.engine, &guard, input, &output, &mut self.mask_upload)?;
        }
        Ok(VideoFrame::Gpu {
            format: *format,
            width: *width,
            height: *height,
            handle: output.into_handle(),
            color_space: *color_space,
            pts: *pts,
        })
    }
}

fn color_params(c: &ColorConstants) -> ColorFilterParams {
    let row = |r: [f32; 3]| [r[0], r[1], r[2], 0.0];
    ColorFilterParams {
        matrix: [row(c.matrix[0]), row(c.matrix[1]), row(c.matrix[2])],
        inverse_gamma: c.inverse_gamma,
        apply_gamma: u32::from(c.apply_gamma),
        contrast: c.contrast,
        brightness: c.brightness,
    }
}

fn chroma_key_params(k: &ChromaKeyConstants) -> ChromaKeyParams {
    ChromaKeyParams {
        luma: [k.luma[0], k.luma[1], k.luma[2], 0.0],
        to_chroma: k.to_chroma,
        from_chroma: k.from_chroma,
        key_chroma: k.key_chroma,
        spill_direction: k.spill_direction,
        similarity: k.similarity,
        inverse_smoothness: k.inverse_smoothness,
        spill: k.spill,
        inverse_green: k.inverse_green,
    }
}

fn mask_params(m: &MaskConstants) -> MaskParams {
    MaskParams {
        luma: [m.luma[0], m.luma[1], m.luma[2], 0.0],
        channel: match m.channel {
            MaskChannel::Alpha => 0,
            MaskChannel::Luma => 1,
        },
        invert: u32::from(m.invert),
        source_size: m.source_size,
        mask_size: m.mask_size,
        unused: [0; 2],
    }
}
