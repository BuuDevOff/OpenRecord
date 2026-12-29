//! A recording in the video codec chosen for recordings alone (ADR-0343,
//! ADR-0360).
//!
//! Each start reads the choice of Settings with the container it writes
//! ([`RecordingCodec::in_container`]). AV1 and VP9 never come from the
//! program's encoder, which Go Live streams from: the picture asked for, the
//! program's or that of a canvas beside it, is recorded on a pipeline of
//! its own ([`ProgramSide::codec_launcher`]), and Go Live is left as it is.
//!
//! A computer without an encoder for it, or whose encoder does not open,
//! records as usual and says so rather than losing the recording. Where
//! the container does not take the usual codec either, the start is
//! refused for the missing encoder.
//!
//! Without a choice the recording is in AV1 where the card encodes it and
//! nothing runs on the program's encoder yet (ADR-0435): with a stream or
//! the clips on it, a second encoder would cost more than sharing that one.
//! An AV1 encoder that does not open is then replaced by the usual one
//! without a word, as nobody asked for it.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::encoding::VideoCodec;
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::recorder::{
    LaunchError, LaunchedRecording, RecordedFile, RecordedTracks, RecordingChoice, RecordingCodec,
    RecordingContainer, SplitRequest, ENCODER_NOT_STARTED,
};
use openrecord_application::services::program_output::ProgramOutputs;
use tracing::{info, warn};

use super::super::plan::container_refusal;
use super::super::system::SETTING_REFUSED;
use super::canvases::Beside;
use super::encoder_place::is_live;
use super::{ProgramRecorder, ProgramSide};

/// Under Record while live, when the recording is in VP9.
pub const VP9_BESIDE_STREAM: &str = "Recording in VP9 on an encoder of its own.";

/// Under Record when VP9 is chosen and does not run.
pub const VP9_NOT_USED: &str =
    "VP9 has no working encoder on this computer: recording in the usual codec.";

/// Why a recording did not start: VP9 is chosen, has no encoder, and the
/// container does not take the usual codec. Within the 31 characters a
/// launch failure has.
pub const NO_VP9_ENCODER: &str = "No VP9 encoder works here.";

/// Under Record while live, when the recording is in AV1.
pub const AV1_BESIDE_STREAM: &str = "Recording in AV1 on an encoder of its own.";

/// Under Record when AV1 is chosen and does not run.
pub const AV1_NOT_USED: &str =
    "AV1 has no working encoder on this computer: recording in the usual codec.";

/// [`NO_VP9_ENCODER`], for AV1.
pub const NO_AV1_ENCODER: &str = "No AV1 encoder works here.";

/// What Record says of a recording in a codec of its own.
struct Words {
    beside_stream: &'static str,
    not_used: &'static str,
    no_encoder: &'static str,
}

/// The words for `codec`; `None` for the usual one, which has no encoder
/// of its own, and for the automatic choice, which is settled first.
const fn words(codec: RecordingCodec) -> Option<Words> {
    match codec {
        RecordingCodec::Automatic | RecordingCodec::Usual => None,
        RecordingCodec::Av1 => Some(Words {
            beside_stream: AV1_BESIDE_STREAM,
            not_used: AV1_NOT_USED,
            no_encoder: NO_AV1_ENCODER,
        }),
        RecordingCodec::Vp9 => Some(Words {
            beside_stream: VP9_BESIDE_STREAM,
            not_used: VP9_NOT_USED,
            no_encoder: NO_VP9_ENCODER,
        }),
    }
}

type Launched = Result<Box<dyn LaunchedRecording>, LaunchError>;

/// The file asked for: where, in what, split how, with which tracks.
pub(super) type Asked<'a> = (
    &'a Path,
    RecordingContainer,
    Option<&'a SplitRequest>,
    &'a RecordedTracks,
);

impl ProgramRecorder {
    /// Record in the codec `preferences` keep for recordings; without a
    /// store, always in the program's.
    #[must_use]
    pub fn with_codec_choice(mut self, preferences: Option<Arc<dyn PreferencesStore>>) -> Self {
        self.codecs = preferences;
        self
    }

    /// The codec a recording into `container` is asked for in now.
    fn asked_codec(&self, container: RecordingContainer) -> RecordingCodec {
        let Some(preferences) = &self.codecs else {
            return RecordingCodec::Usual;
        };
        let chosen = preferences.recording_codec().unwrap_or_else(|error| {
            warn!(%error, "the codec of recordings could not be read; it is chosen automatically");
            RecordingCodec::default()
        });
        chosen.in_container(container)
    }

    /// What Record captures when the next recording is in a codec of its
    /// own; `None` when it is not, or when there is no encoder for it.
    pub(super) fn chosen_setup(&self) -> Option<Result<String, String>> {
        let container = self.codecs.as_ref()?.recording_container().ok()?;
        let container = container.unwrap_or_default();
        match self.asked_codec(container) {
            RecordingCodec::Usual => None,
            RecordingCodec::Automatic => takes_av1(&*self.program, &self.outputs, container)
                .then(|| self.program.codec_setup(RecordingCodec::Av1))?,
            codec => self.program.codec_setup(codec),
        }
    }

