//! What a stream started now would carry, read before it starts, for the
//! upload estimate before Go Live (ADR-0179).

use super::{lock, target_kbps, ProgramOutputs, ProgramRate};
use crate::ports::encoding::VideoCodec;
use crate::services::recording_audio::STREAM_BITRATE_KBPS;
use crate::services::streaming::AudioSelection;

/// What a stream started now would carry, as far as it is known before
/// it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedStream {
    /// The video's target bitrate; `None` when not known: an encoder that
    /// cannot switch to a stream's rate does not say it before it starts.
    pub video_kbps: Option<u32>,
    /// The video codec, when a pipeline already runs.
    pub codec: Option<VideoCodec>,
    /// The bitrate of each audio track of the stream layout, in order.
    pub audio_kbps: Vec<u32>,
    /// What each destination publishes of those tracks.
    pub selection: AudioSelection,
    /// Whether the audio is assumed: with no pipeline open, its tracks are
    /// not known yet, and the stream is assumed to carry the streaming mix
    /// alone at [`STREAM_BITRATE_KBPS`], to every destination.
    pub audio_assumed: bool,
}

impl ProgramOutputs {
    /// What a stream started now with `max_kbps` would carry. Starts
    /// nothing. With a pipeline open (a recording or a stream runs), its
    /// codec, audio tracks and selection; otherwise the audio is assumed
    /// (see [`PlannedStream::audio_assumed`]). The video's bitrate is the
    /// one the pipeline runs at for that stream, or the one the
    /// launcher's [`rate_control`](super::ProgramLauncher::rate_control)
    /// gives it. Waits while a start or a stop holds the outputs, so call
    /// it off the UI thread.
    #[must_use]
    pub fn planned_stream(&self, max_kbps: Option<u32>) -> PlannedStream {
        let wanted = ProgramRate::Stream { max_kbps };
        let outputs = lock(&self.outputs);
        let video_kbps = match outputs.rate {
            Some((rate, kbps)) if rate == wanted => kbps,
            _ => self.launcher.rate_control(wanted).and_then(target_kbps),
        };
        match outputs.pipeline.as_ref() {
            Some(pipeline) => {
                let sound = pipeline.sound();
                PlannedStream {
                    video_kbps,
                    codec: Some(pipeline.video().codec),
                    audio_kbps: sound
                        .stream
                        .iter()
                        .map(|track| track.bitrate_kbps)
                        .collect(),
                    selection: sound.selection.clone(),
                    audio_assumed: false,
                }
            }
            None => PlannedStream {
                video_kbps,
                codec: None,
                audio_kbps: vec![STREAM_BITRATE_KBPS],
                selection: AudioSelection::all(),
                audio_assumed: true,
            },
        }
    }
}
