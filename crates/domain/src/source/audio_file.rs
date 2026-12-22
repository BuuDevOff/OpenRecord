//! Audio file sources (ADR-0274): a sound file placed in a scene.
//!
//! An audio file source names its file; the domain never opens it. It has
//! no picture: the audio engine plays it as an input of the routing
//! (ADR-0173), linked to the source by
//! `InputKind::SceneSource`, heard while a scene the program shows places
//! it and silent otherwise.

/// Settings of an audio file source.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AudioFile {
    /// UTF-8 path of the file, or `None` until one is chosen. The domain
    /// never opens it.
    pub file: Option<String>,
    /// Whether the file starts again at its end instead of going silent.
    pub looping: bool,
    /// Whether the file plays from its start each time it becomes heard,
    /// when a scene placing it becomes active. Without it, it plays on,
    /// silent while no active scene places it.
    pub restart_on_activate: bool,
}

impl Default for AudioFile {
    /// No file yet; loops, starts again when shown.
    fn default() -> Self {
        Self {
            file: None,
            looping: true,
            restart_on_activate: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_audio_file_has_no_file_loops_and_restarts() {
        let audio = AudioFile::default();
        assert_eq!(audio.file, None);
        assert!(audio.looping);
        assert!(audio.restart_on_activate);
    }

    #[test]
    fn the_path_is_checked_as_an_image_path_is() {
        use crate::scene::check::{source_kind, SourceProblem};
        use crate::scene::SceneError;
        use crate::source::SourceKind;

        let check = |file: Option<String>| {
            source_kind(&SourceKind::AudioFile(AudioFile {
                file,
                ..AudioFile::default()
            }))
        };
        let refused = |problem| Err(SceneError::InvalidSource(problem));
        assert_eq!(check(None), Ok(()));
        assert_eq!(check(Some("music/bed.wav".into())), Ok(()));
        assert_eq!(
            check(Some(String::new())),
            refused(SourceProblem::PathEmpty)
        );
        assert_eq!(
            check(Some("a".repeat(4097))),
            refused(SourceProblem::PathTooLong)
        );
        assert_eq!(
            check(Some("a\u{7}b.wav".into())),
            refused(SourceProblem::PathControlCharacter)
        );
    }
}
