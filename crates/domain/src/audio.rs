//! Audio-domain value objects.

use crate::ids::AudioTrackId;

/// Standard channel layouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChannelLayout {
    /// Single channel.
    Mono,
    /// Left/right stereo.
    Stereo,
    /// 5.1 surround.
    FivePointOne,
    /// 7.1 surround.
    SevenPointOne,
}

/// A domain-level audio track. Tracks are mixed by the audio engine (see
/// `openrecord-audio`) according to routing established by the application
/// layer.
#[derive(Debug, Clone)]
pub struct AudioTrack {
    /// Identifier.
    pub id: AudioTrackId,
    /// User-visible name.
    pub name: String,
    /// Channel layout.
    pub layout: ChannelLayout,
    /// Linear gain (1.0 = unity).
    pub gain: f32,
    /// Panoramic position in \[-1, 1\].
    pub pan: f32,
    /// Whether the track is muted.
    pub muted: bool,
    /// Whether the track is soloed.
    pub soloed: bool,
}
