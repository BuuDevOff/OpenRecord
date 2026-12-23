//! What a stream started now would carry, read before it starts, for the
//! upload estimate before Go Live (ADR-0179).

use super::{lock, target_kbps, ProgramOutputs, ProgramRate};
use openrecord_domain::ids::DestinationId;

use crate::ports::encoding::{AudioCodec, VideoCodec};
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
    /// The video bitrate an encoder opened for a stream of at most
    /// `max_kbps` starts at, when the launcher says it: known for an
    /// encoder that cannot switch too, unlike
    /// [`PlannedStream::video_kbps`]. Starts nothing.
    #[must_use]
    pub fn start_kbps(&self, max_kbps: Option<u32>) -> Option<u32> {
        self.launcher
            .start_rate(ProgramRate::Stream { max_kbps })
            .and_then(target_kbps)
    }

    /// The video bitrate of an encode of its own for a destination that
    /// chose `kbps` (ADR-0321): that one on an encoder that switches its
    /// rate; on one that cannot, at most what it starts at, since the
    /// choice is a limit there.
    #[must_use]
    pub fn own_encode_kbps(&self, kbps: u32) -> u32 {
        let chosen = ProgramRate::Stream {
            max_kbps: Some(kbps),
        };
        if self.launcher.rate_control(chosen).is_some() {
            return kbps;
        }
        self.start_kbps(Some(kbps))
            .map_or(kbps, |most| most.min(kbps))
    }

    /// Whether a pipeline runs whose sound for `destination` is in other
    /// codecs than `codec`: a pipeline keeps the tracks it opened with, so
    /// a destination turned on while it records cannot get another codec
    /// from it (ADR-0312). `false` with no pipeline, or no sound. Waits as
    /// [`Self::planned_stream`] does.
    #[must_use]
    pub fn lacks_sound_in(&self, codec: AudioCodec, destination: DestinationId) -> bool {
        let outputs = lock(&self.outputs);
        let Some(pipeline) = &outputs.pipeline else {
            return false;
        };
        let sound = pipeline.sound();
        let codecs: Vec<AudioCodec> = match sound.selection.of(destination) {
            Some(tracks) => tracks
                .iter()
                .filter_map(|track| sound.stream.get(usize::from(*track)))
                .map(|track| track.codec)
                .collect(),
            None => sound.stream.iter().map(|track| track.codec).collect(),
        };
        !codecs.is_empty() && !codecs.contains(&codec)
    }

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
