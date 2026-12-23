//! Sound decoded by the system, and sound that follows a picture
//! (ADR-0304, proposed).
//!
//! - [`AudioFileDecoder`] reads the audio of files the engine does not
//!   read itself (it reads WAV, ADR-0173): MP3, AAC, FLAC and the audio
//!   track of video files, through the system's decoders. Whatever the
//!   file holds, the decoder gives [`DECODED_CHANNELS`] channels at the
//!   engine's rate.
//! - [`SoundTimeline`] says which file a source of the scenes plays and
//!   since when, on the media clock: the input that shows a video or a
//!   playlist writes it, and the engine plays that file's sound in step
//!   with the picture, as the stream behind [`followed_sound_endpoint`].
//!
//! Paths are user data: none reaches a `Debug` output or an endpoint
//! identifier.

use std::fmt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use super::files::AUDIO_FILE_ENDPOINT_PREFIX;
use super::{SourceKey, ENGINE_SAMPLE_RATE};
use crate::ports::audio::AudioEndpointId;

/// Channels every decoder gives: left and right.
pub const DECODED_CHANNELS: u16 = 2;

/// Frames per second every decoder gives.
pub const DECODED_RATE: u32 = ENGINE_SAMPLE_RATE;

/// Opens the audio of files the engine cannot read itself.
pub trait AudioFileDecoder: Send + Sync {
    /// Open the first audio track of the file at `path`, at its start.
    ///
    /// # Errors
    ///
    /// Why it cannot be heard, in one sentence that does not repeat the
    /// path: the file is missing or cannot be read, holds no audio, or
    /// this system has no decoder for its format.
    fn open(&self, path: &Path) -> Result<Box<dyn DecodedAudio>, String>;
}

/// The audio of an open file, read by one thread at a time.
pub trait DecodedAudio: Send {
    /// Fill `out`, interleaved samples of [`DECODED_CHANNELS`] channels
    /// at [`DECODED_RATE`], from where the last read ended. Returns the
    /// frames written: fewer than asked only at the end of the file, and
    /// 0 past it.
    ///
    /// # Errors
    ///
    /// Why decoding stopped, in one sentence that does not repeat the
    /// path.
    fn read(&mut self, out: &mut [f32]) -> Result<usize, String>;

    /// Go to frame `frame`, counted at [`DECODED_RATE`] from the start of
    /// the file: the next read starts there.
    ///
    /// # Errors
    ///
    /// Why the file cannot be read from there, in one sentence that does
    /// not repeat the path.
    fn seek(&mut self, frame: u64) -> Result<(), String>;
}

/// One file of a [`SoundTimeline`].
#[derive(Clone, PartialEq, Eq)]
pub struct SoundCue {
    /// The file. Never logged.
    pub path: String,
    /// When the start of the file plays, or would have played, in
    /// nanoseconds of the media clock.
    pub origin_ns: i64,
    /// The cue is heard from this instant of the media clock on, until
    /// the next cue is.
    pub from_ns: i64,
}

impl fmt::Debug for SoundCue {
    // The path is user data: left out.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SoundCue")
            .field("origin_ns", &self.origin_ns)
            .field("from_ns", &self.from_ns)
            .finish_non_exhaustive()
    }
}

/// What a source plays, and what it plays next, on the media clock.
///
/// The input that shows the source replaces the whole list whenever it
/// changes; the engine's reader thread looks at it a few hundred times a
/// second. An empty list is silence: nothing shows the source, or it is
/// paused.
#[derive(Debug, Default)]
pub struct SoundTimeline {
    cues: Mutex<Arc<[SoundCue]>>,
    /// Whether something shows the source, playing or paused.
    shown: AtomicBool,
}

impl SoundTimeline {
    /// Play `cues`, in the order they start.
    pub fn set(&self, cues: Vec<SoundCue>) {
        let mut held = self.lock();
        if held[..] != cues[..] {
            *held = cues.into();
        }
    }

    /// Say whether something shows the source, playing or paused.
    pub fn show(&self, shown: bool) {
        self.shown.store(shown, Ordering::Release);
    }

    /// Whether something shows the source, playing or paused. When nothing
    /// does, its files are let go of, and tried again once it is shown.
    #[must_use]
    pub fn is_shown(&self) -> bool {
        self.shown.load(Ordering::Acquire)
    }

    /// What plays, in the order the cues start.
    #[must_use]
    pub fn cues(&self) -> Arc<[SoundCue]> {
        Arc::clone(&self.lock())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Arc<[SoundCue]>> {
        self.cues.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The cue of `cues` heard at media time `at_ns`, and when the next one
/// starts.
#[must_use]
pub fn cue_at(cues: &[SoundCue], at_ns: i64) -> (Option<&SoundCue>, Option<i64>) {
    let next = cues.partition_point(|cue| cue.from_ns <= at_ns);
    (
        next.checked_sub(1).map(|current| &cues[current]),
        cues.get(next).map(|cue| cue.from_ns),
    )
}

/// The sound of a source of the scenes, followed by the engine.
#[derive(Debug, Clone)]
pub struct FollowedSound {
    /// The source of the plan that plays it.
    pub key: SourceKey,
    /// What it plays.
    pub timeline: Arc<SoundTimeline>,
}

/// The pseudo-endpoint of the sound `key` follows. It is an audio file
/// endpoint ([`is_audio_file_endpoint`](super::is_audio_file_endpoint)):
/// one stream per source, whatever files it plays in turn.
#[must_use]
pub fn followed_sound_endpoint(key: SourceKey) -> AudioEndpointId {
    AudioEndpointId::new(format!("{AUDIO_FILE_ENDPOINT_PREFIX}{}:followed", key.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::audio_engine::{audio_file_endpoint, is_audio_file_endpoint};

    fn cue(path: &str, from_ns: i64) -> SoundCue {
        SoundCue {
            path: path.to_owned(),
            origin_ns: from_ns,
            from_ns,
        }
    }

    #[test]
    fn a_cue_is_heard_until_the_next_one_starts() {
        let cues = [cue("a", 10), cue("b", 20)];
        assert_eq!(cue_at(&cues, 9), (None, Some(10)));
        assert_eq!(cue_at(&cues, 10), (Some(&cues[0]), Some(20)));
        assert_eq!(cue_at(&cues, 19), (Some(&cues[0]), Some(20)));
        assert_eq!(cue_at(&cues, 20), (Some(&cues[1]), None));
        assert_eq!(cue_at(&[], 5), (None, None));
    }

    #[test]
    fn a_timeline_is_replaced_whole_and_never_shows_a_path() {
        let timeline = SoundTimeline::default();
        assert!(timeline.cues().is_empty());
        timeline.set(vec![cue("/home/me/secret.mp4", 1)]);
        assert_eq!(timeline.cues().len(), 1);
        assert!(!format!("{timeline:?}").contains("secret"));
        timeline.set(Vec::new());
        assert!(timeline.cues().is_empty());
    }

    #[test]
    fn a_followed_sound_has_one_endpoint_per_source() {
        let endpoint = followed_sound_endpoint(SourceKey(7));
        assert!(is_audio_file_endpoint(&endpoint));
        assert_eq!(endpoint, followed_sound_endpoint(SourceKey(7)));
        assert_ne!(endpoint, followed_sound_endpoint(SourceKey(8)));
        assert_ne!(endpoint, audio_file_endpoint(SourceKey(7), "followed"));
    }
}
