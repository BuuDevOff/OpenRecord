//! Source filters on the shared Direct3D 11 device (`TASK.md` 4.7): the
//! GPU passes of [`crate::filters`], from the constants the CPU reference
//! derives, so both compute the same thing.
//!
//! Input and output are `"d3d11"` GPU frames of the device, BGRA8 or
//! RGBA8 of straight alpha; a mask image may also be a CPU frame, which is
//! uploaded once and kept while scenes use it. Outputs come from a small
//! pool per pixel format and size (a pool holds one size, so sources of
//! several sizes each keep their own); a frame returns its texture to the
//! pool when its last clone drops.

use std::sync::Arc;

use openrecord_application::ports::compositor::{CompositorError, Crop, LayerFilter};
use openrecord_gpu::d3d11::{
    dxgi_format, filter_output_bind_flags, write_texture, BackdropParams, ChromaKeyParams,
    ColorFilterParams, ContextGuard, D3d11Device, MaskParams, PooledTexture, SourceFilterEngine,
    TexturePool, TexturePoolConfig, UploadSlot, BACKEND,
};
use openrecord_media_core::{GpuTextureHandle, PixelFormat, VideoFrame};

use crate::cpu_scene::RgbaImage;
use crate::d3d11::{gpu_source, upload};
use crate::d3d11_effects::Effects;
use crate::engine_params::gpu_error;
use crate::filters::{
    image_mask_params, mask_image, BackdropConstants, ChromaKey, ChromaKeyConstants,
    ColorConstants, ColorCorrection, ImageMask, MaskChannel, MaskConstants, BACKDROP_WEIGHTS,
};
use crate::kept_uploads::FrameKey;
use crate::stills::{Stills, CALLS_A_FRAME};

/// Output textures kept per pixel format and size.
const POOL_CAPACITY: usize = 2;
/// Pools kept, one per pixel format and size. Past this the one used longest
/// ago goes.
const MAX_POOLS: usize = 128;
/// Bytes of the output textures no recent call used, at most: a window
/// dragged through a hundred sizes, or the room of an effect drawn wider,
/// does not fill the card.
const MAX_IDLE_BYTES: u64 = 64 << 20;
/// Scenes filtered without a mask image or an output pool before its
/// textures are released: a second or two, so that a window going between
/// two sizes does not make them again and again, nor one drawn from its
/// kept copy (ADR-0429) upload its mask again at each of its frames.
const KEPT_TEXTURE_CALLS: u64 = 120;
/// Output textures of one format and size alive at once, in use or free.
/// A scene holds one per filtered GPU layer (both scenes, in a
/// transition) plus the one a chain is writing, so this bounds the
/// filtered GPU layers of one frame whose sources share a format and size
/// (ADR-0127).
pub const MAX_FILTER_OUTPUTS: usize = 64;

/// Color correction, chroma key and image mask on the Direct3D 11 device.
#[derive(Debug)]
pub struct D3d11SourceFilters {
    pub(crate) engine: SourceFilterEngine,
    pub(crate) pools: OutputPools,
    /// The CPU mask images on the device.
    pub(crate) masks: MaskUploads,
    /// The CPU sources drawn on the card at the last calls.
    stills: Stills,
    pub(crate) effects: Effects,
}

/// The textures the filters hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FilterTextures {
    /// How many there are, lent or free, and pictures uploaded.
    pub count: usize,
    /// Their bytes.
    pub bytes: u64,
    /// How many were made so far for sizes still in use.
    pub made: u64,
}

/// Output pools, created on first use, the most recently used last.
#[derive(Debug, Default)]
pub(crate) struct OutputPools(Vec<OutputPool>);

/// The output textures of one pixel format and size.
#[derive(Debug)]
struct OutputPool {
    key: (PixelFormat, (u32, u32)),
    textures: TexturePool,
    /// The call that last took one.
    used: u64,
}

/// Mask images uploaded and kept: past this, the least recently used
/// gives its place.
const MAX_KEPT_MASKS: usize = 16;

/// CPU mask images on the device: one drawn again is not uploaded again.
#[derive(Default)]
pub(crate) struct MaskUploads {
    /// Scenes filtered so far ([`D3d11SourceFilters::next_call`]).
    call: u64,
    /// The least recently used first.
    kept: Vec<KeptMask>,
}

