//! Audio file sources (ADR-0173, proposed).
//!
//! An input of the routing document can play an audio file
//! (`InputKind::MediaFile`). The engine plays it as a stream behind its
//! device port: the plan names a pseudo-endpoint ([`audio_file_endpoint`])
//! read in capture mode, and the engine learns which file stands behind
//! that endpoint through
//! [`AudioEnginePort::set_audio_files`](super::AudioEnginePort::set_audio_files).
//!
//! The endpoint identifier carries the input's key and a hash of the
//! path, never the path itself: endpoint identifiers reach logs and
//! metrics, file paths must not. A new path gives a new identifier, so
//! the engine reopens the stream on the new file.

use super::SourceKey;
use crate::ports::audio::AudioEndpointId;

/// Prefix of every audio file pseudo-endpoint. No device backend uses it.
pub const AUDIO_FILE_ENDPOINT_PREFIX: &str = "openrecord-audio-file:";

/// One audio file the engine may play.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct AudioFileSource {
    /// The source of the plan that plays the file.
    pub key: SourceKey,
    /// Its pseudo-endpoint, [`audio_file_endpoint`] of the key and path.
    pub endpoint: AudioEndpointId,
    /// Path of the file. Never logged.
    pub path: String,
    /// Whether playback starts over at the end of the file instead of
    /// going silent.
    pub looping: bool,
}

impl AudioFileSource {
    /// The file `path` played by source `key`.
    #[must_use]
    pub fn new(key: SourceKey, path: impl Into<String>, looping: bool) -> Self {
        let path = path.into();
        Self {
            key,
            endpoint: audio_file_endpoint(key, &path),
            path,
            looping,
        }
    }
}

impl std::fmt::Debug for AudioFileSource {
    // The path is user data: left out, so a logged plan cannot leak it.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioFileSource")
            .field("key", &self.key)
            .field("endpoint", &self.endpoint)
            .field("looping", &self.looping)
            .finish_non_exhaustive()
    }
}

/// The pseudo-endpoint of the file `path` played by source `key`: the
/// prefix, the key and a 64-bit FNV-1a hash of the path's bytes.
#[must_use]
pub fn audio_file_endpoint(key: SourceKey, path: &str) -> AudioEndpointId {
    AudioEndpointId::new(format!(
        "{AUDIO_FILE_ENDPOINT_PREFIX}{}:{:016x}",
        key.0,
        fnv1a(path.as_bytes())
    ))
}

/// Whether `id` names an audio file rather than a device.
#[must_use]
pub fn is_audio_file_endpoint(id: &AudioEndpointId) -> bool {
    id.as_str().starts_with(AUDIO_FILE_ENDPOINT_PREFIX)
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_endpoint_names_the_key_and_hides_the_path() {
        let source = AudioFileSource::new(SourceKey(7), "music/intro.wav", true);
        let id = source.endpoint.as_str();
        assert!(is_audio_file_endpoint(&source.endpoint));
        assert!(id.starts_with("openrecord-audio-file:7:"));
        assert!(!id.contains("intro"));
        assert!(!format!("{source:?}").contains("intro"));
        // FNV-1a 64 of the empty string is its offset basis.
        assert_eq!(
            audio_file_endpoint(SourceKey(1), "").as_str(),
            "openrecord-audio-file:1:cbf29ce484222325"
        );
    }

    #[test]
    fn another_path_or_key_is_another_endpoint() {
        let a = audio_file_endpoint(SourceKey(1), "a.wav");
        assert_ne!(a, audio_file_endpoint(SourceKey(1), "b.wav"));
        assert_ne!(a, audio_file_endpoint(SourceKey(2), "a.wav"));
        assert_eq!(a, audio_file_endpoint(SourceKey(1), "a.wav"));
        assert!(!is_audio_file_endpoint(&AudioEndpointId::new("{0.0.1}")));
    }
}
