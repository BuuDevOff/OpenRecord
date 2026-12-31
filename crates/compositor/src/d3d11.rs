//! Direct3D 11 compositor (ADR-0017): renders captured textures, or
//! uploaded CPU frames, into NV12 textures of the shared device for the
//! hardware encoder, without leaving the GPU.
//!
//! The passes themselves are in `openrecord_gpu::d3d11::ComposeEngine`;
//! this module chooses the geometry (with the same functions as the CPU
//! compositors), manages the NV12 output pool and maps errors to the
//! compositor port.

use std::sync::Arc;

use openrecord_application::ports::compositor::{
    CanvasFormat, CompositorError, FrameConverter, LayerFilter as SourceFilter, SceneComposer,
};
use openrecord_application::services::recording::CANVAS_QUEUE_CAPACITY;
use openrecord_gpu::d3d11::{
    ComposeEngine, D3d11Device, GpuPassTimes, PoolStats, PooledTexture, TexturePool,
    TexturePoolConfig, UploadSlot, BACKEND,
};
use openrecord_media_core::{FrameStorage, PixelFormat, Timestamp, VideoFrame};

use crate::blend::LayerBlend;
use crate::cpu::canvas_coefficients;
use crate::cpu_scene::RgbaImage;
use crate::d3d11_filters::{D3d11SourceFilters, FilterTextures};
use crate::effect_room::within;
use crate::engine_params::{check_source_format, fit_placement, gpu_error, visible_layers};
use crate::filters::{has_effect, mask_image, FilterCache};
use crate::kept_uploads::KeptUploads;
use crate::scene::{LayerGeometry, Scene};
use crate::transition::{MixParams, TransitionKind};

/// NV12 output textures kept for reuse: the canvas-to-encoder queue, the
/// canvas's last frame (repeated while the source is idle), two frames
/// inside the encoder, one being rendered and one spare (ADR-0017).
pub const DEFAULT_OUTPUT_TEXTURES: usize = CANVAS_QUEUE_CAPACITY + 1 + 2 + 1 + 1;

/// Most NV12 output textures alive at once. When every one is still held
/// downstream, rendering fails: the recording stops rather than wait.
pub const MAX_OUTPUT_TEXTURES: usize = 16;

/// Timestamp-query sets in flight when GPU timing is on.
const TIMING_DEPTH: usize = 16;

/// [`FrameConverter`] and scene compositor on a shared Direct3D 11 device.
///
/// - Input: `"d3d11"` GPU frames of the same device (BGRA8 or RGBA8, as
///   capture delivers them), or CPU BGRA8/RGBA8 frames, which are uploaded.
/// - Output: `VideoFrame::Gpu` NV12 textures of the canvas size, from a
///   pool, in the canvas color space (limited or full range, BT.709 or
///   BT.601).
/// - [`convert`](FrameConverter::convert) is bit-exact with
///   [`CpuConverter`](crate::CpuConverter);
///   [`compose`](Self::compose) matches
///   [`CpuSceneCompositor`](crate::CpuSceneCompositor) within the
///   tolerance stated in ADR-0017.
#[derive(Debug)]
pub struct D3d11Compositor {
    canvas: CanvasFormat,
    engine: ComposeEngine,
    output: TexturePool,
    /// Upload textures of the CPU sources of the last scene: a frame drawn
    /// again is not uploaded again.
    uploads: KeptUploads<UploadSlot>,
    /// The upload texture of a CPU frame converted.
    fit_upload: UploadSlot,
    /// Source filters on the device, created when a GPU source is first
    /// filtered (ADR-0127).
    filters: Option<D3d11SourceFilters>,
    /// Filtered copies of the sources of the last calls: a source met
    /// again is not filtered again (ADR-0198).
    filtered: FilterCache,
}

impl D3d11Compositor {
    /// A compositor rendering `canvas` (NV12, even size, limited or full range,
    /// BT.709 or BT.601) on `device`, with the default output pool.
    pub fn new(device: Arc<D3d11Device>, canvas: CanvasFormat) -> Result<Self, CompositorError> {
        Self::with_output_textures(device, canvas, DEFAULT_OUTPUT_TEXTURES, MAX_OUTPUT_TEXTURES)
    }

