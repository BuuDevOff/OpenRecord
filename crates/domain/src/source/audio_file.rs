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
    /// Whether the file plays from its start each time a scene placing it
    /// becomes active. Without it, it goes on from where it was.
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
}
