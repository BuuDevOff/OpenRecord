//! Codec and container compatibility matrix (ADR-0070).
//!
//! Which video and audio codecs each [`Container`] takes, answered from a
//! table before anything is written: [`fit`] for one codec, [`check_codecs`]
//! and [`check_combination`] for what a file would hold, [`check_tracks`]
//! for the tracks given to [`MuxingPort::open`]. A muxer refuses a
//! combination that is not [`Fit::Written`] before it writes a byte, and so
//! does the recording service before it opens an encoder.
//!
//! The table says what Open Record's muxer writes. [`Fit::Incompatible`]
//! marks what the container format itself does not hold (WebM's codec
//! list); [`Fit::NotWritten`] marks what Open Record does not write there,
//! whatever the format allows. Whether this repository can encode a codec
//! at all is a separate question, answered by [`Codec::encoded_by`].
//!
//! [`MuxingPort::open`]: super::MuxingPort::open

use std::fmt;

use super::{Container, TrackConfig};
use crate::ports::encoding::{AudioCodec, VideoCodec};

impl Container {
    /// Every container, in the order of the documented table.
    pub const ALL: [Self; 5] = [Self::Mp4, Self::FMp4, Self::Mov, Self::Mkv, Self::WebM];

    /// The container's name as users read it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Mp4 => "MP4",
            Self::FMp4 => "fragmented MP4",
            Self::Mov => "QuickTime (MOV)",
            Self::Mkv => "Matroska (MKV)",
            Self::WebM => "WebM",
        }
    }

    /// The usual file extension, without the dot.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Mp4 | Self::FMp4 => "mp4",
            Self::Mov => "mov",
            Self::Mkv => "mkv",
            Self::WebM => "webm",
        }
    }

    /// Whether what was written before a crash can be recovered: true for
    /// fragmented MP4 (up to its last complete fragment) and for Matroska
    /// and WebM (up to their last complete cluster). A classic MP4 or MOV
    /// file is unreadable until its `moov` is written at the end, so a
    /// recording never uses one (ADR-0070).
    #[must_use]
    pub const fn survives_a_crash(self) -> bool {
        matches!(self, Self::FMp4 | Self::Mkv | Self::WebM)
    }
}

impl fmt::Display for Container {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The codec of one track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Codec {
    /// A video codec.
    Video(VideoCodec),
    /// An audio codec.
    Audio(AudioCodec),
}

impl Codec {
    /// Every codec, video first, in the order of the documented table.
    pub const ALL: [Self; 9] = [
        Self::Video(VideoCodec::Av1),
        Self::Video(VideoCodec::H264),
        Self::Video(VideoCodec::Hevc),
        Self::Video(VideoCodec::Vp8),
        Self::Video(VideoCodec::Vp9),
        Self::Audio(AudioCodec::Aac),
        Self::Audio(AudioCodec::Opus),
        Self::Audio(AudioCodec::Flac),
        Self::Audio(AudioCodec::Pcm),
    ];

