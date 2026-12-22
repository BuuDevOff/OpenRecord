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

use openrecord_application::ports::compositor::{
    CompositorError, LayerFilter, Scene, SceneFilterer, StingerMoment, StingerOverlay,
};
use openrecord_media_core::{Timestamp, VideoFrame};

use crate::Stinger;

/// Filters the program preview's layers on the CPU.
#[derive(Debug, Default, Clone, Copy)]
pub struct CpuSceneFilterer;

impl CpuSceneFilterer {
    /// A filterer.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl SceneFilterer for CpuSceneFilterer {
    fn filter_scene(
        &self,
        scene: &Scene,
        filters: &[Vec<LayerFilter>],
        sources: &[VideoFrame],
    ) -> Result<(Scene, Vec<VideoFrame>), CompositorError> {
        crate::filters::filter_scene(scene, filters, sources)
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
