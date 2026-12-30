//! The RTMP/RTMPS publish transport (ADR-0023).

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use openrecord_application::ports::encoding::{AudioCodec, VideoCodec};
use openrecord_application::ports::streaming::{
    AbortSignal, PublishConnection, PublishError, PublishTransport, StreamFailure, StreamLayout,
    TransportCaps,
};
use openrecord_application::services::destinations::PublishTarget;
use openrecord_domain::platform;
use openrecord_domain::stream::Protocol;
use rustls::ClientConfig;

use crate::connection::{MediaPlan, RtmpConnection};
use crate::endpoint::Endpoint;
use crate::tls::{self, TlsTrust};

/// What RTMP and RTMPS carry to any server: H.264 in legacy tags, HEVC
/// and AV1 through Enhanced RTMP, and one AAC track.
pub(crate) const RTMP_CAPS: TransportCaps = TransportCaps {
    video: &[VideoCodec::H264, VideoCodec::Hevc, VideoCodec::Av1],
    audio: &[AudioCodec::Aac],
    max_audio_tracks: 1,
};

/// What RTMP and RTMPS carry to `target`: [`RTMP_CAPS`], with as many
/// AAC tracks as the catalog entry of its platform takes
/// (`PlatformInfo::rtmp_audio_tracks`); the tracks after the first go
/// out as Enhanced RTMP multitrack audio (ADR-0181). A platform outside
/// the catalog, the custom server included, gets one track.
fn target_caps(target: &PublishTarget) -> TransportCaps {
    let tracks = platform::find(&target.platform).map_or(1, |info| info.rtmp_audio_tracks);
    TransportCaps {
        max_audio_tracks: tracks.max(1),
        ..RTMP_CAPS
    }
}

/// Smallest chunk size the transport sends with.
pub const MIN_CHUNK_SIZE: u32 = 128;

/// Largest chunk size the transport sends with.
pub const MAX_CHUNK_SIZE: u32 = 65_536;

/// Settings of [`RtmpTransport`].
#[derive(Debug, Clone)]
pub struct RtmpConfig {
    /// Outgoing chunk size, clamped to
    /// [`MIN_CHUNK_SIZE`]..=[`MAX_CHUNK_SIZE`]. 4096 by default, the size
    /// OBS uses.
    pub chunk_size: u32,
    /// Longest TCP connection attempt per resolved address.
    pub connect_timeout: Duration,
    /// Longest time from the start of a connection attempt to
    /// `NetStream.Publish.Start`.
    pub setup_timeout: Duration,
    /// Longest time a live write may make no progress before the
    /// connection fails with [`StreamFailure::Stalled`].
    pub stall_timeout: Duration,
    /// Longest time `finish` spends unpublishing and closing.
    pub close_timeout: Duration,
    /// Trust anchors for RTMPS.
    pub trust: TlsTrust,
}

impl Default for RtmpConfig {
    fn default() -> Self {
        Self {
            chunk_size: 4096,
            connect_timeout: Duration::from_secs(5),
            setup_timeout: Duration::from_secs(15),
            stall_timeout: Duration::from_secs(10),
            close_timeout: Duration::from_secs(2),
            trust: TlsTrust::Platform,
        }
    }
}

/// Publishes over RTMP and RTMPS. One transport serves every destination;
/// each [`PublishTransport::connect`] opens an independent connection.
pub struct RtmpTransport {
    config: RtmpConfig,
    /// Built on the first RTMPS connection, so a host without a usable
    /// trust store fails that destination instead of the application.
    tls: Mutex<Option<Arc<ClientConfig>>>,
}

impl RtmpTransport {
    /// A transport with `config`; the chunk size is clamped to its range.
    #[must_use]
    pub fn new(mut config: RtmpConfig) -> Self {
        config.chunk_size = config.chunk_size.clamp(MIN_CHUNK_SIZE, MAX_CHUNK_SIZE);
        Self {
            config,
            tls: Mutex::new(None),
        }
    }

    /// The settings in use.
    #[must_use]
    pub fn config(&self) -> &RtmpConfig {
        &self.config
    }

    fn tls_config(&self) -> Result<Arc<ClientConfig>, PublishError> {
        let mut cached = self.tls.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(config) = cached.as_ref() {
            return Ok(Arc::clone(config));
        }
        let config = tls::client_config(&self.config.trust)?;
        *cached = Some(Arc::clone(&config));
        Ok(config)
    }
}

impl Default for RtmpTransport {
    fn default() -> Self {
        Self::new(RtmpConfig::default())
    }
}

impl fmt::Debug for RtmpTransport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let tls_ready = self.tls.lock().is_ok_and(|cached| cached.is_some());
        f.debug_struct("RtmpTransport")
            .field("config", &self.config)
            .field("tls_ready", &tls_ready)
            .finish()
    }
}

impl PublishTransport for RtmpTransport {
    fn capabilities(&self, protocol: Protocol) -> Option<TransportCaps> {
        match protocol {
            Protocol::Rtmp | Protocol::Rtmps => Some(RTMP_CAPS),
            Protocol::Srt | Protocol::Whip | Protocol::Plugin => None,
        }
    }

    fn target_capabilities(&self, target: &PublishTarget) -> Option<TransportCaps> {
        self.capabilities(target.protocol)
            .map(|_| target_caps(target))
    }

