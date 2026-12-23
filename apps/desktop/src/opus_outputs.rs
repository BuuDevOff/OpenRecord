//! The Opus sound of the WHIP destinations (ADR-0312).
//!
//! WHIP carries no AAC. When a pipeline opens with sound, the enabled
//! destinations over WHIP get the mix they publish encoded in Opus too,
//! by whichever encoder of this build makes Opus
//! ([`add_opus_outputs`]). Nothing is encoded in Opus while no such
//! destination is enabled. One enabled during a recording goes live from a
//! pipeline of its own, opened then with its sound (`multi_canvas`).

use std::fmt;
use std::sync::Arc;

use openrecord_application::ports::encoding::{AudioCodec, BackendId, EncodingPort};
use openrecord_application::services::audio_plan::opus_outputs::add_opus_outputs;
use openrecord_application::services::audio_plan::outputs::StreamAudio;
use openrecord_application::services::destinations::DestinationService;
use openrecord_application::services::recording_audio::AudioRecordingPlan;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::{Destination, Protocol};
use tracing::warn;

/// Who streams in Opus.
#[derive(Clone)]
pub struct OpusOutputs {
    destinations: Arc<DestinationService>,
}

impl fmt::Debug for OpusOutputs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpusOutputs").finish_non_exhaustive()
    }
}

/// The enabled destinations of `list` that take Opus.
fn over_whip(list: &[Destination]) -> Vec<DestinationId> {
    list.iter()
        .filter(|destination| destination.enabled && destination.protocol == Protocol::Whip)
        .map(|destination| destination.id)
        .collect()
}

/// The backend of `port` that encodes Opus, if this build has one.
pub(crate) fn opus_backend(port: &dyn EncodingPort) -> Option<BackendId> {
    futures::executor::block_on(port.describe_backends())
        .unwrap_or_default()
        .into_iter()
        .find(|backend| backend.supported_audio_codecs.contains(&AudioCodec::Opus))
        .map(|backend| backend.id)
}

impl OpusOutputs {
    /// For the destinations `destinations` keeps, read when a pipeline
    /// opens.
    #[must_use]
    pub fn new(destinations: Arc<DestinationService>) -> Self {
        Self { destinations }
    }

    /// Add the Opus tracks to `plan` and `audio`, encoded by `port`, up
    /// to `max_tracks` tracks in all. A destination that gets none is
    /// refused by its transport, which its status says; the others are
    /// not touched.
    pub fn add(
        &self,
        plan: &mut AudioRecordingPlan,
        audio: &mut StreamAudio,
        port: &dyn EncodingPort,
        max_tracks: usize,
    ) {
        let Ok(list) = self.destinations.list() else {
            warn!("the destinations could not be read: none gets Opus sound");
            return;
        };
        let destinations = over_whip(&list);
        if destinations.is_empty() {
            return;
        }
        let Some(backend) = opus_backend(port) else {
            warn!("no Opus encoder: the WHIP destinations have no sound to stream");
            return;
        };
        let left_out = add_opus_outputs(plan, audio, &destinations, &backend, max_tracks);
        if !left_out.is_empty() {
            warn!(
                destinations = left_out.len(),
                tracks = max_tracks,
                "too many mixes for the engine's taps: WHIP destinations are left without sound"
            );
        }
    }
}
