//! When a recording reuses the stream's encoded packets and when it needs
//! an encoder of its own (ADR-0246, after ADR-0090 and ADR-0124).
//!
//! The owner chose that Record and Go Live running together use the
//! stream's encoder, as "same as stream" does elsewhere: one encode, the
//! same packets in the file and on the wire. That holds only while the
//! file can take what the stream's encoder makes. [`recording_encode`]
//! compares what a recording asks for ([`RecordingVideo`]) with the
//! stream's [`VideoProfile`] and says which:
//!
//! - The recording reads the same pictures (`source`), and whatever it
//!   fixes of the codec, the size and the frame rate equals the stream's.
//!   What it leaves open (`None`) follows the stream.
//! - Its container takes the stream's codec (the matrix of
//!   [`check_codecs`]): H.264 cannot go into WebM, for instance.
//! - Its rate equals the stream's, or the encoder switches its rate while
//!   it runs (`VideoEncoder::switch_rate`, ADR-0090 section 1). A
//!   recording alone is written at its own rate and at the stream's while
//!   live; an encoder that cannot switch would leave one of the two at the
//!   other's rate.
//!
//! The GOP, the preset and the latency mode follow the stream: a file
//! plays any of them. Anything else gives the recording an encoder of its
//! own, with the profile [`RecordingVideo::own_profile`] describes, and
//! every reason is listed so that the choice can be logged and shown.

use std::fmt;

use openrecord_media_core::FrameRate;

use super::VideoProfile;
use crate::ports::encoding::{RateControlMode, VideoCodec};
use crate::ports::muxing::{check_codecs, Codec, Container, Incompatibility};

/// What a recording asks of its video. A setting left at `None` follows
/// the stream's encoder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordingVideo {
    /// The pictures it records, named as in [`VideoProfile::source`].
    pub source: String,
    /// The container of its file.
    pub container: Container,
    /// The codec it asks for; `None` takes the stream's.
    pub codec: Option<VideoCodec>,
    /// The encoded size it asks for; `None` takes the stream's.
    pub size: Option<(u32, u32)>,
    /// The frame rate it asks for; `None` takes the stream's.
    pub frame_rate: Option<FrameRate>,
    /// The rate it is written at when no stream runs.
    pub rate_control: RateControlMode,
}

impl RecordingVideo {
    /// The profile of an encoder of the recording's own: the stream's,
    /// with the source, codec, size, frame rate and rate the recording
    /// asks for in its place.
    #[must_use]
    pub fn own_profile(&self, stream: &VideoProfile) -> VideoProfile {
        let (width, height) = self.size.unwrap_or((stream.width, stream.height));
        VideoProfile {
            source: self.source.clone(),
            codec: self.codec.unwrap_or(stream.codec),
            width,
            height,
            frame_rate: self.frame_rate.unwrap_or(stream.frame_rate),
            rate_control: self.rate_control,
            ..stream.clone()
        }
    }
}

/// One reason a recording cannot read the stream's packets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharingMismatch {
    /// It records other pictures than the stream sends.
    Source,
    /// It asks for another codec.
    Codec {
        /// The stream's codec.
        stream: VideoCodec,
        /// The recording's.
        recording: VideoCodec,
    },
    /// It asks for another size.
    Size {
        /// The stream's width and height.
        stream: (u32, u32),
        /// The recording's.
        recording: (u32, u32),
    },
    /// It asks for another frame rate.
    FrameRate {
        /// The stream's.
        stream: FrameRate,
        /// The recording's.
        recording: FrameRate,
    },
    /// Its container does not take the stream's codec.
    Container(Incompatibility),
    /// Its rate is not the stream's and the encoder cannot switch rates
    /// while it runs.
    FixedRate,
}

impl fmt::Display for SharingMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Source => f.write_str("it records other pictures than the stream"),
            Self::Codec { stream, recording } => {
                write!(f, "it asks for {recording:?}, the stream sends {stream:?}")
            }
            Self::Size { stream, recording } => write!(
                f,
                "it asks for {}x{}, the stream sends {}x{}",
                recording.0, recording.1, stream.0, stream.1
            ),
            Self::FrameRate { stream, recording } => write!(
                f,
                "it asks for {}/{} fps, the stream sends {}/{} fps",
                recording.num, recording.den, stream.num, stream.den
            ),
            Self::Container(refused) => write!(f, "its container refuses: {refused}"),
            Self::FixedRate => {
                f.write_str("its rate is not the stream's and the encoder cannot switch rates")
            }
        }
    }
}

/// Where a recording's video comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordingEncode {
    /// It reads the stream's encode: the same packets as the stream.
    SharesStream,
    /// It needs an encoder of its own, for every reason listed.
    OwnEncoder(Vec<SharingMismatch>),
}

impl RecordingEncode {
    /// Whether the recording reads the stream's packets.
    #[must_use]
    pub fn shares(&self) -> bool {
        matches!(self, Self::SharesStream)
    }

    /// The profile the recording subscribes to in the hub: the stream's
    /// when it shares, its own otherwise.
    #[must_use]
    pub fn profile(&self, stream: &VideoProfile, recording: &RecordingVideo) -> VideoProfile {
        match self {
            Self::SharesStream => stream.clone(),
            Self::OwnEncoder(_) => recording.own_profile(stream),
        }
    }
}

/// Whether `recording` can read the packets of the stream's encode,
/// `stream`, whose encoder switches its rate while it runs when
/// `switches_rate` holds; see the module documentation.
#[must_use]
pub fn recording_encode(
    stream: &VideoProfile,
    recording: &RecordingVideo,
    switches_rate: bool,
) -> RecordingEncode {
    let mut mismatches = Vec::new();
    if recording.source != stream.source {
        mismatches.push(SharingMismatch::Source);
    }
    if let Some(codec) = recording.codec.filter(|codec| *codec != stream.codec) {
        mismatches.push(SharingMismatch::Codec {
            stream: stream.codec,
            recording: codec,
        });
    }
    let stream_size = (stream.width, stream.height);
    if let Some(size) = recording.size.filter(|size| *size != stream_size) {
        mismatches.push(SharingMismatch::Size {
            stream: stream_size,
            recording: size,
        });
    }
    if let Some(rate) = recording
        .frame_rate
        .filter(|rate| *rate != stream.frame_rate)
    {
        mismatches.push(SharingMismatch::FrameRate {
            stream: stream.frame_rate,
            recording: rate,
        });
    }
    if let Err(refused) = check_codecs(recording.container, [Codec::Video(stream.codec)]) {
        mismatches.push(SharingMismatch::Container(refused));
    }
    if recording.rate_control != stream.rate_control && !switches_rate {
        mismatches.push(SharingMismatch::FixedRate);
    }
    if mismatches.is_empty() {
        RecordingEncode::SharesStream
    } else {
        RecordingEncode::OwnEncoder(mismatches)
    }
}