    /// As [`new`](Self::new), keeping `capacity` output textures for reuse
    /// and allowing at most `max` alive.
    pub fn with_output_textures(
        device: Arc<D3d11Device>,
        canvas: CanvasFormat,
        capacity: usize,
        max: usize,
    ) -> Result<Self, CompositorError> {
        let coefficients = canvas_coefficients(&canvas, "the Direct3D 11 compositor")?;
        if canvas.pixel_format != PixelFormat::Nv12 {
            return Err(CompositorError::Unsupported(format!(
                "the Direct3D 11 compositor renders NV12, not {:?}",
                canvas.pixel_format
            )));
        }
        let output = TexturePool::new(
            Arc::clone(&device),
            TexturePoolConfig::nv12_render_target(capacity, max),
        )
        .map_err(gpu_error)?;
        let engine = ComposeEngine::new(device, canvas.width, canvas.height, coefficients.into())
            .map_err(gpu_error)?;
        Ok(Self {
            canvas,
            engine,
            output,
            uploads: KeptUploads::default(),
            fit_upload: UploadSlot::new(),
            filters: None,
            filtered: FilterCache::default(),
        })
    }

    /// The device the compositor renders with.
    #[must_use]
    pub fn device(&self) -> &Arc<D3d11Device> {
        self.engine.device()
    }

    /// Counters of the NV12 output pool.
    #[must_use]
    pub fn output_stats(&self) -> PoolStats {
        self.output.stats()
    }

    /// The textures its filters hold.
    #[must_use]
    pub fn filter_textures(&self) -> FilterTextures {
        self.filters
            .as_ref()
            .map_or_else(FilterTextures::default, D3d11SourceFilters::textures)
    }

    /// Time the composite and NV12 conversion halves of every following
    /// frame on the GPU (timestamp queries, read without waiting).
    pub fn enable_gpu_timing(&mut self) -> Result<(), CompositorError> {
        self.engine.enable_timing(TIMING_DEPTH).map_err(gpu_error)
    }

    /// GPU times of frames that finished. With `wait`, blocks until every
    /// submitted frame has finished: for measurements only.
    pub fn gpu_times(&mut self, wait: bool) -> Result<GpuPassTimes, CompositorError> {
        let device = Arc::clone(self.engine.device());
        let guard = device.lock_context();
        if wait {
            self.engine.wait_timing(&guard)
        } else {
            self.engine.poll_timing(&guard)
        }
        .map_err(gpu_error)
    }

    /// Render `scene`, whose layers name `sources` by index, into an NV12
    /// texture stamped `pts`. Sources are `"d3d11"` GPU frames of this
    /// device or CPU frames, in BGRA8 or RGBA8.
    pub fn compose(
        &mut self,
        scene: &Scene,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        let geometries = self.geometries(scene, sources)?;
        let output = self.acquire_output()?;
        let device = Arc::clone(self.engine.device());
        let guard = device.lock_context();
        let claimed = self.uploads.claim(&guard, sources, &[&geometries])?;
        let draws = self
            .uploads
            .draws(&device, sources, &claimed, &geometries)?;
        self.engine
            .compose(&guard, scene.background, &draws, &output)
            .map_err(gpu_error)?;
        drop(guard);
        self.uploads.release_unclaimed();
        Ok(self.publish(output, pts))
    }

    /// [`compose`](Self::compose) with every layer's source passed through
    /// its chain of `filters` first, one chain per layer of `scene` in
    /// order, or none at all (ADR-0127), as
    /// [`filter_scene`](Self::filter_scene) applies them. Matches
    /// [`CpuSceneCompositor::compose_filtered`](crate::CpuSceneCompositor::compose_filtered)
    /// within the tolerance of ADR-0017.
    pub fn compose_filtered(
        &mut self,
        scene: &Scene,
        filters: &[Vec<SourceFilter>],
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        let (scene, sources) = self.filter_scene(scene, filters, sources)?;
        self.compose(&scene, &sources, pts)
    }