struct KeptMask {
    slot: UploadSlot,
    /// The image it holds.
    frame: FrameKey,
    /// The call that last used it.
    used: u64,
}

impl std::fmt::Debug for MaskUploads {
    // Frames would print their pixels: counts only.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MaskUploads")
            .field("call", &self.call)
            .field("kept", &self.kept.len())
            .finish()
    }
}

impl MaskUploads {
    /// The texture holding `mask`, a CPU frame, uploaded unless it is kept.
    pub(crate) fn texture(
        &mut self,
        guard: &ContextGuard<'_>,
        mask: &VideoFrame,
    ) -> Result<&PooledTexture, CompositorError> {
        let wanted = FrameKey::of(mask)
            .ok_or_else(|| CompositorError::Unsupported("a CPU mask image is needed".into()))?;
        let held = self.kept.iter().position(|kept| kept.frame.same(&wanted));
        let kept = if let Some(held) = held {
            KeptMask {
                used: self.call,
                ..self.kept.remove(held)
            }
        } else {
            let mut slot = if self.kept.len() >= MAX_KEPT_MASKS {
                self.kept.remove(0).slot
            } else {
                UploadSlot::new()
            };
            upload(&mut slot, guard, mask)?;
            KeptMask {
                slot,
                frame: wanted,
                used: self.call,
            }
        };
        self.kept.push(kept);
        self.kept
            .last()
            .and_then(|kept| kept.slot.texture())
            .ok_or_else(|| CompositorError::Unsupported("a mask image was not uploaded".into()))
    }
}

impl D3d11SourceFilters {
    /// The filters on `device`, compiling their shaders if needed.
    pub fn new(device: Arc<D3d11Device>) -> Result<Self, CompositorError> {
        Ok(Self {
            engine: SourceFilterEngine::new(device).map_err(gpu_error)?,
            pools: OutputPools::default(),
            masks: MaskUploads::default(),
            stills: Stills::default(),
            effects: Effects::default(),
        })
    }

    /// Another scene is filtered: the mask images no scene has used for a
    /// while are let go, and so are the output textures of a size no source
    /// has had. A frame still held keeps its texture.
    pub(crate) fn next_call(&mut self) {
        self.masks.call += 1;
        let call = self.masks.call;
        self.masks
            .kept
            .retain(|kept| call - kept.used <= KEPT_TEXTURE_CALLS);
        self.pools
            .0
            .retain(|pool| call - pool.used <= KEPT_TEXTURE_CALLS);
        self.stills.next_call(call);
        self.effects.next_call(call, KEPT_TEXTURE_CALLS);
    }

    /// Scenes filtered so far.
    pub(crate) fn call(&self) -> u64 {
        self.masks.call
    }