    /// The codec's name as users read it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Video(VideoCodec::Av1) => "AV1",
            Self::Video(VideoCodec::H264) => "H.264",
            Self::Video(VideoCodec::Hevc) => "HEVC",
            Self::Video(VideoCodec::Vp8) => "VP8",
            Self::Video(VideoCodec::Vp9) => "VP9",
            Self::Audio(AudioCodec::Aac) => "AAC",
            Self::Audio(AudioCodec::Opus) => "Opus",
            Self::Audio(AudioCodec::Flac) => "FLAC",
            Self::Audio(AudioCodec::Pcm) => "PCM",
        }
    }

    /// The encoders of this repository that produce the codec today, or
    /// `None` when none does yet: such a track can only be muxed from
    /// packets encoded elsewhere. This is what the repository ships, kept
    /// by hand with the table; what a machine offers at run time is in
    /// each backend's `BackendDescriptor`.
    #[must_use]
    pub const fn encoded_by(self) -> Option<&'static str> {
        match self {
            Self::Video(VideoCodec::Av1) => {
                Some("NVENC (Windows, GeForce RTX 40 and later), rav1e (software, every platform)")
            }
            Self::Video(VideoCodec::H264 | VideoCodec::Hevc) => {
                Some("NVENC (Windows, Linux, NVIDIA), Media Foundation (Windows), VA-API (Linux), VideoToolbox (macOS)")
            }
            Self::Video(VideoCodec::Vp8 | VideoCodec::Vp9) => Some("Media Foundation (Windows)"),
            Self::Audio(AudioCodec::Aac) => {
                Some("Media Foundation (Windows), AudioToolbox (macOS), the FFmpeg installed on the computer (Linux, mono and stereo)")
            }
            Self::Audio(AudioCodec::Flac | AudioCodec::Pcm) => {
                Some("Open Record (software, every platform)")
            }
            Self::Audio(AudioCodec::Opus) => Some("libopus (software, every platform)"),
        }
    }
}

impl fmt::Display for Codec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl From<VideoCodec> for Codec {
    fn from(codec: VideoCodec) -> Self {
        Self::Video(codec)
    }
}

impl From<AudioCodec> for Codec {
    fn from(codec: AudioCodec) -> Self {
        Self::Audio(codec)
    }
}

/// How a codec stands in a container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// The muxer writes the codec into the container.
    Written,
    /// Open Record does not write the codec into the container (yet); the
    /// reason says why, and which container to use instead when another
    /// one takes the codec.
    NotWritten(&'static str),
    /// The container format does not hold the codec; the reason says
    /// which codecs it holds.
    Incompatible(&'static str),
}

impl Fit {
    /// Whether the muxer writes the codec into the container.
    #[must_use]
    pub const fn is_written(self) -> bool {
        matches!(self, Self::Written)
    }

    /// Why the codec does not go into the container; `None` when it does.
    #[must_use]
    pub const fn reason(self) -> Option<&'static str> {
        match self {
            Self::Written => None,
            Self::NotWritten(reason) | Self::Incompatible(reason) => Some(reason),
        }
    }
}

/// How `codec` stands in `container`.
#[must_use]
pub const fn fit(container: Container, codec: Codec) -> Fit {
    match codec {
        Codec::Video(video) => video_fit(container, video),
        Codec::Audio(audio) => audio_fit(container, audio),
    }
}

/// How the video codec `codec` stands in `container`.
#[must_use]
pub const fn video_fit(container: Container, codec: VideoCodec) -> Fit {
    use Container::{FMp4, Mkv, Mov, Mp4, WebM};
    use VideoCodec::{Av1, Hevc, Vp8, Vp9, H264};
    match (container, codec) {
        (_, Av1) | (Mp4 | FMp4 | Mov | Mkv, H264 | Hevc) | (Mkv | WebM, Vp8 | Vp9) => Fit::Written,
        (WebM, H264) => Fit::Incompatible(
            "WebM holds AV1, VP8 or VP9 video, not H.264: write Matroska (.mkv) instead",
        ),
        (WebM, Hevc) => Fit::Incompatible(
            "WebM holds AV1, VP8 or VP9 video, not HEVC: write Matroska (.mkv) instead",
        ),
        (Mp4 | FMp4 | Mov, Vp8) => Fit::NotWritten(
            "the MP4 and QuickTime writers write AV1, H.264 and HEVC video, not VP8: \
             write Matroska (.mkv) or WebM instead",
        ),
        (Mp4 | FMp4 | Mov, Vp9) => Fit::NotWritten(
            "the MP4 and QuickTime writers write AV1, H.264 and HEVC video, not VP9: \
             write Matroska (.mkv) or WebM instead",
        ),
    }
}

