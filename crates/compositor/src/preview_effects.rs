//! What the program preview needs of the compositor beside its renderer:
//! source filters on the CPU (ADR-0127) and the frames of a stinger
//! (ADR-0141).
//!
//! The preview renderer port takes a scene only, so the program preview
//! passes its layers through their filter chains first, with
//! [`filter_scene`](crate::filters::filter_scene), and draws the scene
//! that returns with whichever renderer it has. The preview's sources are
//! CPU frames, so both the CPU and the Direct3D 11 preview renderers draw
//! the filtered copies as any other source. A stinger frame is one more
//! layer over the canvas, which the preview adds itself; [`Stinger`] says
//! which frame shows and which scene is under it, with its exact media
//! time arithmetic.

use std::sync::{Mutex, PoisonError};

use openrecord_application::ports::compositor::{
    CompositorError, LayerFilter, Scene, SceneFilterer, StingerMoment, StingerOverlay,
};
use openrecord_media_core::{Timestamp, VideoFrame};

use crate::filters::FilterCache;
use crate::Stinger;

/// Filters the program preview's layers on the CPU.
///
/// It keeps the copies it filtered in its last calls (ADR-0198): a chain
/// that meets the same source and mask buffers again, as a still image or
/// a capture between two of its frames gives them, returns its copy
/// instead of filtering it again, and a new copy reuses the buffer of an
/// old one nothing else holds. The bytes are the ones
/// [`filter_scene`](crate::filters::filter_scene) gives.
#[derive(Debug, Default)]
pub struct CpuSceneFilterer {
    cache: Mutex<FilterCache>,
}

impl CpuSceneFilterer {
    /// A filterer with nothing kept.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl Clone for CpuSceneFilterer {
    /// Another filterer, with nothing kept.
    fn clone(&self) -> Self {
        Self::new()
    }
}

impl SceneFilterer for CpuSceneFilterer {
    fn filter_scene(
        &self,
        scene: &Scene,
        filters: &[Vec<LayerFilter>],
        sources: &[VideoFrame],
    ) -> Result<(Scene, Vec<VideoFrame>), CompositorError> {
        // A panic while filtering leaves only whole entries behind.
        self.cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .filter_scene(scene, filters, sources)
    }
}

impl StingerOverlay for Stinger {
    fn moment(&self, start: Timestamp, now: Timestamp) -> Result<StingerMoment, CompositorError> {
        let step = self.step(start, now)?;
        Ok(StingerMoment {
            overlay: step.frame.map(|frame| self.frames()[frame].clone()),
            incoming: step.incoming,
        })
    }
}