    /// The textures held now, those of frames given and not dropped
    /// included.
    #[must_use]
    pub fn textures(&self) -> FilterTextures {
        let mut all = FilterTextures::default();
        for pool in &self.pools.0 {
            let stats = pool.textures.stats();
            all.count += stats.free + stats.in_use;
            all.bytes += pool.bytes(stats.free + stats.in_use);
            all.made += stats.created;
        }
        for kept in &self.masks.kept {
            let size = kept.slot.texture().map_or((0, 0), PooledTexture::size);
            all.count += 1;
            all.bytes += bytes_of(size);
        }
        all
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
        self.run(source, |engine, guard, input, output, masks| {
            let texture = match mask {
                VideoFrame::Gpu { .. } => gpu_source(mask, &device)?,
                VideoFrame::Cpu { .. } => masks.texture(guard, mask)?,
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
            LayerFilter::Backdrop { crop } => self.backdrop(crop, source),
            LayerFilter::Effect(ref effect) => self.effect(effect, source, sources),
        }
    }

    /// `source` on the device: itself, or a CPU frame uploaded.
    pub(crate) fn on_the_card(
        &mut self,
        source: &VideoFrame,
    ) -> Result<VideoFrame, CompositorError> {
        if let VideoFrame::Gpu { .. } = source {
            return Ok(source.clone());
        }
        let call = self.call();
        let device = self.engine.device();
        let pools = &mut self.pools;
        self.stills.texture(source, call, || {
            let image = RgbaImage::of(source)?;
            let size = (image.width, image.height);
            let output = pools.acquire(device, call, image.format, size)?;
            let guard = device.lock_context();
            write_texture(&guard, output.texture(), image.data, image.stride).map_err(gpu_error)?;
            Ok(filtered_frame(source, image.format, Arc::new(output)))
        })
    }

    /// The blurred background of `crop` of `source`, as
    /// [`crate::filters::backdrop`]: a smaller frame.
    pub fn backdrop(
        &mut self,
        crop: Option<Crop>,
        source: &VideoFrame,
    ) -> Result<VideoFrame, CompositorError> {
        let device = Arc::clone(self.engine.device());
        let input = gpu_source(source, &device)?;
        let constants = BackdropConstants::new(crop, input.size())?;
        let params = backdrop_params(&constants);
        let format = filtered_format(source)?;
        let size = (constants.cells[0], constants.cells[1]);
        let output = self.output(format, size)?;
        let between = self.output(format, size)?;
        {
            let guard = device.lock_context();
            for (step, from, to) in [
                ([0, 0], input, &output),
                ([1, 0], &output, &between),
                ([0, 1], &between, &output),
            ] {
                self.engine
                    .backdrop(&guard, &BackdropParams { step, ..params }, from, to)
                    .map_err(gpu_error)?;
            }
        }
        Ok(filtered_frame(source, format, Arc::new(output)))
    }

    /// Run `pass` from the texture of `source` into a pooled texture and
    /// wrap the result as a frame like `source`. The pass takes its mask
    /// from the uploads it is given.
    fn run(
        &mut self,
        source: &VideoFrame,
        pass: impl FnOnce(
            &SourceFilterEngine,
            &ContextGuard<'_>,
            &PooledTexture,
            &PooledTexture,
            &mut MaskUploads,
        ) -> Result<(), CompositorError>,
    ) -> Result<VideoFrame, CompositorError> {
        let device = Arc::clone(self.engine.device());
        let input = gpu_source(source, &device)?;
        let format = filtered_format(source)?;
        let output = self.output(format, source.size())?;
        {
            let guard = device.lock_context();
            pass(&self.engine, &guard, input, &output, &mut self.masks)?;
        }
        Ok(filtered_frame(source, format, Arc::new(output)))
    }

    /// A free output texture of `format` and `size`, from their pool.
    fn output(
        &mut self,
        format: PixelFormat,
        size: (u32, u32),
    ) -> Result<PooledTexture, CompositorError> {
        let call = self.call();
        self.pools.acquire(self.engine.device(), call, format, size)
    }
}

fn bytes_of((width, height): (u32, u32)) -> u64 {
    u64::from(width) * u64::from(height) * 4
}

impl OutputPool {
    /// The bytes of `count` of its textures.
    fn bytes(&self, count: usize) -> u64 {
        bytes_of(self.key.1) * count as u64
    }
}

impl OutputPools {
    /// A free texture of `format` and `size` for `call`, from their pool.
    pub(crate) fn acquire(
        &mut self,
        device: &Arc<D3d11Device>,
        call: u64,
        format: PixelFormat,
        size: (u32, u32),
    ) -> Result<PooledTexture, CompositorError> {
        let key = (format, size);
        if let Some(found) = self.0.iter().position(|pool| pool.key == key) {
            // Moved to the end: the first is the one used longest ago.
            self.0[found..].rotate_left(1);
        } else {
            let config = TexturePoolConfig {
                format: dxgi_format(format).ok_or_else(|| {
                    CompositorError::Unsupported(format!("no texture format for {format:?}"))
                })?,
                bind_flags: filter_output_bind_flags(),
                misc_flags: 0,
                capacity: POOL_CAPACITY,
                max_textures: MAX_FILTER_OUTPUTS,
            };
            let pool = TexturePool::new(Arc::clone(device), config).map_err(gpu_error)?;
            self.make_place(call);
            self.0.push(OutputPool {
                key,
                textures: pool,
                used: 0,
            });
        }
        let Some(pool) = self.0.last_mut() else {
            unreachable!("pushed above");
        };
        pool.used = call;
        pool.textures.acquire(size.0, size.1).map_err(gpu_error)
    }

    /// Let go of the pools no recent call used, the oldest first, while they
    /// hold more than [`MAX_IDLE_BYTES`]. Those of the frame being drawn
    /// stay, however many sizes its effects have.
    fn make_place(&mut self, call: u64) {
        let idle = |pool: &OutputPool| pool.used + CALLS_A_FRAME < call;
        let mut bytes: u64 = self
            .0
            .iter()
            .filter(|pool| idle(pool))
            .map(|pool| pool.bytes(pool.textures.stats().free))
            .sum();
        while let Some(oldest) = self.0.first() {
            let too_many = self.0.len() >= MAX_POOLS;
            if !too_many && (bytes <= MAX_IDLE_BYTES || !idle(oldest)) {
                break;
            }
            bytes = bytes.saturating_sub(oldest.bytes(oldest.textures.stats().free));
            self.0.remove(0);
        }
    }
}

/// The pixel format of `source`, if the filters take it.
pub(crate) fn filtered_format(source: &VideoFrame) -> Result<PixelFormat, CompositorError> {
    match source.format() {
        format @ (PixelFormat::Bgra8 | PixelFormat::Rgba8) => Ok(format),
        format => Err(CompositorError::Unsupported(format!(
            "filters take BGRA8 or RGBA8 frames, not {format:?}"
        ))),
    }
}

/// `output`, of `format`, as a frame of `source`'s moment.
pub(crate) fn filtered_frame(
    source: &VideoFrame,
    format: PixelFormat,
    output: Arc<PooledTexture>,
) -> VideoFrame {
    let (width, height) = output.size();
    VideoFrame::Gpu {
        format,
        width,
        height,
        handle: GpuTextureHandle::new(BACKEND, output),
        color_space: source.color_space(),
        pts: source.pts(),
    }
}

fn backdrop_params(b: &BackdropConstants) -> BackdropParams {
    let mut weights = [0; 8];
    weights[..BACKDROP_WEIGHTS.len()].copy_from_slice(&BACKDROP_WEIGHTS);
    BackdropParams {
        origin: b.origin,
        part: b.part,
        cells: b.cells,
        step: [0, 0],
        weights,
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

#[cfg(test)]
mod tests {
    use openrecord_gpu::d3d11::{read_texture, upload_image, AdapterPreference};
    use openrecord_media_core::{ColorSpace, Timestamp};

    use super::*;

    /// A grey source of `width` × 4 on `device`.
    fn source(device: &Arc<D3d11Device>, width: u32) -> VideoFrame {
        let grey = vec![90_u8; width as usize * 16];
        let texture = upload_image(
            &device.lock_context(),
            width,
            4,
            PixelFormat::Bgra8,
            &grey,
            width * 4,
        )
        .expect("an upload");
        VideoFrame::Gpu {
            format: PixelFormat::Bgra8,
            width,
            height: 4,
            handle: texture.into_handle(),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(0),
        }
    }

    #[test]
    fn textures_of_a_size_no_longer_filtered_are_released_on_warp() {
        let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP");
        let mut filters = D3d11SourceFilters::new(Arc::clone(&device)).expect("filters");
        let bright = ColorCorrection {
            brightness: 0.2,
            ..ColorCorrection::default()
        };
        let pixels = |frame: &VideoFrame| {
            let texture = gpu_source(frame, &device).unwrap();
            let guard = device.lock_context();
            read_texture(&guard, texture.texture()).unwrap().data
        };
        // A window dragged through ten sizes.
        let sources: Vec<_> = (1..=10).map(|n| source(&device, n * 4)).collect();
        for source in &sources {
            filters.next_call();
            filters.color_correct(&bright, source).unwrap();
        }
        assert_eq!(filters.pools.0.len(), 10);
        let held = filters.color_correct(&bright, &sources[0]).unwrap();
        let before = pixels(&held);
        // Then it stays at the last one.
        for _ in 0..KEPT_TEXTURE_CALLS {
            filters.next_call();
            filters.color_correct(&bright, &sources[9]).unwrap();
        }
        assert!(filters.pools.0.len() > 1, "not before a while");
        filters.next_call();
        filters.color_correct(&bright, &sources[9]).unwrap();
        assert_eq!(filters.pools.0.len(), 1);
        // A frame still held keeps its picture, and its size comes back.
        assert_eq!(pixels(&held), before);
        let again = filters.color_correct(&bright, &sources[0]).unwrap();
        assert_eq!(pixels(&again), before);
    }
}
