//! Where a recording runs when Record and Go Live may share one encoder,
//! and what the user is told of it (ADR-0262, after ADR-0090 and
//! ADR-0246).
//!
//! [`recording_encode`] says whether a recording can read the packets of
//! the stream's encode. [`place_recording`] turns that into what a
//! launcher does:
//!
//! - [`RecordingPlacement::Program`]: the recording runs on the program's
//!   capture and encoder. Started while live, it reads the running
//!   encode's packets; started alone, a stream that joins later switches
//!   that encoder to its rate and back when it leaves. The file and the
//!   wire get the same packets while both run.
//! - [`RecordingPlacement::OwnEncoder`]: the recording runs on an encoder
//!   of its own, for every reason listed. Record and Go Live then cost two
//!   encodes while both run.
//! - [`RecordingPlacement::Refused`]: an encoder of its own would make the
//!   same codec, which the recording's container refuses too, so the
//!   recording is refused by name before anything opens.
//!
//! [`RecordingPlacement::live_note`] is the sentence the Record control
//! shows while a stream runs, so the user knows which of the first two
//! holds.

use super::sharing::{recording_encode, RecordingEncode, RecordingVideo, SharingMismatch};
use super::VideoProfile;
use crate::ports::muxing::{check_codecs, Codec, Incompatibility};

/// Under Record while live, when the recording reads the stream's
/// packets.
pub const ON_STREAM_ENCODER: &str =
    "Recording on the stream's encoder: the file gets the streamed packets.";

/// Where a recording runs; see the module documentation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordingPlacement {
    /// On the program's capture and encoder, with the stream.
    Program,
    /// On an encoder of its own, for every reason listed.
    OwnEncoder(Vec<SharingMismatch>),
    /// Nowhere: its container refuses the codec of the stream and of an
    /// encoder of its own.
    Refused(Incompatibility),
}

impl RecordingPlacement {
    /// Whether the recording runs on the program's encoder.
    #[must_use]
    pub fn on_program(&self) -> bool {
        matches!(self, Self::Program)
    }

    /// What the Record control says while a stream runs: that the file
    /// gets the streamed packets, or why the recording has an encoder of
    /// its own. `None` for a refused recording, which never runs.
    #[must_use]
    pub fn live_note(&self) -> Option<String> {
        match self {
            Self::Program => Some(ON_STREAM_ENCODER.to_owned()),
            Self::OwnEncoder(reasons) => Some(own_encoder_note(reasons)),
            Self::Refused(_) => None,
        }
    }
}

/// Where `recording` runs next to the stream's encode, `stream`, whose
/// encoder switches its rate while it runs when `switches_rate` holds.
///
/// It shares when [`recording_encode`] says so. Otherwise it gets an
/// encoder of its own with the profile [`RecordingVideo::own_profile`]
/// gives, unless its container refuses that profile's codec as well.
#[must_use]
pub fn place_recording(
    stream: &VideoProfile,
    recording: &RecordingVideo,
    switches_rate: bool,
) -> RecordingPlacement {
    match recording_encode(stream, recording, switches_rate) {
        RecordingEncode::SharesStream => RecordingPlacement::Program,
        RecordingEncode::OwnEncoder(reasons) => {
            let own = recording.own_profile(stream);
            match check_codecs(recording.container, [Codec::Video(own.codec)]) {
                Ok(()) => RecordingPlacement::OwnEncoder(reasons),
                Err(refused) => RecordingPlacement::Refused(refused),
            }
        }
    }
}

/// Why a recording has an encoder of its own, in a few words for the
/// user.
#[must_use]
pub fn mismatch_words(mismatch: &SharingMismatch) -> &'static str {
    match mismatch {
        SharingMismatch::Source => "it records another picture than the stream",
        SharingMismatch::Codec { .. } => "it uses another codec than the stream",
        SharingMismatch::Size { .. } => "it uses another size than the stream",
        SharingMismatch::FrameRate { .. } => "it uses another frame rate than the stream",
        SharingMismatch::Container(_) => "its file type cannot hold the stream's video",
        SharingMismatch::FixedRate => "the stream's encoder cannot change its rate while it runs",
    }
}

/// The note of a recording on an encoder of its own, every reason named.
fn own_encoder_note(reasons: &[SharingMismatch]) -> String {
    let words: Vec<&str> = reasons.iter().map(mismatch_words).collect();
    if words.is_empty() {
        return "Recording on an encoder of its own.".to_owned();
    }
    format!("Recording on an encoder of its own: {}.", words.join("; "))
}
