//! Stems: each audio track of a finished recording exported to a WAV file
//! of its own, named after the track's label (`TASK.md` section 6,
//! "multitrack export"; ADR-0204, proposed).
//!
//! Like a remux, a stem export makes new files from a recording and only
//! reads it, so it sits beside [`Remuxer`](super::Remuxer). A
//! [`StemExporter`] reads the recording's audio tracks (fragmented MP4,
//! MP4, QuickTime or Matroska) and says, before anything is written, the
//! exact length of every WAV file; the use case,
//! [`StemExportService`](crate::services::remux::stems::StemExportService),
//! checks free space between [`StemExporter::plan`] and
//! [`StemExporter::export`].
//!
//! The packets are decoded by a [`StemDecoders`] adapter: PCM is copied
//! as it is, AAC goes through the platform's decoder where there is one,
//! and a codec without a decoder is refused by name, track by track. The
//! tracks that can be decoded are exported; the others are listed as
//! skipped with the reason.
//!
//! Every WAV file starts at the recording's time zero (its first
//! picture): a track that starts later begins with silence, and the
//! encoder's priming before time zero is left out, so the files line up
//! in an editor as the tracks did in the recording.
//!
//! Paths reach the UI, never the logs.

use std::fmt;
use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::cancellation::CancellationToken;

/// How a WAV file stores its samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StemSample {
    /// Unsigned 8-bit integers.
    U8,
    /// Signed 16-bit integers.
    I16,
    /// Signed 24-bit integers in three bytes.
    I24,
    /// Signed 32-bit integers.
    I32,
    /// 32-bit floats.
    F32,
    /// 64-bit floats.
    F64,
}

impl StemSample {
    /// Bytes of one sample of one channel.
    #[must_use]
    pub const fn bytes(self) -> u16 {
        match self {
            Self::U8 => 1,
            Self::I16 => 2,
            Self::I24 => 3,
            Self::I32 | Self::F32 => 4,
            Self::F64 => 8,
        }
    }

    /// Whether the samples are floats.
    #[must_use]
    pub const fn is_float(self) -> bool {
        matches!(self, Self::F32 | Self::F64)
    }
}

/// The codec of an audio track, as a [`StemDecoders`] needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StemCodec {
    /// AAC, with its `AudioSpecificConfig`.
    Aac {
        /// The `AudioSpecificConfig` record.
        config: Vec<u8>,
    },
    /// Uncompressed samples, interleaved.
    Pcm {
        /// How each sample is stored.
        sample: StemSample,
        /// Whether multi-byte samples are big-endian.
        big_endian: bool,
    },
    /// FLAC.
    Flac,
    /// Opus.
    Opus,
    /// Another codec, by the name the container gives it (a sample entry
    /// type or a Matroska codec ID).
    Other(String),
}

impl StemCodec {
    /// The codec's name, for the user's screen.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Aac { .. } => "AAC",
            Self::Pcm { .. } => "PCM",
            Self::Flac => "FLAC",
            Self::Opus => "Opus",
            Self::Other(name) => name,
        }
    }
}

/// Why one track is not exported. Each sentence is for the user's
/// screen and holds no path.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum StemRefusal {
    /// The codec is decoded by a Windows component, and this is not
    /// Windows.
    NeedsWindows {
        /// The codec's name.
        codec: String,
    },
    /// Open Record has no decoder for the codec.
    NoDecoder {
        /// The codec's name.
        codec: String,
    },
    /// The track uses a form of its codec the decoder does not take.
    Unsupported {
        /// The codec's name.
        codec: String,
        /// What is not taken, in a few words.
        what: &'static str,
    },
}

impl fmt::Display for StemRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NeedsWindows { codec } => {
                write!(f, "{codec} tracks can be exported on Windows only.")
            }
            Self::NoDecoder { codec } => {
                write!(f, "Open Record cannot decode {codec} tracks yet.")
            }
            Self::Unsupported { codec, what } => {
                write!(f, "This {codec} track cannot be decoded: {what}.")
            }
        }
    }
}

/// Decodes the packets of one track into the bytes of a WAV file's data:
/// interleaved samples in the [`StemSample`] its [`StemDecoders`] gave,
/// little-endian.
pub trait StemDecoder: Send {
    /// Decode one packet, appending its samples to `out`.
    ///
    /// # Errors
    ///
    /// Why the packet could not be decoded (for the logs; holds no path).
    fn decode(&mut self, packet: &[u8], out: &mut Vec<u8>) -> Result<(), String>;

    /// The end of the track: append what the decoder still holds.
    ///
    /// # Errors
    ///
    /// Why the decoder could not be drained.
    fn finish(&mut self, out: &mut Vec<u8>) -> Result<(), String>;
}