/// How the audio codec `codec` stands in `container`.
#[must_use]
pub const fn audio_fit(container: Container, codec: AudioCodec) -> Fit {
    use AudioCodec::{Aac, Flac, Opus, Pcm};
    use Container::{FMp4, Mkv, Mov, Mp4, WebM};
    match (container, codec) {
        (Mp4 | FMp4 | Mov | Mkv, Aac) | (Mp4 | FMp4 | Mkv | WebM, Opus) | (Mkv, Flac | Pcm) => {
            Fit::Written
        }
        (WebM, Aac) => Fit::Incompatible(
            "WebM holds Opus or Vorbis audio, not AAC: write Matroska (.mkv) instead",
        ),
        (WebM, Flac) => Fit::Incompatible(
            "WebM holds Opus or Vorbis audio, not FLAC: write Matroska (.mkv) instead",
        ),
        (WebM, Pcm) => Fit::Incompatible(
            "WebM holds Opus or Vorbis audio, not PCM: write Matroska (.mkv) instead",
        ),
        (Mov, Opus) => Fit::NotWritten(
            "the QuickTime writer writes AAC audio only, not Opus: \
             write MP4, Matroska (.mkv) or WebM instead",
        ),
        (Mp4 | FMp4 | Mov, Flac) => Fit::NotWritten(
            "the MP4 and QuickTime writers do not write FLAC: \
             write Matroska (.mkv) instead",
        ),
        (Mp4 | FMp4 | Mov, Pcm) => Fit::NotWritten(
            "the MP4 and QuickTime writers do not write PCM: \
             write Matroska (.mkv) instead",
        ),
    }
}

/// A codec that cannot go into a container, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Incompatibility {
    /// The container asked for.
    pub container: Container,
    /// The first codec it does not take.
    pub codec: Codec,
    /// How the codec stands there: [`Fit::NotWritten`] or
    /// [`Fit::Incompatible`].
    pub fit: Fit,
}

impl Incompatibility {
    /// Why the codec does not go into the container.
    #[must_use]
    pub fn reason(&self) -> &'static str {
        self.fit.reason().unwrap_or_default()
    }
}

impl fmt::Display for Incompatibility {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} in {}: {}", self.codec, self.container, self.reason())
    }
}

impl std::error::Error for Incompatibility {}

/// Check that `container` takes every codec of `codecs`; the first one it
/// does not take is the error.
///
/// # Errors
///
/// The first codec whose [`fit`] is not [`Fit::Written`].
pub fn check_codecs(
    container: Container,
    codecs: impl IntoIterator<Item = Codec>,
) -> Result<(), Incompatibility> {
    for codec in codecs {
        let fit = fit(container, codec);
        if !fit.is_written() {
            return Err(Incompatibility {
                container,
                codec,
                fit,
            });
        }
    }
    Ok(())
}

/// Whether a file with an optional `video` track and an optional `audio`
/// track goes into `container`; the video is checked first.
///
/// # Errors
///
/// The first of the two codecs that `container` does not take.
pub fn check_combination(
    container: Container,
    video: Option<VideoCodec>,
    audio: Option<AudioCodec>,
) -> Result<(), Incompatibility> {
    check_codecs(
        container,
        video
            .map(Codec::Video)
            .into_iter()
            .chain(audio.map(Codec::Audio)),
    )
}

