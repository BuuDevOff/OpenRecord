//! The scene on computers without NVENC (ADR-0321): composed by Direct3D
//! 11 at its canvas's own size, on the default adapter or WARP, read back,
//! and encoded in H.264 by a Media Foundation encoder at that size
//! (ADR-0324), or made smaller and encoded by rav1e, which keeps real time
//! at about 640×360 only.
//!
//! The program composes it for Go Live, the canvases beside the program
//! for their own outputs (ADR-0276), and Record's pipeline of its own
//! through [`DisplayVideo::recording_scene_of`]: rav1e cannot change its rate
//! while it runs, so Record and Go Live never share its encoder
//! (ADR-0090).
//!
//! rav1e ends with the device its pictures are composed on, as NVENC does
//! with its own (ADR-0060): a lost device never leaves the last picture
//! repeated as if the program went on.

use std::sync::Arc;

use openrecord_application::ports::compositor::{CanvasFormat, SceneComposer, TransitionComposer};
use openrecord_application::ports::recorder::LaunchError;
use openrecord_application::services::bound_encoder::BoundEncoding;
use openrecord_application::services::program_canvas::{
    CanvasConfig, CanvasPorts, FollowedProgram, ProgramCanvas,
};
use openrecord_domain::scene::LayerOutput;
use openrecord_encoding::Rav1eBackend;
use openrecord_media_core::MediaClock;
use tracing::error;

use super::super::launch::VideoParts;
use super::super::plan::{plan, VideoPath, CAPTURE_UNSUPPORTED, NO_CANVAS};
use super::processing::Running;
use super::readback::{ReadBack, Shrink};
use super::{
    filterer, scene_canvas, with_scene_inputs, Assembly, Captures, DisplayVideo, SceneShape,
    SceneSource, SystemProgram,
};
use crate::recording::graphics::Device;

/// [`assemble_showing`] with the layers over the scenes of the stream.
#[cfg(test)]
pub(super) fn assemble(
    device: &Arc<Device>,
    captures: Captures,
    clock: &Arc<dyn MediaClock>,
    scene: &SceneSource,
    program: Option<&FollowedProgram>,
    shape: SceneShape,
) -> (Assembly, Arc<ProgramCanvas>) {
    let shown = (shape, LayerOutput::Stream);
    assemble_showing(device, captures, clock, scene, program, shown)
}

/// The scene composed on `device` at `shape`, under the layers over the scenes
/// that `layers_of` has, its frames handed on the CPU
/// to rav1e at the size the shape encodes.
pub(super) fn assemble_showing(
    device: &Arc<Device>,
    captures: Captures,
    clock: &Arc<dyn MediaClock>,
    scene: &SceneSource,
    program: Option<&FollowedProgram>,
    (shape, layers_of): (SceneShape, LayerOutput),
) -> (Assembly, Arc<ProgramCanvas>) {
    let (composing, mixing) = (Arc::clone(device), Arc::clone(device));
    let ports = CanvasPorts {
        capture: Some(captures.video),
        capture_unavailable: CAPTURE_UNSUPPORTED.to_owned(),
        images: Arc::clone(&scene.images),
        composer: Arc::new(move |format| {
            read_back(&composing, format)
                .map(|composer| Box::new(composer) as Box<dyn SceneComposer>)
        }),
    };
    let config = CanvasConfig {
        canvas: shape.canvas,
        background: [0, 0, 0],
    };
    let canvas = scene_canvas(
        Arc::clone(&scene.scenes),
        program,
        ports,
        config,
        Arc::clone(clock),
    )
    .with_filterer(Arc::new(filterer::DeviceFilterer::new(
        Arc::clone(device),
        shape.canvas,
    )))
    .with_transitions(Arc::new(move |format| {
        read_back(&mixing, format).map(|composer| Box::new(composer) as Box<dyn TransitionComposer>)
    }))
    .with_layers_of(layers_of)
    // Frame time and capture to output, for the Stats panel (ADR-0267).
    .with_render_metrics(Arc::clone(crate::stats::media_metrics()) as _);
    let canvas = Arc::new(with_scene_inputs(canvas, scene, captures.regions));
    let (width, height) = shape.encoded;
    let assembly = Assembly {
        capture: Box::new(ProgramCanvas::clone(&canvas)),
        encoding: Box::new(bound_to(Rav1eBackend, device)),
        converter: Box::new(Shrink::new(CanvasFormat {
            width,
            height,
            ..shape.canvas
        })),
        source: canvas.descriptor(),
    };
    (assembly, canvas)
}

/// `encoding`, whose encoders take no more frame once `device`, where
/// their pictures are composed, is lost.
pub(super) fn bound_to<E>(encoding: E, device: &Arc<Device>) -> BoundEncoding<E> {
    let device = Arc::clone(device);
    BoundEncoding::new(encoding, Arc::new(move || device.removed_reason().is_err()))
}

fn read_back(device: &Arc<Device>, format: CanvasFormat) -> Result<ReadBack, String> {
    ReadBack::new(device, format).map_err(|error| {
        error!(%error, "the program canvas could not be prepared");
        NO_CANVAS.to_owned()
    })
}

impl DisplayVideo {
    /// Record the scene `program` composes, once there is one, on
    /// this launcher's own pipeline: the program's canvas, its captures
    /// shared with it.
    #[must_use]
    pub fn recording_scene_of(mut self, program: Arc<SystemProgram>) -> Self {
        self.program = Some(program);
        self
    }

    /// What recording `session` records the program's scene with; `None`
    /// when the program composes none, or runs an H.264 encoder, which
    /// records it itself. The canvas is stamped on the program's clock, the one the
    /// recordings and their sound run on.
    pub(super) fn scene_parts(&self, session: u64) -> Option<Result<VideoParts, LaunchError>> {
        let program = self.program.as_ref()?;
        let prepared = program.for_start();
        if prepared.path != VideoPath::SoftwareAv1 {
            return None;
        }
        let (parts, canvas, shape) = program.compose(&prepared)?;
        let mut plan = plan(prepared.path, session, parts.source);
        shape.apply_to(&mut plan.capture, &mut plan.encoder);
        Some(self.settled(&prepared, plan).map(|plan| VideoParts {
            plan,
            capture: parts.capture,
            encoding: parts.encoding,
            converter: Box::new(Running::on(&program.prepared, parts.converter)),
            canvas: Some(canvas),
        }))
    }
}
