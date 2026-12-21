//! The container a recording is written in (ADR-0123).
//!
//! A recording may only be written in a container that keeps what was
//! written before a crash readable ([`Container::survives_a_crash`]):
//! fragmented MP4, Matroska and WebM. [`RecordingContainer`] holds exactly
//! those three, so a choice of classic MP4 or MOV cannot reach a
//! recording; converting one is refused with [`NotCrashSafe`], which says
//! why. Whether the chosen container takes the recording's codecs is
//! answered by the matrix of ADR-0070 ([`RecordingContainer::check`])
//! before anything opens.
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
    /// Matroska (`.mkv`): readable up to its last complete cluster.
    Matroska,
    /// WebM (`.webm`): Matroska restricted to AV1, VP8 and VP9 video and
    /// Opus and Vorbis audio.
    WebM,
}

impl RecordingContainer {
    /// Every container a recording may use, the default first.
    pub const ALL: [Self; 3] = [Self::FragmentedMp4, Self::Matroska, Self::WebM];

    /// The container the muxer writes.
    #[must_use]
    pub const fn container(self) -> Container {
        match self {
            Self::FragmentedMp4 => Container::FMp4,
            Self::Matroska => Container::Mkv,
            Self::WebM => Container::WebM,
        }
    }

    /// The extension of the recording's file, without the dot.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        self.container().extension()
    }

    /// The container's name as users read it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.container().name()
    }

    /// The short name the status line uses: `MP4`, `MKV`, `WebM`.
    #[must_use]
    pub const fn short_name(self) -> &'static str {
        match self {
            Self::FragmentedMp4 => "MP4",
            Self::Matroska => "MKV",
            Self::WebM => "WebM",
        }
    }

    /// Check that this container takes a recording of `video` with one
    /// track of each of `audio`, by the matrix of ADR-0070.
    ///
    /// # Errors
    ///
    /// The first codec, video first, that the container does not take.
    pub fn check(self, video: VideoCodec, audio: &[AudioCodec]) -> Result<(), Incompatibility> {
        check_codecs(
            self.container(),
            std::iter::once(Codec::Video(video)).chain(audio.iter().copied().map(Codec::Audio)),
        )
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

/// A container a recording may not use: classic MP4 or MOV, whose index
/// (`moov`) is written only when the file is finished.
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
            ["mp4", "mkv", "webm"]
        );
        assert_eq!(
            RecordingContainer::ALL.map(RecordingContainer::short_name),
            ["MP4", "MKV", "WebM"]
        );
        assert_eq!(
            RecordingContainer::default(),
            RecordingContainer::FragmentedMp4
        );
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
