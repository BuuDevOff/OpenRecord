//! The container a recording is written in (ADR-0123, ADR-0264).
//!
//! A recording is only ever written by the muxer in a container that
//! keeps what was written before a crash readable
//! ([`Container::survives_a_crash`]): fragmented MP4, Matroska and WebM.
//! Classic MP4 and MOV are chosen as [`RecordingContainer::ClassicMp4`]
//! and [`RecordingContainer::Mov`]: such a recording is written as
//! fragmented MP4 ([`RecordingContainer::container`]) under a journal that
//! names the classic container ([`RecordingContainer::journaled`]), and
//! finished in place at its stop ([`RecordingContainer::finished_as`]),
//! so a crash before then keeps every fragment. Converting a [`Container`]
//! the muxer would write refuses classic MP4 and MOV with
//! [`NotCrashSafe`], which says why. Whether the chosen container takes
//! the recording's codecs is answered by the matrix of ADR-0070
//! ([`RecordingContainer::check`]) before anything opens.
//!
//! The recorder names the file with [`RecordingContainer::extension`] and
//! asks the launcher for that container, so the extension, the bytes and
//! the recovery journal always agree.

use std::fmt;

use crate::ports::encoding::{AudioCodec, VideoCodec};
use crate::ports::muxing::{check_codecs, Codec, Container, Incompatibility};

/// A container a recording may be written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RecordingContainer {
    /// Fragmented MP4 (`.mp4`): readable up to its last complete fragment
    /// after a crash. What recordings were always written in.
    #[default]
    FragmentedMp4,
    /// Classic MP4 (`.mp4`), its `moov` at the end: written as fragmented
    /// MP4 and finished in place at its stop (ADR-0264).
    ClassicMp4,
    /// QuickTime (`.mov`): written as fragmented MP4 and finished in place
    /// at its stop (ADR-0264).
    Mov,
    /// Matroska (`.mkv`): readable up to its last complete cluster.
    Matroska,
    /// WebM (`.webm`): Matroska restricted to AV1, VP8 and VP9 video and
    /// Opus and Vorbis audio.
    WebM,
}

impl RecordingContainer {
    /// Every container a recording may use, the default first.
    pub const ALL: [Self; 5] = [
        Self::FragmentedMp4,
        Self::ClassicMp4,
        Self::Mov,
        Self::Matroska,
        Self::WebM,
    ];

    /// The container the muxer writes: fragmented MP4 for a recording
    /// finished as classic MP4 or MOV.
    #[must_use]
    pub const fn container(self) -> Container {
        match self {
            Self::FragmentedMp4 | Self::ClassicMp4 | Self::Mov => Container::FMp4,
            Self::Matroska => Container::Mkv,
            Self::WebM => Container::WebM,
        }
    }

    /// The classic container the recording is finished in at its stop,
    /// in place (ADR-0264); `None` for one left as it was written.
    #[must_use]
    pub const fn finished_as(self) -> Option<Container> {
        match self {
            Self::ClassicMp4 => Some(Container::Mp4),
            Self::Mov => Some(Container::Mov),
            Self::FragmentedMp4 | Self::Matroska | Self::WebM => None,
        }
    }

    /// The container its recovery journal names: the one it ends in.
    #[must_use]
    pub const fn journaled(self) -> Container {
        match self.finished_as() {
            Some(container) => container,
            None => self.container(),
        }
    }

