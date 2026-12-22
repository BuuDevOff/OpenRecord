//! The source filters of the program canvas on the NVENC device
//! (ADR-0127): the canvas captures and composes there, so its sources are
//! textures of that device, which the CPU filterer of the preview cannot
//! read.

use std::sync::{Arc, Mutex, PoisonError};

use openrecord_application::ports::compositor::{
    CanvasFormat, CompositorError, LayerFilter, Scene, SceneFilterer,
};
use openrecord_compositor::D3d11Compositor;
use openrecord_gpu::d3d11::D3d11Device;
use openrecord_media_core::VideoFrame;

/// Passes the program canvas's layers through their filters on `device`,
/// with a compositor of its own made on first use: a GPU source is
/// filtered on the device, a CPU one (a colour, an image, a text) by the
/// CPU reference, as `D3d11Compositor::filter_scene` does. The copies are
/// frames the canvas's compositor on the same device draws.
pub struct D3d11Filterer {
    device: Arc<D3d11Device>,
    canvas: CanvasFormat,
    compositor: Mutex<Option<D3d11Compositor>>,
}

impl std::fmt::Debug for D3d11Filterer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("D3d11Filterer")
            .field("canvas", &self.canvas)
            .finish_non_exhaustive()
    }
}

impl D3d11Filterer {
    /// A filterer for a canvas of `canvas` composed on `device`. Nothing
    /// is made until a scene with a filter is drawn.
    #[must_use]
    pub fn new(device: Arc<D3d11Device>, canvas: CanvasFormat) -> Self {
        Self {
            device,
            canvas,
            compositor: Mutex::new(None),
        }
    }
}

impl SceneFilterer for D3d11Filterer {
    fn filter_scene(
        &self,
        scene: &Scene,
        filters: &[Vec<LayerFilter>],
        sources: &[VideoFrame],
    ) -> Result<(Scene, Vec<VideoFrame>), CompositorError> {
        let mut compositor = self
            .compositor
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let compositor = match &mut *compositor {
            Some(compositor) => compositor,
            empty => empty.insert(D3d11Compositor::new(Arc::clone(&self.device), self.canvas)?),
        };
        compositor.filter_scene(scene, filters, sources)
    }
}
