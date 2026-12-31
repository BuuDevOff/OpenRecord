//! Record a canvas other than the program's (TASK.md 5.5 and 8.1f;
//! ADR-0276, ADR-0191).
//!
//! The recorder launches one file per chosen canvas. The program's own
//! canvas, the first enabled one, records on the program as before; a
//! canvas composed beside it records on that canvas's own pipeline
//! ([`CanvasRecording`]), with the same container checks, journal, valve
//! and split parts. Without the canvases wired, a canvas other than the
//! PC one is refused, as it always was.

use std::sync::Arc;

use openrecord_application::ports::recorder::{LaunchError, RecordingChoice, ONLY_PC_CANVAS};
use openrecord_application::services::multi_canvas::{
    CanvasOutputs, CanvasPipelines, CanvasRefusal,
};
use openrecord_application::services::program_output::{ProgramLauncher, ProgramOutputs};
use openrecord_domain::ids::CanvasId;

use super::{ProgramRecorder, ProgramSide};

/// A canvas composed beside the program: what it records on.
pub type Beside = (Arc<dyn ProgramSide>, Arc<ProgramOutputs>);

/// What Record asks of the canvases beside the program.
pub trait CanvasRecording: Send + Sync {
    /// The program side and the outputs `canvas` records on when it is
    /// composed beside the program; `None` for the program's own canvas.
    ///
    /// # Errors
    ///
    /// Why the canvas is not recorded.
    fn beside(&self, canvas: CanvasId) -> Result<Option<Beside>, CanvasRefusal>;

    /// What `canvas` records on, the program's own canvas without one, when
    /// its layers over the scenes are not those of the stream (ADR-0464);
    /// `None` when it records where every recording does.
    fn apart(&self, _canvas: Option<CanvasId>) -> Option<Beside> {
        None
    }
}

impl<L: ProgramLauncher + ProgramSide + 'static> CanvasRecording for CanvasPipelines<L> {
    fn beside(&self, canvas: CanvasId) -> Result<Option<Beside>, CanvasRefusal> {
        if self.primary() == Some(canvas) {
            return Ok(None);
        }
        let pipeline = self.pipeline(canvas)?;
        Ok(Some((
            pipeline.launcher as Arc<dyn ProgramSide>,
            pipeline.outputs,
        )))
    }

    fn apart(&self, canvas: Option<CanvasId>) -> Option<Beside> {
        let pipeline = self.recording_apart(canvas)?;
        Some((pipeline.launcher as Arc<dyn ProgramSide>, pipeline.outputs))
    }
}

impl ProgramRecorder {
    /// Record a canvas other than the program's on its own pipeline,
    /// through `canvases` (ADR-0276).
    #[must_use]
    pub fn with_canvases(mut self, canvases: Arc<dyn CanvasRecording>) -> Self {
        self.canvases = Some(canvases);
        self
    }

    /// What `choice` records on when it is not the program: the canvas's
    /// own pipeline, or one for the recording alone when its picture is not
    /// the stream's; `None` for the program's picture.
    ///
    /// # Errors
    ///
    /// Why the canvas is not recorded: any canvas but the PC one without
    /// the canvases wired or on a build that composes one canvas
    /// ([`ONLY_PC_CANVAS`]); a canvas gone or turned off by name.
    pub(super) fn canvas_beside(
        &self,
        choice: &RecordingChoice,
    ) -> Result<Option<Beside>, LaunchError> {
        let Some(canvases) = &self.canvases else {
            return if choice.is_own_picture() {
                Ok(None)
            } else {
                Err(LaunchError::Failed(ONLY_PC_CANVAS.into()))
            };
        };
        if let Some(apart) = canvases.apart(choice.canvas.as_ref().map(|canvas| canvas.id)) {
            return Ok(Some(apart));
        }
        let Some(canvas) = &choice.canvas else {
            return Ok(None);
        };
        canvases.beside(canvas.id).map_err(|refusal| {
            LaunchError::Failed(match refusal {
                CanvasRefusal::NotComposed => ONLY_PC_CANVAS.to_owned(),
                other => format!("The {} canvas is not recorded: {other}.", canvas.name),
            })
        })
    }
}