    fn connect(
        &self,
        target: &PublishTarget,
        layout: &StreamLayout,
        abort: &AbortSignal,
    ) -> Result<Box<dyn PublishConnection>, PublishError> {
        let Some(caps) = self.target_capabilities(target) else {
            return Err(PublishError::fatal(StreamFailure::UnsupportedProtocol));
        };
        let plan = MediaPlan::new(layout, &caps)?;
        let endpoint = Endpoint::parse(
            target.protocol,
            &target.server_url,
            target.stream_key.as_ref(),
        )?;
        let tls = if endpoint.is_tls() {
            Some(self.tls_config()?)
        } else {
            None
        };
        let connection = RtmpConnection::open(endpoint, plan, &self.config, tls, abort)?;
        Ok(Box::new(connection))
    }
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;
    use openrecord_application::ports::destinations::Secret;
    use openrecord_application::ports::streaming::{NalFraming, VideoTrackInfo};
    use openrecord_domain::ids::DestinationId;
    use openrecord_domain::platform::PlatformId;
    use openrecord_media_core::FrameRate;

    use super::*;

    fn target(protocol: Protocol, url: &str) -> PublishTarget {
        PublishTarget {
            destination: DestinationId::from_raw(1),
            platform: PlatformId::custom(),
            protocol,
            server_url: url.into(),
            stream_key: Some(Secret::new("sk_TEST")),
            srt_passphrase: None,
        }
    }

    fn layout(codec: VideoCodec) -> StreamLayout {
        StreamLayout {
            video: VideoTrackInfo {
                codec,
                width: 64,
                height: 64,
                frame_rate: FrameRate::FPS_30,
                bitrate_kbps: None,
                decoder_config: Bytes::from_static(&[1, 0x42, 0xC0, 0x1E, 0xFC, 0xE0]),
                nal_framing: NalFraming::AnnexB,
            },
            audio: Vec::new(),
        }
    }

    #[test]
    fn capabilities_cover_rtmp_and_rtmps_only() {
        let transport = RtmpTransport::default();
        for protocol in [Protocol::Rtmp, Protocol::Rtmps] {
            let caps = transport.capabilities(protocol).unwrap();
            assert!(caps.supports_video(VideoCodec::H264));
            assert!(caps.supports_video(VideoCodec::Hevc));
            assert!(caps.supports_video(VideoCodec::Av1));
            assert!(!caps.supports_video(VideoCodec::Vp9));
            assert!(caps.supports_audio(AudioCodec::Aac));
            assert!(!caps.supports_audio(AudioCodec::Opus));
            assert_eq!(caps.max_audio_tracks, 1);
        }
        assert_eq!(transport.capabilities(Protocol::Srt), None);
        assert_eq!(transport.capabilities(Protocol::Whip), None);
    }

    #[test]
    fn a_second_audio_track_goes_to_the_platforms_that_take_one() {
        let transport = RtmpTransport::default();
        let mut twitch = target(Protocol::Rtmps, "rtmps://127.0.0.1:9/app/");
        twitch.platform = PlatformId::new("twitch");
        let caps = transport.target_capabilities(&twitch).unwrap();
        assert_eq!(caps.max_audio_tracks, 2);
        assert_eq!(caps.video, RTMP_CAPS.video);
        assert_eq!(caps.audio, RTMP_CAPS.audio);
        twitch.protocol = Protocol::Rtmp;
        assert_eq!(
            transport
                .target_capabilities(&twitch)
                .unwrap()
                .max_audio_tracks,
            2
        );

        // The custom server, another platform and one outside the catalog
        // take one track; SRT is not RTMP's.
        let custom = target(Protocol::Rtmp, "rtmp://127.0.0.1:9/live");
        assert_eq!(transport.target_capabilities(&custom), Some(RTMP_CAPS));
        for platform in ["youtube", "no-such-platform"] {
            let mut other = target(Protocol::Rtmp, "rtmp://127.0.0.1:9/live");
            other.platform = PlatformId::new(platform);
            assert_eq!(transport.target_capabilities(&other), Some(RTMP_CAPS));
        }
        twitch.protocol = Protocol::Srt;
        assert_eq!(transport.target_capabilities(&twitch), None);
    }

    #[test]
    fn unsupported_targets_fail_without_network_io() {
        let transport = RtmpTransport::default();
        let abort = AbortSignal::new();
        let cases = [
            (
                target(Protocol::Srt, "srt://127.0.0.1:9"),
                layout(VideoCodec::H264),
                StreamFailure::UnsupportedProtocol,
            ),
            (
                target(Protocol::Whip, "https://127.0.0.1/whip"),
                layout(VideoCodec::H264),
                StreamFailure::UnsupportedProtocol,
            ),
            (
                target(Protocol::Rtmp, "rtmp://127.0.0.1:9/live"),
                layout(VideoCodec::Vp8),
                StreamFailure::UnsupportedCodec,
            ),
            (
                target(Protocol::Rtmp, "rtmp://127.0.0.1:9"),
                layout(VideoCodec::H264),
                StreamFailure::InvalidServerUrl,
            ),
        ];
        for (target, layout, failure) in cases {
            let error = transport.connect(&target, &layout, &abort).unwrap_err();
            assert_eq!(error, PublishError::fatal(failure));
        }
    }

    #[test]
    fn the_chunk_size_is_clamped() {
        let small = RtmpTransport::new(RtmpConfig {
            chunk_size: 1,
            ..RtmpConfig::default()
        });
        assert_eq!(small.config().chunk_size, MIN_CHUNK_SIZE);
        let large = RtmpTransport::new(RtmpConfig {
            chunk_size: u32::MAX,
            ..RtmpConfig::default()
        });
        assert_eq!(large.config().chunk_size, MAX_CHUNK_SIZE);
    }

    #[test]
    fn debug_shows_settings_only() {
        let debug = format!("{:?}", RtmpTransport::default());
        assert!(debug.contains("chunk_size: 4096"));
        assert!(debug.contains("trust: Platform"));
        assert!(debug.contains("tls_ready: false"));
    }
}
