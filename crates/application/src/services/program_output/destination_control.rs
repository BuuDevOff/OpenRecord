//! One destination of the running stream stopped or started alone
//! (ADR-0234): the pipeline, a recording and the other destinations go on
//! untouched.

use openrecord_domain::ids::DestinationId;

use super::{lock, OutputError, ProgramOutputs};
use crate::services::destinations::{DestinationError, PublishTarget};
use crate::services::streaming::TargetGate;

impl ProgramOutputs {
    /// Stop `destination` of the running stream alone (see
    /// [`StreamSession::stop_destination`]). Waits up to the streaming
    /// service's drain time for it to unpublish, holding the outputs, so
    /// call it off the UI thread.
    ///
    /// # Errors
    ///
    /// [`OutputError::NotStreaming`], or why the session refused.
    ///
    /// [`StreamSession::stop_destination`]: crate::services::streaming::StreamSession::stop_destination
    pub fn stop_stream_destination(&self, destination: DestinationId) -> Result<(), OutputError> {
        let mut outputs = lock(&self.outputs);
        let session = outputs.stream.as_mut().ok_or(OutputError::NotStreaming)?;
        session.stop_destination(destination)?;
        Ok(())
    }

    /// Connect `destination` of the running stream again after it was
    /// stopped alone or failed (see [`StreamSession::start_destination`]),
    /// with `resolved` read again and `gate` applied again.
    ///
    /// # Errors
    ///
    /// [`OutputError::NotStreaming`], or why the session refused.
    ///
    /// [`StreamSession::start_destination`]: crate::services::streaming::StreamSession::start_destination
    pub fn start_stream_destination(
        &self,
        destination: DestinationId,
        resolved: Result<PublishTarget, DestinationError>,
        gate: &TargetGate<'_>,
    ) -> Result<(), OutputError> {
        let mut outputs = lock(&self.outputs);
        let session = outputs.stream.as_mut().ok_or(OutputError::NotStreaming)?;
        session.start_destination(destination, resolved, gate)?;
        Ok(())
    }
}