    /// The recording `asked` for of `beside`, the program's picture without
    /// it, in the codec chosen for recordings: `usual` starts it in the
    /// program's.
    pub(super) fn in_chosen_codec(
        &self,
        beside: Option<&Beside>,
        (path, container, split, tracks): Asked<'_>,
        usual: impl FnOnce() -> Launched,
    ) -> Launched {
        let codec = self.asked_codec(container);
        if codec == RecordingCodec::Usual {
            return usual();
        }
        let (program, outputs) = match beside {
            Some((program, outputs)) => (Arc::clone(program), Arc::clone(outputs)),
            None => self.on_program(),
        };
        let chosen = codec != RecordingCodec::Automatic;
        let codec = if chosen {
            codec
        } else if takes_av1(&*program, &outputs, container) {
            RecordingCodec::Av1
        } else {
            RecordingCodec::Usual
        };
        let Some(words) = words(codec) else {
            return usual();
        };
        if let Some(own) = program.codec_launcher(codec, self.valve.clone()) {
            // The launcher's own picture is that canvas's.
            let choice = RecordingChoice {
                canvas: None,
                tracks: tracks.clone(),
            };
            match own.launch_selected(path, container, split.cloned(), &choice) {
                Err(LaunchError::Failed(reason)) if reason == ENCODER_NOT_STARTED => {
                    warn!(?codec, "the encoder of the recording did not open");
                }
                Err(LaunchError::Failed(reason)) if !chosen && reason == SETTING_REFUSED => {
                    info!(?codec, "a saved setting is not for this encoder");
                }
                launched => {
                    return launched.map(|run| Noted::over(run, words.beside_stream, Some(outputs)))
                }
            }
        }
        if !chosen {
            return usual();
        }
        info!(
            ?codec,
            "no encoder for it works here: the recording takes the usual codec"
        );
        match usual() {
            Ok(run) => Ok(Noted::over(run, words.not_used, None)),
            Err(LaunchError::Failed(reason)) if refuses_the_picture(container, &reason) => {
                info!(reason, "the container does not take the usual codec");
                Err(LaunchError::Failed(words.no_encoder.to_owned()))
            }
            Err(error) => Err(error),
        }
    }
}

/// Whether a recording nobody chose a codec for asks `program` for AV1:
/// while nothing runs on its shared encoder, or when `container` does not
/// take what that one makes. Outputs held by a start or a stop count as
/// running. Never waits.
fn takes_av1(
    program: &dyn ProgramSide,
    outputs: &ProgramOutputs,
    container: RecordingContainer,
) -> bool {
    let idle = outputs
        .pipeline_now()
        .is_some_and(|now| now.video.is_none());
    idle || container.check(program.video_codec(), &[]).is_err()
}

/// Whether `reason` is that `container` does not take the picture of the
/// program's encoder.
fn refuses_the_picture(container: RecordingContainer, reason: &str) -> bool {
    [VideoCodec::H264, VideoCodec::Hevc, VideoCodec::Av1]
        .into_iter()
        .filter_map(|codec| container.check(codec, &[]).err())
        .any(|refused| container_refusal(&refused) == reason)
}

/// A recording that says one thing more when it has nothing to say.
struct Noted {
    run: Box<dyn LaunchedRecording>,
    note: &'static str,
    /// Said only while a stream runs on these.
    while_live: Option<Arc<ProgramOutputs>>,
}

impl Noted {
    fn over(
        run: Box<dyn LaunchedRecording>,
        note: &'static str,
        while_live: Option<Arc<ProgramOutputs>>,
    ) -> Box<dyn LaunchedRecording> {
        Box::new(Self {
            run,
            note,
            while_live,
        })
    }
}

impl LaunchedRecording for Noted {
    fn recorded(&self) -> Duration {
        self.run.recorded()
    }

    fn note(&self) -> Option<String> {
        self.run.note().or_else(|| {
            self.while_live
                .as_deref()
                .is_none_or(is_live)
                .then(|| self.note.to_owned())
        })
    }

    fn is_paused(&self) -> bool {
        self.run.is_paused()
    }

    fn pause(&mut self) -> Result<(), String> {
        self.run.pause()
    }

    fn resume(&mut self) -> Result<(), String> {
        self.run.resume()
    }

    fn ended(&self) -> Option<String> {
        self.run.ended()
    }

    fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
        self.run.stop()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_says_the_encoder_is_missing_only_for_the_picture() {
        for codec in RecordingCodec::ALL {
            assert!(words(codec).is_none_or(|words| words.no_encoder.chars().count() <= 31));
        }
        for (reason, picture) in [
            ("WebM cannot hold H.264 video.", true),
            ("WebM cannot hold HEVC video.", true),
            ("WebM cannot hold AAC sound.", false),
            (ENCODER_NOT_STARTED, false),
        ] {
            assert_eq!(
                refuses_the_picture(RecordingContainer::WebM, reason),
                picture,
                "{reason}"
            );
        }
        // Matroska takes every one of them.
        assert!(!refuses_the_picture(
            RecordingContainer::Matroska,
            "WebM cannot hold H.264 video."
        ));
    }
}
