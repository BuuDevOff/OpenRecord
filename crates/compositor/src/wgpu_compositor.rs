//! The compositor on Vulkan and Metal (ADR-0393): CPU frames uploaded to
//! the graphics card, drawn there, and the canvas read back as a CPU frame
//! for the encoder.
//!
//! The passes themselves are in `openrecord_gpu::portable::SceneEngine`;
//! this module chooses the geometry, with the same functions as the CPU
//! and Direct3D 11 compositors, and maps errors to the compositor port.

use std::sync::Arc;

use openrecord_application::ports::compositor::{
    CanvasFormat, CompositorError, FrameConverter, LayerFilter as SourceFilter, SceneComposer,
};
use openrecord_gpu::portable::{OutputFormat, SceneEngine, UploadSlot, WgpuDevice};
use openrecord_media_core::{PixelFormat, Timestamp, VideoFrame};

use crate::blend::LayerBlend;
use crate::cpu::canvas_coefficients;
use crate::engine_params::{check_source_format, fit_placement, gpu_error, visible_layers};
use crate::filters::{has_effect, FilterCache};
use crate::kept_uploads::{KeptUploads, Layers};
use crate::scene::Scene;
use crate::transition::{MixParams, TransitionKind};
use crate::wgpu_effects::WgpuEffects;
use crate::wgpu_uploads::upload;

/// [`FrameConverter`] and scene compositor on a Vulkan or Metal device.
///
/// - Input: CPU BGRA8 or RGBA8 frames, or the textures an effect of the same
///   device gave. A frame drawn again is not uploaded
///   again.
/// - Output: CPU NV12 or I420 frames of the canvas size, as the canvas
///   asks, in its color space (limited or full range, BT.709 or BT.601).
///   Each call returns the frame it was asked for, stamped with its own
///   timestamp: the calling thread waits for the card, and there is no
///   frame of delay.
/// - [`convert`](FrameConverter::convert) is bit-exact with
///   [`CpuConverter`](crate::CpuConverter);
///   [`compose`](Self::compose) matches
///   [`CpuSceneCompositor`](crate::CpuSceneCompositor) within the
///   tolerance stated in ADR-0017.
#[derive(Debug)]
pub struct WgpuCompositor {
    canvas: CanvasFormat,
    engine: SceneEngine,
    /// Upload textures of the sources of the last scene.
    uploads: KeptUploads<UploadSlot>,
    /// The upload texture of a frame converted.
    fit_upload: UploadSlot,
    /// Filtered copies of the sources of the last calls: a source met again
    /// is not filtered again (ADR-0198).
    filtered: FilterCache,
    /// The effects of plugins, made when a layer first has one (ADR-0455).
    effects: Option<WgpuEffects>,
}

impl WgpuCompositor {
    /// A compositor rendering `canvas` (NV12 or I420, even size, limited or
    /// full range, BT.709 or BT.601) on `device`.
    ///
    /// # Errors
    ///
    /// Another canvas, one larger than the device's buffers, or a device
    /// that does not take the shaders.
    pub fn new(device: Arc<WgpuDevice>, canvas: CanvasFormat) -> Result<Self, CompositorError> {
        let matrix = canvas_coefficients(&canvas, "the Vulkan and Metal compositor")?.into();
        let output = if canvas.pixel_format == PixelFormat::I420 {
            OutputFormat::I420(matrix)
        } else {
            OutputFormat::Nv12(matrix)
        };
        let engine = SceneEngine::new(device, output).map_err(gpu_error)?;
        engine
            .check_size((canvas.width, canvas.height))
            .map_err(gpu_error)?;
        Ok(Self {
            canvas,
            engine,
            uploads: KeptUploads::default(),
            fit_upload: UploadSlot::new(),
            filtered: FilterCache::default(),
            effects: None,
        })
    }

    /// The device the compositor renders with.
    #[must_use]
    pub fn device(&self) -> &Arc<WgpuDevice> {
        self.engine.device()
    }

    /// Render `scene`, whose layers name `sources` by index, into a frame
    /// stamped `pts`. Sources are CPU frames, in BGRA8 or RGBA8.
    pub fn compose(
        &mut self,
        scene: &Scene,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        self.compose_blended(scene, &[], sources, pts)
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
        let layers = visible_layers(scene, blends, sources, self.size())?;
        let data = draw_scene(
            &mut self.engine,
            &mut self.uploads,
            (self.canvas.width, self.canvas.height),
            (scene.background, &layers),
            sources,
            |rows| Arc::from(rows),
        )?;
        Ok(self.frame(data, pts))
    }

