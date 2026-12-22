//! Record and Go Live on every enabled canvas (TASK.md 5.5, 5.6, 5.8
//! and 9.4b; ADR-0276).
//!
//! [`canvases`] gives each enabled canvas other than the program's a
//! pipeline of its own, composed beside the program on its device
//! (Windows). Record writes a chosen canvas on its pipeline,
//! and Go Live ([`canvas_live`]) streams each destination from the
//! canvas its profile takes, every canvas's statuses read together, with
//! an encode of its own when it asks for one (ADR-0321).
//! Without them, or on a build that composes one canvas, everything runs
//! on the program as before.
//!
//! Building them probes nothing and opens nothing: a canvas's pipeline is
//! made at the first start that asks for it.

use std::sync::Arc;

use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::streaming::StreamStatusPort;
use openrecord_application::services::live::LiveService;
use openrecord_application::services::multi_canvas::{
    CanvasOutputs, CanvasStatuses, CanvasStreams,
};
#[cfg(windows)]
use openrecord_application::services::multi_canvas::{CanvasPipelines, LauncherFactory};
#[cfg(windows)]
use openrecord_application::services::program_output::{ProgramLauncher, ProgramOutputs};
use openrecord_application::services::streaming::StreamingService;

/// The canvases beside the program, as Record and Go Live use them.
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Canvases {
    outputs: Arc<dyn CanvasOutputs>,
    #[cfg(windows)]
    recording: Arc<dyn super::program_record::canvases::CanvasRecording>,
}

impl std::fmt::Debug for Canvases {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Canvases").finish_non_exhaustive()
    }
}

impl Canvases {
    /// Their outputs, for the Stats panel to read (ADR-0267).
    #[must_use]
    pub fn outputs(&self) -> Arc<dyn CanvasOutputs> {
        Arc::clone(&self.outputs)
    }

    /// What Record records a canvas beside the program on.
    #[cfg(windows)]
    pub(super) fn recording(&self) -> Arc<dyn super::program_record::canvases::CanvasRecording> {
        Arc::clone(&self.recording)
    }
}

/// The canvases beside `program`, read from the canvas set `preferences`
/// keep (Windows).
#[cfg(windows)]
#[must_use]
// `None` on the systems that compose no canvas beside the program.
#[allow(clippy::unnecessary_wraps)]
pub fn canvases(
    program: &super::Program,
    preferences: Arc<dyn PreferencesStore>,
) -> Option<Arc<Canvases>> {
    let pipelines = pipelines_beside(
        preferences,
        Arc::clone(&program.windows),
        Arc::clone(&program.outputs),
        super::windows::canvases::launchers_beside(Arc::clone(&program.windows)),
    )
    .with_stream_launchers(super::windows::stream_launchers(Arc::clone(
        &program.windows,
    )));
    let pipelines = Arc::new(pipelines);
    Some(Arc::new(Canvases {
        outputs: Arc::clone(&pipelines) as Arc<dyn CanvasOutputs>,
        recording: pipelines,
    }))
}

/// The pipelines of the canvases beside `program`, whose launchers `make`
/// makes: their files carry the time they were opened, as the program's
/// do (ADR-0227).
#[cfg(windows)]
pub(super) fn pipelines_beside<L: ProgramLauncher + 'static>(
    preferences: Arc<dyn PreferencesStore>,
    program: Arc<L>,
    outputs: Arc<ProgramOutputs>,
    make: LauncherFactory<L>,
) -> CanvasPipelines<L> {
    let muxing = Arc::new(super::stamp::stamped_muxer());
    CanvasPipelines::new(preferences, program, outputs, muxing, make)
}

/// No canvas is composed beside the program on this system yet.
#[cfg(not(windows))]
#[must_use]
pub fn canvases(
    _program: &super::Program,
    _preferences: Arc<dyn PreferencesStore>,
) -> Option<Arc<Canvases>> {
    None
}

/// Go Live on every canvas: the streams of the canvases beside the
/// program, and the statuses the interface reads.
pub struct CanvasLive {
    streams: Option<Arc<CanvasStreams>>,
    /// The statuses of the program's stream followed by those of the
    /// other canvases' streams.
    pub status: Arc<dyn StreamStatusPort>,
}

impl std::fmt::Debug for CanvasLive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CanvasLive")
            .field("canvases", &self.streams.is_some())
            .finish_non_exhaustive()
    }
}

impl CanvasLive {
    /// `live`, streaming each destination from the canvas its profile
    /// takes when there are canvases beside the program.
    #[must_use]
    pub fn live(&self, live: LiveService) -> LiveService {
        match &self.streams {
            Some(streams) => live.with_canvases(Arc::clone(streams)),
            None => live,
        }
    }
}

/// Go Live over `canvases` when there are some, each canvas beside the
/// program streaming through a service `make` makes (they start no
/// thread until they stream), `streaming` streaming the program's.
#[must_use]
pub fn canvas_live(
    canvases: Option<&Canvases>,
    streaming: &Arc<StreamingService>,
    make: impl Fn() -> StreamingService,
) -> CanvasLive {
    let program_status = Arc::clone(streaming) as Arc<dyn StreamStatusPort>;
    let Some(canvases) = canvases else {
        return CanvasLive {
            streams: None,
            status: program_status,
        };
    };
    let streams = Arc::new(CanvasStreams::new(Arc::clone(&canvases.outputs), make));
    let status = Arc::new(CanvasStatuses::new(program_status, Arc::clone(&streams)));
    CanvasLive {
        streams: Some(streams),
        status,
    }
}
