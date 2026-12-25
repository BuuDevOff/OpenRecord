//! Where the mixes go: recording, streaming, VOD, monitoring and one mix
//! per streaming destination (TASK.md 6.1i, 6.1j).

use super::ids::{BusId, InputId};
use super::model::{DeviceRef, TapPoint};
use crate::ids::{AudioTrackId, DestinationId};

/// Audio codec of a recorded track. The lossless codecs name their
/// sample format, which the file keeps: Matroska is the one container
/// that takes them (ADR-0070, ADR-0226). MP4, Matroska and WebM take Opus
/// (ADR-0310).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AudioCodecChoice {
    /// AAC Low Complexity.
    AacLc,
    /// FLAC of 16-bit samples.
    Flac16,
    /// FLAC of 24-bit samples.
    Flac24,
    /// PCM, signed 16-bit integers.
    Pcm16,
    /// PCM, signed 24-bit integers.
    Pcm24,
    /// PCM, 32-bit floats.
    PcmF32,
    /// Opus.
    Opus,
}

/// Encoder settings of one recorded track (TASK.md 6.1l). The sample
/// rate is the engine's (48 kHz) and the channel count the track's
/// layout; which combinations an encoder accepts is checked by the
/// application layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TrackEncoding {
    /// Codec.
    pub codec: AudioCodecChoice,
    /// Average bitrate, in kbit/s.
    pub bitrate_kbps: u32,
}

impl Default for TrackEncoding {
    fn default() -> Self {
        Self {
            codec: AudioCodecChoice::AacLc,
            bitrate_kbps: 160,
        }
    }
}

/// A track written to recordings, with its encoder settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RecordingTrack {
    /// The track.
    pub track: AudioTrackId,
    /// Encoder settings.
    pub encoding: TrackEncoding,
}

/// A mix that can feed an output: a bus or a track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MixRef {
    /// The post-fader output of a bus.
    Bus(BusId),
    /// The post-fader output of a track.
    Track(AudioTrackId),
}

/// One input of a custom destination mix.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CustomMixEntry {
    /// The input.
    pub input: InputId,
    /// Linear gain in this mix.
    pub gain: f32,
    /// Leaves the input out of this mix only.
    pub muted: bool,
    /// Whether the input's own fader and mute apply.
    pub tap: TapPoint,
}

/// The mix sent to one streaming destination.
#[derive(Debug, Clone, PartialEq)]
pub enum DestinationMix {
    /// The same audio as a bus or a track.
    Follow(MixRef),
    /// Its own mix of inputs, with a gain and mute per input. Inputs not
    /// listed are absent.
    Custom(Vec<CustomMixEntry>),
}

/// Monitoring: what the user hears.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Monitoring {
    /// The monitoring bus. Must be a monitoring bus.
    pub bus: Option<BusId>,
    /// Device the monitoring bus plays on; the default playback device
    /// when `None` (ADR-0199).
    pub device: Option<DeviceRef>,
    /// The other devices it plays on at the same time, a second headset
    /// for instance (ADR-0361). No device twice.
    pub also: Vec<DeviceRef>,
}

impl Monitoring {
    /// Every device the monitoring bus plays on, [`Self::device`] first;
    /// `None` is the default playback device.
    pub fn devices(&self) -> impl Iterator<Item = Option<&DeviceRef>> {
        std::iter::once(self.device.as_ref()).chain(self.also.iter().map(Some))
    }
}

/// A bus played on a playback device of its own (ADR-0323): speakers, an
/// interface, or a virtual cable another program listens to. The system
/// shows them all as playback devices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceOutput {
    /// The bus. Must be a device output bus.
    pub bus: BusId,
    /// The playback device.
    pub device: DeviceRef,
}

/// Routes of a document.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Routes {
    /// Tracks written to recordings, in file order. At least one.
    pub recording: Vec<RecordingTrack>,
    /// The track players select by default. One of the recorded tracks.
    pub default_playback: Option<AudioTrackId>,
    /// The mix streamed to destinations that have no mix of their own.
    pub streaming: Option<MixRef>,
    /// The track kept for video-on-demand where a platform supports a
    /// separate VOD track (Twitch).
    pub vod: Option<AudioTrackId>,
    /// Monitoring.
    pub monitoring: Monitoring,
    /// The device each device output bus plays on, at most one entry per
    /// bus. A device output without one plays nowhere.
    pub device_outputs: Vec<DeviceOutput>,
    /// One mix per destination, at most one entry per destination.
    /// Destinations without an entry receive [`Self::streaming`].
    pub destination_mixes: Vec<(DestinationId, DestinationMix)>,
}

impl Routes {
    /// The mix of destination `id`, if it has one of its own.
    #[must_use]
    pub fn destination_mix(&self, id: DestinationId) -> Option<&DestinationMix> {
        self.destination_mixes
            .iter()
            .find(|(d, _)| *d == id)
            .map(|(_, mix)| mix)
    }

    /// Whether `track` is recorded.
    #[must_use]
    pub fn is_recorded(&self, track: AudioTrackId) -> bool {
        self.recording.iter().any(|r| r.track == track)
    }
}