    /// The extension of the recording's file, without the dot.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        self.journaled().extension()
    }

    /// The container's name as users read it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.journaled().name()
    }

    /// The short name the status line and refusals use: `MP4` (both MP4
    /// choices), `MOV`, `MKV`, `WebM`.
    #[must_use]
    pub const fn short_name(self) -> &'static str {
        match self {
            Self::FragmentedMp4 | Self::ClassicMp4 => "MP4",
            Self::Mov => "MOV",
            Self::Matroska => "MKV",
            Self::WebM => "WebM",
        }
    }

    /// The name a list of the choices shows, each its own: `MP4`,
    /// `Classic MP4`, `MOV`, `MKV`, `WebM`.
    #[must_use]
    pub const fn choice_name(self) -> &'static str {
        match self {
            Self::ClassicMp4 => "Classic MP4",
            other => other.short_name(),
        }
    }

    /// The choice whose recording ends in `container`
    /// ([`Self::journaled`]), to name a container that refused a codec.
    #[must_use]
    pub fn ending_in(container: Container) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|choice| choice.journaled() == container)
    }

    /// Check that this container takes a recording of `video` with one
    /// track of each of `audio`, by the matrix of ADR-0070: the container
    /// the recording ends in, then the one it is written in.
    ///
    /// # Errors
    ///
    /// The first codec, video first, that the container does not take.
    pub fn check(self, video: VideoCodec, audio: &[AudioCodec]) -> Result<(), Incompatibility> {
        let codecs =
            || std::iter::once(Codec::Video(video)).chain(audio.iter().copied().map(Codec::Audio));
        check_codecs(self.journaled(), codecs())?;
        check_codecs(self.container(), codecs())
    }
}

impl fmt::Display for RecordingContainer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl From<RecordingContainer> for Container {
    fn from(container: RecordingContainer) -> Self {
        container.container()
    }
}

impl TryFrom<Container> for RecordingContainer {
    type Error = NotCrashSafe;

    fn try_from(container: Container) -> Result<Self, Self::Error> {
        match container {
            Container::FMp4 => Ok(Self::FragmentedMp4),
            Container::Mkv => Ok(Self::Matroska),
            Container::WebM => Ok(Self::WebM),
            Container::Mp4 | Container::Mov => Err(NotCrashSafe(container)),
        }
    }
}

/// A container the muxer may not write a recording in: classic MP4 or
/// MOV, whose index (`moov`) is written only when the file is finished. A
/// recording chosen as either is written as fragmented MP4 and finished
/// in place ([`RecordingContainer::finished_as`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NotCrashSafe(pub Container);

impl fmt::Display for NotCrashSafe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "a recording cannot be written as {}: such a file is unreadable until it is \
             finished, so a crash would lose all of it; record to fragmented MP4 or \
             Matroska (MKV) instead",
            self.0
        )
    }
}

impl std::error::Error for NotCrashSafe {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::muxing::Fit;

    #[test]
    fn a_recording_takes_the_three_containers_that_survive_a_crash() {
        for container in Container::ALL {
            match RecordingContainer::try_from(container) {
                Ok(recording) => {
                    assert!(container.survives_a_crash(), "{container}");
                    assert_eq!(recording.container(), container);
                    assert_eq!(Container::from(recording), container);
                    assert_eq!(recording.extension(), container.extension());
                    assert_eq!(recording.to_string(), container.name());
                }
                Err(refused) => {
                    assert!(!container.survives_a_crash(), "{container}");
                    assert_eq!(refused, NotCrashSafe(container));
                }
            }
        }
        assert_eq!(
            RecordingContainer::ALL.map(RecordingContainer::extension),
            ["mp4", "mp4", "mov", "mkv", "webm"]
        );
        assert_eq!(
            RecordingContainer::ALL.map(RecordingContainer::short_name),
            ["MP4", "MP4", "MOV", "MKV", "WebM"]
        );
        assert_eq!(
            RecordingContainer::ALL.map(RecordingContainer::choice_name),
            ["MP4", "Classic MP4", "MOV", "MKV", "WebM"]
        );
        assert_eq!(
            RecordingContainer::default(),
            RecordingContainer::FragmentedMp4
        );
    }

