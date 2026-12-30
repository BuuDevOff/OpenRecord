//! The plugins that take the stream, as destinations of Go Live
//! (ADR-0452).
//!
//! [`PluginDestinations`] is a [`PublishTransport`] like those of the
//! network: the streaming service gives each destination a queue and a
//! thread of its own, so a plugin that is slow or stops holds back neither
//! another destination nor a recording. A plugin that falls behind is
//! waited for on that thread, the queue drops pictures up to the next
//! keyframe and counts them, and past the stall timeout the plugin counts
//! as lost and is tried again.
//!
//! The plugin learns the codecs, the sizes and the packets: no stream key,
//! no channel name, no address.

use std::fmt;
use std::sync::{Arc, PoisonError, RwLock, Weak};
use std::time::{Duration, Instant};

use openrecord_application::ports::encoding::{
    AudioCodec, EncodedPacket, PacketFraming, VideoCodec,
};
use openrecord_application::ports::streaming::{
    AbortSignal, PublishConnection, PublishError, PublishTransport, StreamFailure, StreamLayout,
    StreamPacket, Track, TransportCaps,
};
use openrecord_application::services::destinations::PublishTarget;
use openrecord_domain::stream::{addressed_plugin, Protocol};
use openrecord_media_core::Timestamp;
use tracing::warn;

use crate::media::{MediaError, PluginMedia};
use crate::protocol::media::{to_hex, StreamAudio, StreamVideo};
use crate::runtime::PluginRuntime;

/// How long a plugin that is behind is waited for, as a network that takes
/// nothing is.
const STALL_TIMEOUT: Duration = Duration::from_secs(10);

/// How often a plugin that is behind is asked again.
const RETRY_EVERY: Duration = Duration::from_millis(5);

/// What a plugin is handed: every codec the app streams in, which
/// `stream-start` names, and the channel's own mix.
const CAPS: TransportCaps = TransportCaps {
    video: &[VideoCodec::H264, VideoCodec::Hevc, VideoCodec::Av1],
    audio: &[AudioCodec::Aac, AudioCodec::Opus],
    max_audio_tracks: 1,
};

/// The plugins of a runtime, as destinations. The streaming service is
/// built before the plugin host is: until [`Self::follow`], no plugin runs.
#[derive(Debug, Default)]
pub struct PluginDestinations {
    /// Not kept alive by this: the plugins are stopped when the app drops
    /// its runtime.
    runtime: RwLock<Weak<PluginRuntime>>,
}

impl PluginDestinations {
    /// Hand the streams to the plugins of `runtime` from now on.
    pub fn follow(&self, runtime: &Arc<PluginRuntime>) {
        *self.runtime.write().unwrap_or_else(PoisonError::into_inner) = Arc::downgrade(runtime);
    }
}

impl PublishTransport for PluginDestinations {
    fn capabilities(&self, protocol: Protocol) -> Option<TransportCaps> {
        (protocol == Protocol::Plugin).then_some(CAPS)
    }

    fn connect(
        &self,
        target: &PublishTarget,
        layout: &StreamLayout,
        abort: &AbortSignal,
    ) -> Result<Box<dyn PublishConnection>, PublishError> {
        if target.protocol != Protocol::Plugin {
            return Err(PublishError::fatal(StreamFailure::UnsupportedProtocol));
        }
        CAPS.check(layout).map_err(PublishError::fatal)?;
        let plugin = addressed_plugin(&target.server_url)
            .ok_or(PublishError::fatal(StreamFailure::InvalidServerUrl))?;
        let runtime = self
            .runtime
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .upgrade()
            .ok_or(PublishError::retryable(StreamFailure::PluginNotRunning))?;
        let media = runtime.host().media(&plugin);
        let connection = PluginConnection::open(media, layout, abort, STALL_TIMEOUT)?;
        Ok(Box::new(connection))
    }
}

/// Why the stream could not be handed over. A plugin that does not run may
/// be turned on or started again; one without the permission may not.
const fn refused(error: MediaError) -> PublishError {
    match error {
        MediaError::NotRunning => PublishError::retryable(StreamFailure::PluginNotRunning),
        MediaError::NotTaken => PublishError::fatal(StreamFailure::PluginRefused),
        MediaError::Behind => PublishError::retryable(StreamFailure::PluginBehind),
        MediaError::Invalid => PublishError::fatal(StreamFailure::Internal),
    }
}

/// One stream handed to one plugin, until it is dropped.
struct PluginConnection {
    media: Arc<PluginMedia>,
    video: StreamVideo,
    audio: Vec<StreamAudio>,
    abort: AbortSignal,
    stall: Duration,
    /// How the packets are laid out, as the plugin was told; `None` until
    /// the stream starts for it, at the first keyframe.
    told: Option<PacketFraming>,
    /// Packets are left out until the next keyframe.
    skipping: bool,
    /// The decoding time of the first keyframe, the stream's zero.
    start_ns: i64,
    bytes: u64,
}

impl fmt::Debug for PluginConnection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PluginConnection")
            .field("told", &self.told)
            .field("bytes", &self.bytes)
            .finish_non_exhaustive()
    }
}

