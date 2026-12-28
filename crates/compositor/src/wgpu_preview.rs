//! The program preview on a Vulkan or Metal device (ADR-0393).
//!
//! The scene is drawn by the graphics card at the preview's size, with the
//! layer pass of the recording's compositor, and only that small image is
//! read back. Sources are CPU frames, uploaded once and kept while the same
//! frame is drawn again: an image or a color is uploaded once, a display
//! each time it changes.
//!
//! As with the Direct3D 11 preview (ADR-0030), a layer drawn so small that
//! one preview pixel would average too many source texels is sampled
//! bilinear, and a fade or a wipe (ADR-0195) mixes both scenes before the
//! rows are made.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use openrecord_application::ports::compositor::{
    CompositorError, PreviewTransition, PreviewTransitionRenderer, Scene,
};
use openrecord_application::ports::program::PreviewRenderer;
use openrecord_gpu::portable::{OutputFormat, SceneEngine, UploadSlot, WgpuDevice};
use openrecord_media_core::VideoFrame;

use crate::engine_params::{gpu_error, visible_layers};
use crate::kept_uploads::KeptUploads;
use crate::preview::preview_mix;
use crate::wgpu_compositor::{draw_scene, draw_transition};

/// Largest preview side, as on Direct3D 11.
const MAX_PREVIEW_SIDE: u32 = 8_192;

/// [`PreviewRenderer`] and [`PreviewTransitionRenderer`] on a Vulkan or
/// Metal device. Each call returns the BGRA rows of the frame it was asked
/// for; the calling thread waits for the card.
///
/// The output matches [`CpuSceneCompositor::compose_rgb`] within the
/// tolerance of ADR-0017, as the recording's compositor does.
///
/// [`CpuSceneCompositor::compose_rgb`]: crate::CpuSceneCompositor::compose_rgb
pub struct WgpuPreviewRenderer {
    device: Arc<WgpuDevice>,
    state: Mutex<State>,
}

/// Counters of a [`WgpuPreviewRenderer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WgpuPreviewStats {
    /// Frames uploaded to the card.
    pub uploaded: u64,
    /// Frames drawn from a texture uploaded for an earlier one.
    pub reused: u64,
    /// Uploaded textures kept now.
    pub cached: usize,
}

struct State {
    engine: SceneEngine,
    uploads: KeptUploads<UploadSlot>,
}

impl fmt::Debug for WgpuPreviewRenderer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WgpuPreviewRenderer")
            .field("device", &self.device.id())
            .finish_non_exhaustive()
    }
}

impl WgpuPreviewRenderer {
    /// A renderer on `device`.
    ///
    /// # Errors
    ///
    /// A device that was lost or does not take the shaders.
    pub fn new(device: Arc<WgpuDevice>) -> Result<Self, CompositorError> {
        let engine =
            SceneEngine::new(Arc::clone(&device), OutputFormat::Bgra).map_err(gpu_error)?;
        Ok(Self {
            device,
            state: Mutex::new(State {
                engine,
                uploads: KeptUploads::default(),
            }),
        })
    }

    /// The device the renderer draws with.
    #[must_use]
    pub fn device(&self) -> &Arc<WgpuDevice> {
        &self.device
    }

    /// Counters so far.
    #[must_use]
    pub fn stats(&self) -> WgpuPreviewStats {
        let state = self.state();
        WgpuPreviewStats {
            uploaded: state.uploads.uploaded(),
            reused: state.uploads.reused(),
            cached: state.uploads.len(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // A panic while drawing leaves nothing half-updated that matters:
        // the next frame reclaims the uploads and makes its buffers.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl PreviewRenderer for WgpuPreviewRenderer {
    fn render(
        &self,
        scene: &Scene,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CompositorError> {
        check_size(width, height)?;
        let layers = visible_layers(scene, &[], sources, (width, height))?;
        let State { engine, uploads } = &mut *self.state();
        draw_scene(
            engine,
            uploads,
            (width, height),
            (scene.background, &layers),
            sources,
            <[u8]>::to_vec,
        )
    }
}

impl PreviewTransitionRenderer for WgpuPreviewRenderer {
    fn render_transition(
        &self,
        frame: &PreviewTransition<'_>,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CompositorError> {
        let mix = preview_mix(frame)?;
        match mix.uniform() {
            Some(weight) if weight <= 0.0 => {
                return self.render(frame.from, sources, width, height)
            }
            Some(weight) if weight >= 1.0 => return self.render(frame.to, sources, width, height),
            _ => {}
        }
        check_size(width, height)?;
        let outgoing = visible_layers(frame.from, &[], sources, (width, height))?;
        let incoming = visible_layers(frame.to, &[], sources, (width, height))?;
        let State { engine, uploads } = &mut *self.state();
        draw_transition(
            engine,
            uploads,
            (width, height),
            [
                (frame.from.background, &outgoing),
                (frame.to.background, &incoming),
            ],
            mix,
            sources,
            <[u8]>::to_vec,
        )
    }
}

/// [`CompositorError::Unsupported`] unless `width` × `height` is a preview
/// size.
fn check_size(width: u32, height: u32) -> Result<(), CompositorError> {
    if width == 0 || height == 0 || width > MAX_PREVIEW_SIDE || height > MAX_PREVIEW_SIDE {
        return Err(CompositorError::Unsupported(format!(
            "a {width}x{height} preview; sides must be 1 to {MAX_PREVIEW_SIDE}"
        )));
    }
    Ok(())
}