/// The decoders a stem export may use.
pub trait StemDecoders: Send + Sync {
    /// How a track of `codec` with `channels` channels is written to WAV,
    /// or why it cannot be decoded here. Opens nothing.
    ///
    /// # Errors
    ///
    /// Why the track cannot be decoded.
    fn output(&self, codec: &StemCodec, channels: u16) -> Result<StemSample, StemRefusal>;

    /// A decoder for a track of `codec` at `sample_rate` with `channels`
    /// channels, giving the samples [`Self::output`] says.
    ///
    /// # Errors
    ///
    /// Why the track cannot be decoded.
    fn open(
        &self,
        codec: &StemCodec,
        sample_rate: u32,
        channels: u16,
    ) -> Result<Box<dyn StemDecoder>, StemRefusal>;
}

/// One audio track of a recording and its WAV file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StemTrack {
    /// The track's place among the recording's audio tracks, from 1.
    pub number: usize,
    /// The track's label in the recording; empty when it has none.
    pub label: String,
    /// The WAV file's name: the label made safe for a file name, unique
    /// among the tracks, `Track <number>` without a label.
    pub file_name: String,
    /// The codec's name.
    pub codec: String,
    /// Channels.
    pub channels: u16,
    /// Samples per second.
    pub sample_rate: u32,
    /// How the WAV file stores its samples; `None` when refused.
    pub sample: Option<StemSample>,
    /// Samples per channel in the WAV file, from the recording's time
    /// zero to the track's end.
    pub frames: u64,
    /// Exact length of the WAV file, in bytes; 0 when refused.
    pub output_len: u64,
    /// Why the track is not exported, if it is not.
    pub refused: Option<StemRefusal>,
}

impl StemTrack {
    /// Whether the track is exported.
    #[must_use]
    pub fn is_exported(&self) -> bool {
        self.refused.is_none()
    }
}

/// What an export will write, read from the recording before anything is
/// written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StemPlan {
    /// The recording.
    pub source: PathBuf,
    /// Its length when it was planned.
    pub source_len: u64,
    /// Every audio track, in the recording's order.
    pub tracks: Vec<StemTrack>,
}

impl StemPlan {
    /// The tracks that are exported.
    pub fn exported(&self) -> impl Iterator<Item = &StemTrack> {
        self.tracks.iter().filter(|track| track.is_exported())
    }

    /// Exact length of every WAV file together, in bytes.
    #[must_use]
    pub fn output_len(&self) -> u64 {
        self.exported()
            .fold(0_u64, |sum, track| sum.saturating_add(track.output_len))
    }
}

/// How far an export is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StemProgress {
    /// The file being written, from 1.
    pub file: usize,
    /// Files written in all.
    pub files: usize,
    /// Bytes written, all files together.
    pub written: u64,
    /// Bytes the export writes in all.
    pub total: u64,
}

impl StemProgress {
    /// The share written, in whole percent (100 for an empty export).
    #[must_use]
    pub fn percent(&self) -> u8 {
        if self.total == 0 {
            return 100;
        }
        let share = u128::from(self.written.min(self.total)) * 100 / u128::from(self.total);
        u8::try_from(share).unwrap_or(100)
    }
}

/// A finished export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StemsExported {
    /// The recording, unchanged.
    pub source: PathBuf,
    /// The new folder that holds the WAV files, next to the recording.
    pub folder: PathBuf,
    /// The WAV files, in the recording's track order.
    pub files: Vec<PathBuf>,
    /// Their length in bytes, all together.
    pub bytes: u64,
    /// The tracks left out: their label (or `Track <number>`) and why.
    pub skipped: Vec<(String, StemRefusal)>,
}

/// Why an export did not happen. Each sentence is for the user's screen
/// and holds no path.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Error)]
pub enum StemError {
    /// The recording is not a container the exporter reads, or uses a
    /// structure it does not handle.
    #[error("This recording's format cannot be read for export.")]
    SourceUnsupported,
    /// The recording ends inside a box or an element: repair it first.
    #[error("The recording is not complete; repair it first.")]
    NotFinished,
    /// The recording has no audio track.
    #[error("The recording has no audio track.")]
    NoAudio,
    /// No audio track can be decoded here; the first track's reason.
    #[error("No audio track can be exported: {0}")]
    NothingDecodable(StemRefusal),
    /// The recording could not be opened or read.
    #[error("The recording could not be read.")]
    Unreadable,
    /// The folder or its drive cannot be reached.
    #[error("The folder is not available.")]
    Unavailable,
    /// The system refused to write in the folder.
    #[error("No permission for the folder.")]
    Denied,
    /// The volume is full.
    #[error("The disk is full.")]
    Full,
    /// Every folder name the exporter tries is taken.
    #[error("Too many stem folders have the same name.")]
    NamesTaken,
    /// The export was cancelled; nothing was left behind.
    #[error("The export was cancelled.")]
    Cancelled,
    /// The recording changed between the plan and the export.
    #[error("The recording changed; try again.")]
    Changed,
    /// A packet could not be decoded.
    #[error("A track could not be decoded.")]
    DecodeFailed,
    /// The files could not be written, for another reason.
    #[error("The stems could not be written.")]
    Failed,
}

