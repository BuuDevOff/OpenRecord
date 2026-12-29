//! The source filters of the program canvas on the NVENC device
//! (ADR-0127): the canvas captures and composes there, so its sources are
//! textures of that device, which the CPU filterer of the preview cannot
//! read.

use std::sync::{Arc, Mutex, PoisonError};

use openrecord_application::ports::compositor::{
    CanvasFormat, CompositorError, LayerFilter, Scene, SceneFilterer,
};
use openrecord_media_core::VideoFrame;

use crate::recording::graphics::{Compositor, Device};

/// Passes the program canvas's layers through their filters on `device`,
/// with a compositor of its own made on first use, and again after a rest: a GPU source is
/// filtered on the device, a CPU one (a colour, an image, a text) by the
/// CPU reference, as `Compositor::filter_scene` does. The copies are
/// frames the canvas's compositor on the same device draws.
pub struct DeviceFilterer {
    device: Arc<Device>,
    canvas: CanvasFormat,
    compositor: Mutex<Option<Compositor>>,
}

impl std::fmt::Debug for DeviceFilterer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceFilterer")
            .field("canvas", &self.canvas)
            .finish_non_exhaustive()
    }
}

impl DeviceFilterer {
    /// A filterer for a canvas of `canvas` composed on `device`. Nothing
    /// is made until a scene with a filter is drawn.
    #[must_use]
    pub fn new(device: Arc<Device>, canvas: CanvasFormat) -> Self {
        Self {
            device,
            canvas,
            compositor: Mutex::new(None),
        }
    }
}

impl SceneFilterer for DeviceFilterer {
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
            empty => empty.insert(Compositor::new(Arc::clone(&self.device), self.canvas)?),
        };
        compositor.filter_scene(scene, filters, sources)
    }

    fn rest(&self) {
        *self
            .compositor
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
    }
}