/// Check the codecs of `tracks` against `container`, in track order. The
/// track layout (how many tracks, video first) is checked by the writer.
///
/// # Errors
///
/// The first track whose codec `container` does not take.
pub fn check_tracks(container: Container, tracks: &[TrackConfig]) -> Result<(), Incompatibility> {
    check_codecs(
        container,
        tracks.iter().map(|track| match track {
            TrackConfig::Video(video) => Codec::Video(video.codec),
            TrackConfig::Audio(audio) => Codec::Audio(audio.codec),
        }),
    )
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use bytes::Bytes;
    use openrecord_media_core::{ColorSpace, FrameRate};

    use super::*;
    use crate::ports::muxing::{AudioTrackConfig, MuxError, VideoTrackConfig};

    /// Short cell names of the table: W written, N not written, X
    /// incompatible.
    fn cell(fit: Fit) -> char {
        match fit {
            Fit::Written => 'W',
            Fit::NotWritten(_) => 'N',
            Fit::Incompatible(_) => 'X',
        }
    }

    /// The whole matrix, one row per codec in [`Codec::ALL`] order, one
    /// column per container in [`Container::ALL`] order.
    const EXPECTED: [(Codec, &str); 9] = [
        (Codec::Video(VideoCodec::Av1), "WWWWW"),
        (Codec::Video(VideoCodec::H264), "WWWWX"),
        (Codec::Video(VideoCodec::Hevc), "WWWWX"),
        (Codec::Video(VideoCodec::Vp8), "NNNWW"),
        (Codec::Video(VideoCodec::Vp9), "NNNWW"),
        (Codec::Audio(AudioCodec::Aac), "WWWWX"),
        (Codec::Audio(AudioCodec::Opus), "WWNWW"),
        (Codec::Audio(AudioCodec::Flac), "NNNWX"),
        (Codec::Audio(AudioCodec::Pcm), "NNNWX"),
    ];

    #[test]
    fn every_codec_and_container_has_the_expected_fit() {
        assert_eq!(
            EXPECTED.map(|(codec, _)| codec),
            Codec::ALL,
            "rows in table order"
        );
        for (codec, row) in EXPECTED {
            let got: String = Container::ALL
                .iter()
                .map(|&container| cell(fit(container, codec)))
                .collect();
            assert_eq!(got, row, "{codec}");
        }
    }

    #[test]
    fn only_webm_marks_a_codec_incompatible_with_its_format() {
        for codec in Codec::ALL {
            for container in Container::ALL {
                if let Fit::Incompatible(reason) = fit(container, codec) {
                    assert_eq!(container, Container::WebM, "{codec} in {container}");
                    assert!(reason.starts_with("WebM holds"), "{reason}");
                }
            }
        }
    }

    #[test]
    fn every_refusal_names_the_codec_it_refuses() {
        let mut refusals = 0;
        for codec in Codec::ALL {
            for container in Container::ALL {
                let fit = fit(container, codec);
                assert_eq!(fit.is_written(), fit.reason().is_none());
                let Some(reason) = fit.reason() else {
                    continue;
                };
                refusals += 1;
                assert!(
                    reason.contains(codec.name()),
                    "{codec} in {container}: {reason}"
                );
            }
        }
        assert_eq!(refusals, 45 - 27, "27 of the 45 cells are written");
    }

    #[test]
    fn fmp4_and_classic_mp4_take_the_same_codecs() {
        for codec in Codec::ALL {
            assert_eq!(
                fit(Container::FMp4, codec),
                fit(Container::Mp4, codec),
                "{codec}"
            );
            // QuickTime too, but for Opus.
            assert_eq!(
                fit(Container::Mp4, codec).is_written(),
                fit(Container::Mov, codec).is_written() || codec == AudioCodec::Opus.into(),
                "{codec}"
            );
        }
    }

    #[test]
    fn the_typed_lookups_agree_with_the_codec_lookup() {
        for container in Container::ALL {
            for video in [
                VideoCodec::Av1,
                VideoCodec::H264,
                VideoCodec::Hevc,
                VideoCodec::Vp8,
                VideoCodec::Vp9,
            ] {
                assert_eq!(video_fit(container, video), fit(container, video.into()));
            }
            for audio in [
                AudioCodec::Aac,
                AudioCodec::Opus,
                AudioCodec::Flac,
                AudioCodec::Pcm,
            ] {
                assert_eq!(audio_fit(container, audio), fit(container, audio.into()));
            }
        }
    }

    #[test]
    fn every_video_audio_and_container_combination_is_answered() {
        let videos = [
            None,
            Some(VideoCodec::Av1),
            Some(VideoCodec::H264),
            Some(VideoCodec::Hevc),
            Some(VideoCodec::Vp8),
            Some(VideoCodec::Vp9),
        ];
        let audios = [
            None,
            Some(AudioCodec::Aac),
            Some(AudioCodec::Opus),
            Some(AudioCodec::Flac),
            Some(AudioCodec::Pcm),
        ];
        let mut written = 0;
        for container in Container::ALL {
            for video in videos {
                for audio in audios {
                    let answer = check_combination(container, video, audio);
                    let video_fit = video.map(|codec| video_fit(container, codec));
                    let audio_fit = audio.map(|codec| audio_fit(container, codec));
                    match (video_fit, audio_fit) {
                        (Some(fit), _) if !fit.is_written() => assert_eq!(
                            answer,
                            Err(Incompatibility {
                                container,
                                codec: Codec::Video(video.unwrap()),
                                fit
                            }),
                            "the video is checked first"
                        ),
                        (_, Some(fit)) if !fit.is_written() => assert_eq!(
                            answer,
                            Err(Incompatibility {
                                container,
                                codec: Codec::Audio(audio.unwrap()),
                                fit
                            })
                        ),
                        _ => {
                            assert_eq!(answer, Ok(()));
                            written += 1;
                        }
                    }
                }
            }
        }
        // Per container, (written video + none) x (written audio + none).
        // MP4, fMP4: 4 x 3; MOV: 4 x 2; MKV: 6 x 5; WebM: 4 x 2.
        assert_eq!(written, 12 + 12 + 8 + 30 + 8);
    }

    #[test]
    fn the_three_named_video_codecs_meet_every_audio_codec() {
        // TASK 7.5b: AV1, H.264, HEVC x AAC, PCM, Opus, FLAC x the five
        // containers, by name.
        let written = |container, video, audio| {
            check_combination(container, Some(video), Some(audio)).is_ok()
        };
        for video in [VideoCodec::Av1, VideoCodec::H264, VideoCodec::Hevc] {
            for container in [Container::Mp4, Container::FMp4, Container::Mov] {
                assert!(written(container, video, AudioCodec::Aac));
                for audio in [AudioCodec::Flac, AudioCodec::Pcm] {
                    assert!(!written(container, video, audio), "{video:?} {audio:?}");
                }
                assert_eq!(
                    written(container, video, AudioCodec::Opus),
                    container != Container::Mov,
                    "{video:?} in {container}"
                );
            }
            for audio in [
                AudioCodec::Aac,
                AudioCodec::Opus,
                AudioCodec::Flac,
                AudioCodec::Pcm,
            ] {
                assert!(written(Container::Mkv, video, audio), "{video:?} {audio:?}");
            }
            let webm_video = video == VideoCodec::Av1;
            assert_eq!(
                written(Container::WebM, video, AudioCodec::Opus),
                webm_video
            );
            for audio in [AudioCodec::Aac, AudioCodec::Flac, AudioCodec::Pcm] {
                assert!(!written(Container::WebM, video, audio));
            }
        }
    }

    #[test]
    fn refusals_read_as_one_sentence_and_become_unsupported_mux_errors() {
        let refused = check_combination(
            Container::WebM,
            Some(VideoCodec::Av1),
            Some(AudioCodec::Aac),
        )
        .unwrap_err();
        assert_eq!(refused.codec, Codec::Audio(AudioCodec::Aac));
        assert_eq!(
            refused.to_string(),
            "AAC in WebM: WebM holds Opus or Vorbis audio, not AAC: \
             write Matroska (.mkv) instead"
        );
        let error = MuxError::from(refused);
        assert!(matches!(&error, MuxError::Unsupported(_)));
        assert_eq!(
            error.to_string(),
            format!("unsupported: {refused}"),
            "the mux error carries the whole sentence"
        );
    }

    #[test]
    fn tracks_are_checked_in_their_order() {
        let video = VideoTrackConfig {
            codec: VideoCodec::H264,
            width: 16,
            height: 16,
            frame_rate: FrameRate::FPS_30,
            timescale: 90_000,
            codec_config: None,
            color_space: ColorSpace::BT709_SDR,
        };
        let audio = |codec| {
            TrackConfig::Audio(AudioTrackConfig {
                codec,
                sample_rate: 48_000,
                channels: 2,
                timescale: 48_000,
                codec_config: Some(Bytes::from_static(&[0x11, 0x90])),
                priming_samples: 0,
                frame_samples: 1024,
                name: String::new(),
                language: *b"und",
                default: false,
                avg_bitrate: 0,
                max_bitrate: 0,
            })
        };
        let tracks = [
            TrackConfig::Video(video),
            audio(AudioCodec::Aac),
            audio(AudioCodec::Flac),
            audio(AudioCodec::Pcm),
        ];
        assert_eq!(check_tracks(Container::Mp4, &tracks[..2]), Ok(()));
        assert_eq!(check_tracks(Container::Mkv, &tracks), Ok(()));
        let refused = check_tracks(Container::Mp4, &tracks).unwrap_err();
        assert_eq!(refused.codec, Codec::Audio(AudioCodec::Flac), "first one");
        assert_eq!(
            check_tracks(Container::WebM, &tracks).unwrap_err().codec,
            Codec::Video(VideoCodec::H264)
        );
        assert_eq!(check_tracks(Container::WebM, &[]), Ok(()));
    }

    #[test]
    fn codecs_without_an_encoder_here_are_marked() {
        let encoded: Vec<_> = Codec::ALL
            .into_iter()
            .filter(|codec| codec.encoded_by().is_some())
            .map(Codec::name)
            .collect();
        assert_eq!(
            encoded,
            ["AV1", "H.264", "HEVC", "VP8", "VP9", "AAC", "Opus", "FLAC", "PCM"]
        );
    }

    #[test]
    fn names_and_extensions() {
        let names = Container::ALL.map(Container::name);
        assert_eq!(
            names,
            [
                "MP4",
                "fragmented MP4",
                "QuickTime (MOV)",
                "Matroska (MKV)",
                "WebM"
            ]
        );
        assert_eq!(
            Container::ALL.map(Container::extension),
            ["mp4", "mp4", "mov", "mkv", "webm"]
        );
        assert_eq!(Container::Mkv.to_string(), "Matroska (MKV)");
        assert_eq!(Codec::from(VideoCodec::Hevc).to_string(), "HEVC");
    }

    /// The matrix as the Markdown table of `docs/formats.md` and ADR-0070.
    fn markdown_table() -> String {
        let mut table = String::from("| Codec | Encoder in Open Record |");
        for container in Container::ALL {
            write!(table, " {container} |").unwrap();
        }
        table.push_str("\n| --- | --- |");
        table.push_str(&" :---: |".repeat(Container::ALL.len()));
        table.push('\n');
        for codec in Codec::ALL {
            write!(
                table,
                "| {codec} | {} |",
                codec.encoded_by().unwrap_or("none yet")
            )
            .unwrap();
            for container in Container::ALL {
                let word = match fit(container, codec) {
                    Fit::Written => "yes",
                    Fit::NotWritten(_) => "not written",
                    Fit::Incompatible(_) => "no (format)",
                };
                write!(table, " {word} |").unwrap();
            }
            table.push('\n');
        }
        table
    }

    #[test]
    fn the_documented_tables_match_the_code() {
        let table = markdown_table();
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/");
        for doc in ["formats.md", "adr/0070-classic-mp4-and-mov-writers.md"] {
            let text = std::fs::read_to_string(format!("{root}{doc}")).unwrap();
            assert!(
                text.contains(&table),
                "{doc} must hold the matrix as the code has it:\n{table}"
            );
        }
    }
}
