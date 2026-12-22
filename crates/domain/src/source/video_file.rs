//! Video file sources (ADR-0193): a video file played on the canvas.
//!
//! A video file source names its file; the domain never opens it. Which
//! moment of the file shows is a pure function of the playing time since
//! the source started ([`VideoFile::playhead`]), so the preview and the
//! program canvas agree on it for the same clock, and a test needs no
//! clock and no decoder.

/// Settings of a video file source.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct VideoFile {
    /// UTF-8 path of the file, or `None` until one is chosen. The domain
    /// never opens it.
    pub file: Option<String>,
    /// Whether the video starts again at its end instead of keeping its
    /// last picture.
    pub looping: bool,
    /// Whether the video starts from its beginning each time its scene
    /// becomes active. Without it, the video goes on from where it was
    /// when its scene stopped showing it.
    pub restart_on_activate: bool,
    /// Whether the video is paused: it keeps the picture it showed when
    /// paused, and goes on from there when played again.
    pub paused: bool,
}

impl Default for VideoFile {
    /// No file yet; loops, starts again when shown, plays.
    fn default() -> Self {
        Self {
            file: None,
            looping: true,
            restart_on_activate: true,
            paused: false,
        }
    }
}

/// Where a video is at one moment of its playing time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Playhead {
    /// The time in the file to show, in nanoseconds from its start.
    pub at_ns: u64,
    /// How many times the video started again from its beginning to get
    /// there.
    pub loops: u64,
    /// Whether a video that does not loop has reached its end and keeps
    /// its last picture.
    pub ended: bool,
}

impl VideoFile {
    /// Whether `other` differs from these settings by the pause switch
    /// alone, which a running video follows without starting again.
    #[must_use]
    pub fn differs_only_by_pause(&self, other: &Self) -> bool {
        self.file == other.file
            && self.looping == other.looping
            && self.restart_on_activate == other.restart_on_activate
    }

    /// The moment of the file shown after `played_ns` nanoseconds of
    /// playing time, for a file `duration_ns` long (`None` while the
    /// length is not known yet). A looping video wraps around its length;
    /// one that does not loop stops at its end. A file of length 0 stays
    /// at its start.
    #[must_use]
    pub fn playhead(&self, played_ns: u64, duration_ns: Option<u64>) -> Playhead {
        match duration_ns {
            None => Playhead {
                at_ns: played_ns,
                loops: 0,
                ended: false,
            },
            Some(0) => Playhead {
                at_ns: 0,
                loops: 0,
                ended: !self.looping,
            },
            Some(length) if self.looping => Playhead {
                at_ns: played_ns % length,
                loops: played_ns / length,
                ended: false,
            },
            Some(length) => Playhead {
                at_ns: played_ns.min(length),
                loops: 0,
                ended: played_ns >= length,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: u64 = 1_000_000_000;

    #[test]
    fn a_new_video_file_loops_restarts_and_plays() {
        let video = VideoFile::default();
        assert_eq!(video.file, None);
        assert!(video.looping);
        assert!(video.restart_on_activate);
        assert!(!video.paused);
    }

    #[test]
    fn a_looping_video_wraps_around_its_length() {
        let video = VideoFile::default();
        let length = Some(2 * SECOND);
        assert_eq!(
            video.playhead(0, length),
            Playhead {
                at_ns: 0,
                loops: 0,
                ended: false
            }
        );
        assert_eq!(video.playhead(2 * SECOND - 1, length).at_ns, 2 * SECOND - 1);
        let wrapped = video.playhead(5 * SECOND + 7, length);
        assert_eq!(wrapped.at_ns, SECOND + 7);
        assert_eq!(wrapped.loops, 2);
        assert!(!wrapped.ended);
    }

    #[test]
    fn a_video_that_does_not_loop_stops_at_its_end() {
        let video = VideoFile {
            looping: false,
            ..VideoFile::default()
        };
        let length = Some(2 * SECOND);
        assert!(!video.playhead(2 * SECOND - 1, length).ended);
        let end = video.playhead(9 * SECOND, length);
        assert_eq!(
            end,
            Playhead {
                at_ns: 2 * SECOND,
                loops: 0,
                ended: true
            }
        );
    }

    #[test]
    fn an_unknown_or_empty_length_never_wraps() {
        let video = VideoFile::default();
        assert_eq!(video.playhead(9 * SECOND, None).at_ns, 9 * SECOND);
        assert_eq!(video.playhead(9 * SECOND, Some(0)).at_ns, 0);
        let once = VideoFile {
            looping: false,
            ..VideoFile::default()
        };
        assert!(once.playhead(0, Some(0)).ended);
    }

    #[test]
    fn the_path_is_checked_as_an_image_path_is() {
        use crate::scene::check::{source_kind, SourceProblem};
        use crate::scene::SceneError;
        use crate::source::SourceKind;

        let check = |file: Option<String>| {
            source_kind(&SourceKind::VideoFile(VideoFile {
                file,
                ..VideoFile::default()
            }))
        };
        let refused = |problem| Err(SceneError::InvalidSource(problem));
        assert_eq!(check(None), Ok(()));
        assert_eq!(check(Some("clips/intro.mkv".into())), Ok(()));
        assert_eq!(
            check(Some(String::new())),
            refused(SourceProblem::PathEmpty)
        );
        assert_eq!(
            check(Some("v".repeat(4097))),
            refused(SourceProblem::PathTooLong)
        );
        assert_eq!(
            check(Some("a\u{7}b.mp4".into())),
            refused(SourceProblem::PathControlCharacter)
        );
    }

    #[test]
    fn only_the_pause_switch_is_followed_in_place() {
        let video = VideoFile {
            file: Some("clip.mp4".into()),
            ..VideoFile::default()
        };
        let paused = VideoFile {
            paused: true,
            ..video.clone()
        };
        assert!(video.differs_only_by_pause(&paused));
        let other_file = VideoFile {
            file: Some("other.mp4".into()),
            ..paused.clone()
        };
        assert!(!video.differs_only_by_pause(&other_file));
        let once = VideoFile {
            looping: false,
            ..video.clone()
        };
        assert!(!video.differs_only_by_pause(&once));
        let resume = VideoFile {
            restart_on_activate: false,
            ..video.clone()
        };
        assert!(!video.differs_only_by_pause(&resume));
    }
}