/// Exports the audio tracks of a recording as WAV files.
///
/// Blocking: call it from a background thread.
pub trait StemExporter: Send + Sync {
    /// Read `source` and say what exporting its audio tracks writes.
    /// Reads only.
    ///
    /// # Errors
    ///
    /// Why `source` cannot be exported, including
    /// [`StemError::NothingDecodable`] when no track can be decoded.
    fn plan(&self, source: &Path) -> Result<StemPlan, StemError>;

    /// Write the WAV files of `plan` into a new folder next to the
    /// recording, never replacing a file, calling `progress` as the
    /// bytes go out. The recording is only read. On an error or a
    /// cancellation, nothing new is left behind.
    ///
    /// # Errors
    ///
    /// Why the files were not written.
    fn export(
        &self,
        plan: &StemPlan,
        progress: &mut dyn FnMut(StemProgress),
        cancel: &CancellationToken,
    ) -> Result<StemsExported, StemError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sentence_is_one_sentence_without_a_path() {
        let refusals = [
            StemRefusal::NeedsWindows {
                codec: "AAC".into(),
            },
            StemRefusal::NoDecoder {
                codec: "FLAC".into(),
            },
            StemRefusal::Unsupported {
                codec: "AAC".into(),
                what: "only AAC-LC is decoded",
            },
        ];
        let mut sentences: Vec<String> = refusals.iter().map(ToString::to_string).collect();
        sentences.extend(
            [
                StemError::SourceUnsupported,
                StemError::NotFinished,
                StemError::NoAudio,
                StemError::NothingDecodable(refusals[1].clone()),
                StemError::Unreadable,
                StemError::Unavailable,
                StemError::Denied,
                StemError::Full,
                StemError::NamesTaken,
                StemError::Cancelled,
                StemError::Changed,
                StemError::DecodeFailed,
                StemError::Failed,
            ]
            .iter()
            .map(ToString::to_string),
        );
        for sentence in sentences {
            assert!(sentence.ends_with('.'), "{sentence}");
            assert!(sentence.starts_with(char::is_uppercase), "{sentence}");
            assert!(!sentence.contains('/') && !sentence.contains('\\'));
        }
        assert_eq!(
            refusals[0].to_string(),
            "AAC tracks can be exported on Windows only."
        );
        assert_eq!(
            StemError::NothingDecodable(refusals[1].clone()).to_string(),
            "No audio track can be exported: Open Record cannot decode FLAC tracks yet."
        );
    }

    fn track(number: usize, output_len: u64, refused: Option<StemRefusal>) -> StemTrack {
        StemTrack {
            number,
            label: String::new(),
            file_name: format!("Track {number}.wav"),
            codec: "AAC".into(),
            channels: 2,
            sample_rate: 48_000,
            sample: refused.is_none().then_some(StemSample::F32),
            frames: 0,
            output_len,
            refused,
        }
    }

    #[test]
    fn a_plan_counts_only_the_tracks_it_exports() {
        let plan = StemPlan {
            source: PathBuf::from("clip.mkv"),
            source_len: 10,
            tracks: vec![
                track(1, 100, None),
                track(
                    2,
                    0,
                    Some(StemRefusal::NoDecoder {
                        codec: "FLAC".into(),
                    }),
                ),
                track(3, 50, None),
            ],
        };
        assert_eq!(plan.output_len(), 150);
        assert_eq!(
            plan.exported().map(|t| t.number).collect::<Vec<_>>(),
            [1, 3]
        );
    }

    #[test]
    fn progress_is_a_whole_percent_and_an_empty_export_is_done() {
        let at = |written, total| {
            StemProgress {
                file: 1,
                files: 1,
                written,
                total,
            }
            .percent()
        };
        assert_eq!(at(0, 200), 0);
        assert_eq!(at(199, 200), 99);
        assert_eq!(at(200, 200), 100);
        assert_eq!(at(300, 200), 100);
        assert_eq!(at(0, 0), 100);
        assert_eq!(at(u64::MAX / 2, u64::MAX), 49);
        assert_eq!(StemSample::I24.bytes(), 3);
        assert!(StemSample::F64.is_float() && !StemSample::I32.is_float());
    }
}