    #[test]
    fn classic_mp4_and_mov_are_written_as_fragmented_mp4_and_finished_in_place() {
        use RecordingContainer::{ClassicMp4, FragmentedMp4, Matroska, Mov, WebM};
        for (recording, finished) in [(ClassicMp4, Container::Mp4), (Mov, Container::Mov)] {
            assert_eq!(recording.container(), Container::FMp4, "{recording}");
            assert!(recording.container().survives_a_crash());
            assert_eq!(recording.finished_as(), Some(finished));
            assert_eq!(recording.journaled(), finished);
            assert_eq!(recording.extension(), finished.extension());
            assert_eq!(recording.to_string(), finished.name());
        }
        for left in [FragmentedMp4, Matroska, WebM] {
            assert_eq!(left.finished_as(), None);
            assert_eq!(left.journaled(), left.container());
        }
        // Both matrices decide: what the recording is written in, and what
        // it ends in.
        assert!(ClassicMp4
            .check(VideoCodec::H264, &[AudioCodec::Aac])
            .is_ok());
        assert!(Mov.check(VideoCodec::Av1, &[AudioCodec::Aac]).is_ok());
        let flac = Mov
            .check(VideoCodec::Av1, &[AudioCodec::Aac, AudioCodec::Flac])
            .unwrap_err();
        assert_eq!(flac.codec, Codec::Audio(AudioCodec::Flac));
        // A refusal names the container the recording ends in.
        assert_eq!(flac.container, Container::Mov);
        for choice in RecordingContainer::ALL {
            assert_eq!(
                RecordingContainer::ending_in(choice.journaled()),
                Some(choice)
            );
        }
    }

    #[test]
    fn classic_mp4_and_mov_are_refused_by_name_with_the_reason() {
        for container in [Container::Mp4, Container::Mov] {
            let refused = RecordingContainer::try_from(container).unwrap_err();
            let sentence = refused.to_string();
            println!("{container}: {sentence}");
            assert!(
                sentence.starts_with(&format!("a recording cannot be written as {container}")),
                "{sentence}"
            );
            assert!(
                sentence.contains("a crash would lose all of it"),
                "{sentence}"
            );
            assert!(sentence.contains("fragmented MP4"), "{sentence}");
        }
    }

    #[test]
    fn the_matrix_decides_which_codecs_each_recording_container_takes() {
        use AudioCodec::{Aac, Flac, Opus, Pcm};
        use RecordingContainer::{FragmentedMp4, Matroska, WebM};
        use VideoCodec::{Av1, Hevc, H264};
        // What this repository encodes today: AV1 (rav1e), H.264 and HEVC
        // (NVENC), AAC (Media Foundation), FLAC and PCM.
        assert!(FragmentedMp4.check(H264, &[Aac, Aac]).is_ok());
        assert!(FragmentedMp4.check(Av1, &[]).is_ok());
        assert!(Matroska.check(Hevc, &[Aac, Flac, Pcm]).is_ok());
        assert!(WebM.check(Av1, &[Opus]).is_ok());
        assert!(WebM.check(Av1, &[]).is_ok());

        let refused = |container: RecordingContainer, video, audio: &[AudioCodec]| {
            let error = container.check(video, audio).unwrap_err();
            println!("{container} with {video:?} and {audio:?}: {error}");
            error
        };
        let h264 = refused(WebM, H264, &[]);
        assert_eq!(h264.codec, Codec::Video(H264));
        assert!(matches!(h264.fit, Fit::Incompatible(_)));
        assert!(h264.to_string().starts_with("H.264 in WebM: "));
        // The video is named first, before any audio track.
        assert_eq!(refused(WebM, Hevc, &[Aac]).codec, Codec::Video(Hevc));
        let aac = refused(WebM, Av1, &[Opus, Aac]);
        assert_eq!(aac.codec, Codec::Audio(Aac));
        assert!(aac.to_string().starts_with("AAC in WebM: "));
        let flac = refused(FragmentedMp4, H264, &[Aac, Flac]);
        assert_eq!(flac.codec, Codec::Audio(Flac));
        assert!(matches!(flac.fit, Fit::NotWritten(_)));
    }
}