    /// `scene` with every layer that has a chain in `filters` pointed at a
    /// filtered copy of its source, appended to the sources, as
    /// [`crate::filters::filter_scene`] does on the CPU (ADR-0127). A GPU
    /// source is filtered on this device; its image masks may be GPU
    /// frames of the device or CPU frames. A CPU source is filtered by the
    /// CPU reference, so its image masks must be CPU frames. Call it on
    /// both scenes of a transition, the second time on the first call's
    /// sources, then [`compose_transition`](Self::compose_transition).
    ///
    /// The copies are kept as the preview keeps them (ADR-0198): a still
    /// image is filtered once, a capture once for each of its frames,
    /// however many scenes are drawn.
    ///
    /// # Errors
    ///
    /// A chain count that is neither zero nor the layer count, a filter
    /// parameter out of range, a mask that names no source, a CPU source
    /// with a GPU mask, and the device's errors.
    pub fn filter_scene(
        &mut self,
        scene: &Scene,
        filters: &[Vec<SourceFilter>],
        sources: &[VideoFrame],
    ) -> Result<(Scene, Vec<VideoFrame>), CompositorError> {
        let device = Arc::clone(self.engine.device());
        let gpu_filters = &mut self.filters;
        if let Some(filters) = gpu_filters {
            filters.next_call();
        }
        self.filtered
            .filter_scene_with(
                scene,
                filters,
                sources,
                |chain, source, originals| match source {
                    VideoFrame::Cpu { .. } if !has_effect(chain) => {
                        for filter in chain {
                            if let SourceFilter::ImageMask { mask, .. } = filter {
                                if let VideoFrame::Gpu { .. } = mask_image(originals, *mask)? {
                                    return Err(CompositorError::Unsupported(
                                        "an image mask on a CPU source needs a CPU mask image"
                                            .into(),
                                    ));
                                }
                            }
                        }
                        Ok(None)
                    }
                    _ => {
                        let engine = match gpu_filters {
                            Some(engine) => engine,
                            None => {
                                gpu_filters.insert(D3d11SourceFilters::new(Arc::clone(&device))?)
                            }
                        };
                        let mut frame = engine.on_the_card(source)?;
                        for filter in chain {
                            let filter = within(filter, source.size(), frame.size());
                            frame = engine.apply(&filter, &frame, originals)?;
                        }
                        Ok(Some(frame))
                    }
                },
            )
    }

    /// [`compose`](Self::compose) with the blend mode of every layer given
    /// in `blends`, one per layer of `scene` in order; empty `blends` keeps
    /// each layer's own. Matches
    /// [`CpuSceneCompositor::compose_blended`](crate::CpuSceneCompositor::compose_blended)
    /// within the tolerance of ADR-0017 (ADR-0103).
    pub fn compose_blended(
        &mut self,
        scene: &Scene,
        blends: &[LayerBlend],
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        let geometries = self.geometries_blended(scene, blends, sources)?;
        let output = self.acquire_output()?;
        let device = Arc::clone(self.engine.device());
        let guard = device.lock_context();
        let claimed = self.uploads.claim(&guard, sources, &[&geometries])?;
        let draws = self
            .uploads
            .draws(&device, sources, &claimed, &geometries)?;
        self.engine
            .compose(&guard, scene.background, &draws, &output)
            .map_err(gpu_error)?;
        drop(guard);
        self.uploads.release_unclaimed();
        Ok(self.publish(output, pts))
    }

    /// [`compose`](Self::compose) of a transition from `from` to `to` of
    /// `kind` at `progress` (0 to 1), as
    /// [`CpuSceneCompositor::compose_transition`](crate::CpuSceneCompositor::compose_transition)
    /// draws it: both scenes mixed before the quantization to 8 bits, and
    /// where the incoming weight is the same everywhere and 0 or 1, the
    /// other scene not drawn (ADR-0079).
    ///
    /// # Errors
    ///
    /// As [`compose`](Self::compose), and a progress or softness outside 0
    /// to 1.
    pub fn compose_transition(
        &mut self,
        kind: TransitionKind,
        progress: f32,
        from: &Scene,
        to: &Scene,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        let params = MixParams::new(kind, progress, (self.canvas.width, self.canvas.height))?;
        match params.uniform() {
            Some(weight) if weight <= 0.0 => return self.compose(from, sources, pts),
            Some(weight) if weight >= 1.0 => return self.compose(to, sources, pts),
            _ => {}
        }
        let outgoing = self.geometries(from, sources)?;
        let incoming = self.geometries(to, sources)?;
        let output = self.acquire_output()?;
        let device = Arc::clone(self.engine.device());
        let guard = device.lock_context();
        let claimed = self
            .uploads
            .claim(&guard, sources, &[&outgoing, &incoming])?;
        let outgoing = self.uploads.draws(&device, sources, &claimed, &outgoing)?;
        let incoming = self.uploads.draws(&device, sources, &claimed, &incoming)?;
        self.engine
            .compose_transition(
                &guard,
                (from.background, &outgoing),
                (to.background, &incoming),
                params.into(),
                &output,
            )
            .map_err(gpu_error)?;
        drop(guard);
        self.uploads.release_unclaimed();
        Ok(self.publish(output, pts))
    }