impl PluginConnection {
    /// Take the plugin of `media` for one stream of `layout`.
    fn open(
        media: Arc<PluginMedia>,
        layout: &StreamLayout,
        abort: &AbortSignal,
        stall: Duration,
    ) -> Result<Self, PublishError> {
        media.takes_streams().map_err(refused)?;
        // The protocol carries one stream: two channels would mix theirs.
        if !media.claim_stream() {
            return Err(PublishError::fatal(StreamFailure::PluginRefused));
        }
        let video = &layout.video;
        Ok(Self {
            media,
            video: StreamVideo {
                codec: video_name(video.codec).to_owned(),
                width: video.width,
                height: video.height,
                fps_num: video.frame_rate.num,
                fps_den: video.frame_rate.den,
                framing: String::new(),
                config: to_hex(&video.decoder_config),
            },
            audio: layout.audio[..CAPS.carried_audio_tracks(layout)]
                .iter()
                .map(|track| StreamAudio {
                    codec: audio_name(track.codec).to_owned(),
                    sample_rate: track.sample_rate,
                    channels: track.channels,
                    config: to_hex(&track.decoder_config),
                })
                .collect(),
            abort: abort.clone(),
            stall,
            told: None,
            skipping: true,
            start_ns: 0,
            bytes: 0,
        })
    }

    /// Whether `packet` is one to hand over: none before a keyframe, where
    /// the plugin is told of the stream, or of its new layout.
    fn admits(&mut self, packet: &StreamPacket) -> Result<bool, PublishError> {
        let framing = packet.packet.framing;
        if packet.is_video_keyframe() {
            if self.told != Some(framing) {
                self.tell(framing)?;
            }
            if self.skipping && self.bytes == 0 {
                self.start_ns = nanos(packet.packet.dts)?;
            }
            self.skipping = false;
        } else if packet.track == Track::Video && self.told != Some(framing) {
            self.skipping = true;
        }
        let carried = match packet.track {
            Track::Video => true,
            Track::Audio(index) => usize::from(index) < self.audio.len(),
        };
        Ok(carried && !self.skipping)
    }

    fn tell(&mut self, framing: PacketFraming) -> Result<(), PublishError> {
        framing_name(framing).clone_into(&mut self.video.framing);
        let (video, audio) = (self.video.clone(), self.audio.clone());
        self.until_taken(|media| media.start_stream(video.clone(), audio.clone()))?;
        self.told = Some(framing);
        Ok(())
    }

    /// Hand something over with `give`, waiting for a plugin that is
    /// behind, up to the stall timeout.
    fn until_taken(
        &self,
        give: impl Fn(&PluginMedia) -> Result<(), MediaError>,
    ) -> Result<(), PublishError> {
        let deadline = Instant::now() + self.stall;
        loop {
            match give(&self.media) {
                Err(MediaError::Behind)
                    if !self.abort.is_aborted() && Instant::now() < deadline =>
                {
                    // Returns at once when aborted.
                    let _ = self.abort.token().receiver().recv_timeout(RETRY_EVERY);
                }
                other => return other.map_err(refused),
            }
        }
    }
}

fn nanos(time: Timestamp) -> Result<i64, PublishError> {
    time.as_nanos()
        .map_err(|_| PublishError::fatal(StreamFailure::Internal))
}

impl PublishConnection for PluginConnection {
    fn send(&mut self, packet: &StreamPacket) -> Result<(), PublishError> {
        if !self.admits(packet)? {
            return Ok(());
        }
        let length = packet.packet.data.len();
        if !PluginMedia::fits(length) {
            warn!(
                bytes = length,
                "a packet of the stream is not one a plugin can be sent"
            );
            // What follows a picture that is missing cannot be decoded.
            self.skipping |= packet.track == Track::Video;
            return Ok(());
        }
        let since_start = |time| {
            nanos(time).map(|time| Timestamp::from_nanos(time.saturating_sub(self.start_ns)))
        };
        let handed = EncodedPacket {
            pts: since_start(packet.packet.pts)?,
            dts: since_start(packet.packet.dts)?,
            ..packet.packet.clone()
        };
        let track = match packet.track {
            Track::Video => None,
            Track::Audio(index) => Some(index),
        };
        self.until_taken(|media| media.send_packet(handed.clone(), track))?;
        self.bytes += u64::try_from(length).unwrap_or(u64::MAX);
        Ok(())
    }

    fn service(&mut self) -> Result<(), PublishError> {
        // A process that started again was told of no stream.
        if self.told.is_some() && !self.media.is_streaming() {
            return Err(refused(MediaError::NotRunning));
        }
        self.media.takes_streams().map_err(refused)
    }

    fn finish(self: Box<Self>) -> Result<(), PublishError> {
        // Dropped, it tells the plugin, after the packets that wait.
        Ok(())
    }

    fn bytes_sent(&self) -> u64 {
        self.bytes
    }
}

impl Drop for PluginConnection {
    fn drop(&mut self) {
        self.media.end_stream();
        self.media.release_stream();
    }
}

const fn video_name(codec: VideoCodec) -> &'static str {
    match codec {
        VideoCodec::H264 => "h264",
        VideoCodec::Hevc => "hevc",
        VideoCodec::Av1 => "av1",
        VideoCodec::Vp8 => "vp8",
        VideoCodec::Vp9 => "vp9",
    }
}

const fn audio_name(codec: AudioCodec) -> &'static str {
    match codec {
        AudioCodec::Aac => "aac",
        AudioCodec::Opus => "opus",
        AudioCodec::Flac => "flac",
        AudioCodec::Pcm => "pcm",
    }
}

const fn framing_name(framing: PacketFraming) -> &'static str {
    match framing {
        PacketFraming::AnnexB | PacketFraming::Raw => "annex-b",
        PacketFraming::LengthPrefixed4 => "length-prefixed-4",
        PacketFraming::Obu => "obu",
    }
}

#[cfg(test)]
mod tests;
