//! Go Live on several canvases (TASK.md 5.6 and 9.4b; ADR-0276).
//!
//! With [`CanvasStreams`] ([`LiveService::with_canvases`]), a start sends
//! each enabled destination the canvas its stream profile takes: the
//! destinations of the primary canvas are streamed from the program as
//! before, those of each other enabled canvas from that canvas's own
//! pipeline, one encoder per canvas. A stop ends every canvas's stream,
//! and a retry, a stop or a start of one destination reaches the canvas
//! that streams it.
//!
//! Instant Delay delays the program's stream (ADR-0258): while a delay is
//! set, every destination is streamed from the program, delayed, as
//! before multi-canvas streaming, so that no destination is sent the
//! present while the user asked for a delay. Through a relay the
//! canvases are not read either: the relay forwards one stream.

#[cfg(test)]
mod tests;

use std::sync::Arc;

use openrecord_domain::ids::DestinationId;
use tracing::info;

use super::{LiveError, LiveService};
use crate::services::destinations::{ResolvedTarget, StreamProfiles};
use crate::services::multi_canvas::CanvasStreams;
use crate::services::program_output::ProgramOutputs;

impl LiveService {
    /// Stream each destination from the canvas its profile takes, the
    /// other canvases' through `canvases` (ADR-0276).
    #[must_use]
    pub fn with_canvases(mut self, canvases: Arc<CanvasStreams>) -> Self {
        self.canvases = Some(canvases);
        self
    }

    /// Start the streams of the canvases other than the primary one and
    /// return the destinations the program streams; see the module
    /// documentation. `delayed` when the stream starts with a delay: every
    /// destination then streams the program. When none is left, the program does not stream:
    /// the stream counts as started without a delay.
    ///
    /// # Errors
    ///
    /// [`LiveError::Failed`] naming the canvas whose stream could not
    /// start; nothing is left running then.
    pub(super) fn split_by_canvas(
        &self,
        resolved: Vec<ResolvedTarget>,
        profiles: &StreamProfiles,
        delayed: bool,
    ) -> Result<Vec<ResolvedTarget>, LiveError> {
        let Some(canvases) = &self.canvases else {
            return Ok(resolved);
        };
        if delayed {
            info!("a delay is set: every destination streams the program, delayed");
            canvases.leave_out();
            return Ok(resolved);
        }
        let split = canvases
            .start(resolved, profiles)
            .map_err(LiveError::Failed)?;
        if split.here.is_empty() {
            // The program's service does not start: what it shows is of
            // an earlier stream.
            self.streaming.forget_statuses();
            if let Some(instant) = &self.delay {
                instant.start_undelayed();
            }
            info!(
                destinations = split.elsewhere,
                "live on canvases other than the program's alone"
            );
        }
        Ok(split.here)
    }

    /// Whether a canvas other than the program's streams to channels of its
    /// own.
    pub(super) fn other_canvases_stream(&self) -> bool {
        self.canvases
            .as_ref()
            .is_some_and(|canvases| !canvases.lives().is_empty())
    }

    /// Stop the streams of the other canvases, if any.
    pub(super) fn stop_canvases(&self) {
        if let Some(canvases) = &self.canvases {
            canvases.stop();
        }
    }

    /// The outputs streaming `destination`: those of its canvas when
    /// another canvas streams it, the program's otherwise.
    pub(super) fn outputs_of(&self, destination: DestinationId) -> Arc<ProgramOutputs> {
        match &self.canvases {
            Some(canvases) => canvases.outputs_for(destination, &self.outputs),
            None => Arc::clone(&self.outputs),
        }
    }
}