    /// The visible layers of `scene`, each with its source's index.
    fn geometries(
        &self,
        scene: &Scene,
        sources: &[VideoFrame],
    ) -> Result<Vec<(usize, LayerGeometry)>, CompositorError> {
        self.geometries_blended(scene, &[], sources)
    }

    /// [`geometries`](Self::geometries) with the blend modes of
    /// [`compose_blended`](Self::compose_blended).
    fn geometries_blended(
        &self,
        scene: &Scene,
        blends: &[LayerBlend],
        sources: &[VideoFrame],
    ) -> Result<Vec<(usize, LayerGeometry)>, CompositorError> {
        let canvas = (self.canvas.width, self.canvas.height);
        visible_layers(scene, blends, sources, canvas)
    }

    fn acquire_output(&self) -> Result<PooledTexture, CompositorError> {
        self.output
            .acquire(self.canvas.width, self.canvas.height)
            .map_err(gpu_error)
    }

    fn publish(&self, output: PooledTexture, pts: Timestamp) -> VideoFrame {
        VideoFrame::Gpu {
            format: PixelFormat::Nv12,
            width: self.canvas.width,
            height: self.canvas.height,
            handle: output.into_handle(),
            color_space: self.canvas.color_space,
            pts,
        }
    }
}

impl SceneComposer for D3d11Compositor {
    fn canvas(&self) -> CanvasFormat {
        self.canvas
    }

    fn compose(
        &mut self,
        scene: &Scene,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        Self::compose(self, scene, sources, pts)
    }

    fn output_storage(&self) -> FrameStorage {
        FrameStorage::Gpu { backend: BACKEND }
    }
}

impl FrameConverter for D3d11Compositor {
    fn canvas(&self) -> CanvasFormat {
        self.canvas
    }

    fn convert(&mut self, frame: &VideoFrame) -> Result<VideoFrame, CompositorError> {
        check_source_format(frame)?;
        let (width, height) = frame.size();
        if width == 0 || height == 0 {
            return Err(CompositorError::InvalidFrame(format!(
                "a {width}x{height} frame has no pixels"
            )));
        }
        let placement = fit_placement((width, height), &self.canvas);
        let output = self.acquire_output()?;
        let device = Arc::clone(self.engine.device());
        let guard = device.lock_context();
        let source = match frame {
            VideoFrame::Gpu { .. } => gpu_source(frame, &device)?,
            VideoFrame::Cpu { .. } => upload(&mut self.fit_upload, &guard, frame)?,
        };
        self.engine
            .fit(&guard, source, placement, &output)
            .map_err(gpu_error)?;
        drop(guard);
        Ok(self.publish(output, frame.pts()))
    }

    fn output_storage(&self) -> FrameStorage {
        FrameStorage::Gpu { backend: BACKEND }
    }
}

/// The texture of a `"d3d11"` GPU frame of `device`, checked against what
/// the frame says it holds.
pub(crate) fn gpu_source<'a>(
    frame: &'a VideoFrame,
    device: &D3d11Device,
) -> Result<&'a PooledTexture, CompositorError> {
    let VideoFrame::Gpu {
        handle,
        format,
        width,
        height,
        ..
    } = frame
    else {
        return Err(CompositorError::Unsupported(
            "a GPU frame is needed here".into(),
        ));
    };
    let texture = PooledTexture::from_handle(handle, device).map_err(gpu_error)?;
    if texture.size() != (*width, *height) || texture.pixel_format() != Some(*format) {
        return Err(CompositorError::InvalidFrame(format!(
            "a {width}x{height} {format:?} frame holds a {:?} texture of format {:?}",
            texture.size(),
            texture.pixel_format()
        )));
    }
    Ok(texture)
}

/// Upload a CPU BGRA8/RGBA8 frame into `slot`.
pub(crate) fn upload<'a>(
    slot: &'a mut UploadSlot,
    guard: &openrecord_gpu::d3d11::ContextGuard<'_>,
    frame: &VideoFrame,
) -> Result<&'a PooledTexture, CompositorError> {
    let image = RgbaImage::of(frame)?;
    slot.upload(
        guard,
        image.width,
        image.height,
        image.format,
        image.data,
        image.stride,
    )
    .map_err(gpu_error)
}