    /// [`compose`](Self::compose) with every layer's source passed through
    /// its chain of `filters` first, one chain per layer of `scene` in
    /// order, or none at all (ADR-0127), as
    /// [`filter_scene`](Self::filter_scene) applies them.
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
    /// [`crate::filters::filter_scene`] does (ADR-0127), and through the
    /// effects of plugins, on the device (ADR-0455). The CPU reference
    /// filters the rest, as it does the CPU sources of the Direct3D 11 compositor,
    /// and the copies are kept (ADR-0198): a still image is filtered once,
    /// a capture once for each of its frames. Call it on both scenes of a
    /// transition, the second time on the first call's sources, then
    /// [`compose_transition`](Self::compose_transition).
    ///
    /// # Errors
    ///
    /// A chain count that is neither zero nor the layer count, a filter
    /// parameter out of range, or a mask that names no source.
    pub fn filter_scene(
        &mut self,
        scene: &Scene,
        filters: &[Vec<SourceFilter>],
        sources: &[VideoFrame],
    ) -> Result<(Scene, Vec<VideoFrame>), CompositorError> {
        let device = self.engine.device();
        let effects = &mut self.effects;
        if let Some(effects) = effects {
            effects.next_call();
        }
        self.filtered
            .filter_scene_with(scene, filters, sources, |chain, source, originals| {
                if !has_effect(chain) {
                    return Ok(None);
                }
                match &mut *effects {
                    Some(effects) => effects,
                    empty => empty.insert(WgpuEffects::new(Arc::clone(device))?),
                }
                .chain(chain, source, originals)
                .map(Some)
            })
    }

    /// Textures its effects hold, lent or free, and how many they made.
    #[must_use]
    pub fn effect_textures(&self) -> (usize, u64) {
        self.effects.as_ref().map_or((0, 0), WgpuEffects::textures)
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
        let mix = MixParams::new(kind, progress, self.size())?;
        match mix.uniform() {
            Some(weight) if weight <= 0.0 => return self.compose(from, sources, pts),
            Some(weight) if weight >= 1.0 => return self.compose(to, sources, pts),
            _ => {}
        }
        let outgoing = visible_layers(from, &[], sources, self.size())?;
        let incoming = visible_layers(to, &[], sources, self.size())?;
        let data = draw_transition(
            &mut self.engine,
            &mut self.uploads,
            (self.canvas.width, self.canvas.height),
            [(from.background, &outgoing), (to.background, &incoming)],
            mix,
            sources,
            |rows| Arc::from(rows),
        )?;
        Ok(self.frame(data, pts))
    }

    fn size(&self) -> (u32, u32) {
        (self.canvas.width, self.canvas.height)
    }

    fn frame(&self, data: Arc<[u8]>, pts: Timestamp) -> VideoFrame {
        VideoFrame::Cpu {
            format: self.canvas.pixel_format,
            width: self.canvas.width,
            height: self.canvas.height,
            stride: self.canvas.width,
            data,
            color_space: self.canvas.color_space,
            pts,
        }
    }
}

/// Draw the visible layers of a scene over its background with `engine`,
/// from the textures of `uploads`, and hand the rows to `take`.
pub(crate) fn draw_scene<T>(
    engine: &mut SceneEngine,
    uploads: &mut KeptUploads<UploadSlot>,
    size: (u32, u32),
    (background, layers): ([u8; 3], &Layers),
    sources: &[VideoFrame],
    take: impl FnOnce(&[u8]) -> T,
) -> Result<T, CompositorError> {
    let device = Arc::clone(engine.device());
    let claimed = uploads.claim(&device, sources, &[layers])?;
    let draws = uploads.draws(&device, sources, &claimed, layers)?;
    let taken = engine
        .compose(size, background, &draws, take)
        .map_err(gpu_error)?;
    // Textures no source of this frame used are let go, with the frames
    // they held.
    uploads.release_unclaimed();
    Ok(taken)
}

/// [`draw_scene`] of two scenes, the outgoing one first, mixed by `mix`.
pub(crate) fn draw_transition<T>(
    engine: &mut SceneEngine,
    uploads: &mut KeptUploads<UploadSlot>,
    size: (u32, u32),
    [from, to]: [([u8; 3], &Layers); 2],
    mix: MixParams,
    sources: &[VideoFrame],
    take: impl FnOnce(&[u8]) -> T,
) -> Result<T, CompositorError> {
    let device = Arc::clone(engine.device());
    // One claim for both scenes: a second would give a texture the first
    // scene draws to another frame.
    let claimed = uploads.claim(&device, sources, &[from.1, to.1])?;
    let outgoing = uploads.draws(&device, sources, &claimed, from.1)?;
    let incoming = uploads.draws(&device, sources, &claimed, to.1)?;
    let taken = engine
        .compose_transition(
            size,
            (from.0, &outgoing),
            (to.0, &incoming),
            mix.into(),
            take,
        )
        .map_err(gpu_error)?;
    uploads.release_unclaimed();
    Ok(taken)
}

impl SceneComposer for WgpuCompositor {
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
}

impl FrameConverter for WgpuCompositor {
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
        let device = Arc::clone(self.engine.device());
        let source = upload(&mut self.fit_upload, &device, frame)?;
        let data = self
            .engine
            .fit(
                (self.canvas.width, self.canvas.height),
                source,
                placement,
                |rows| Arc::from(rows),
            )
            .map_err(gpu_error)?;
        Ok(self.frame(data, frame.pts()))
    }
}
