//! What the running program pipeline can record, asked before a file is
//! made (ADR-0191, ADR-0226): its tracks are those of the routing it
//! started with, which the user may have changed since.

use super::{lock, ProgramOutputs};
use crate::ports::encoding::AudioCodec;
use crate::ports::recorder::RecordedTracks;

impl ProgramOutputs {
    /// The codecs of the running pipeline's recorded tracks that `tracks`
    /// keeps, in file order; `None` when no pipeline runs. Starts nothing.
    /// Waits while a start or a stop holds the outputs.
    #[must_use]
    pub fn recorded_codecs(&self, tracks: &RecordedTracks) -> Option<Vec<AudioCodec>> {
        let outputs = lock(&self.outputs);
        let pipeline = outputs.pipeline.as_ref().filter(|p| p.is_running())?;
        let recorded = &pipeline.sound().recorded;
        Some(
            tracks
                .kept_positions(pipeline.recorded_taps())
                .into_iter()
                .map(|at| recorded[at].codec)
                .collect(),
        )
    }
}
