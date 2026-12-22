//! Publishing over WebRTC to a WHIP endpoint (RFC 9725, ADR-0312).
//!
//! The endpoint gets an offer over HTTPS, with the destination's bearer
//! token, and answers with where its media server listens; H.264 and Opus
//! then go there over UDP, encrypted with keys agreed on for this session.
//! ICE, DTLS, SRTP and the retransmissions are the `str0m` crate's, which
//! does no I/O; this module owns the sockets and the clock, on the thread
//! that owns the connection.
//!
//! WebRTC carries no AAC, and its receivers show pictures in the order
//! they arrive: a stream with AAC audio or with reordered pictures is
//! refused, not changed.
//!
//! # Limits
//!
//! The candidates offered are this computer's own addresses, which reach
//! any media server with a public address; no STUN or TURN server is
//! asked. The link's bandwidth is not estimated: a packet the server
//! misses is sent again on its request, and a server that lost a picture
//! asks for a keyframe, at most one every two seconds.
//!
//! # Secrets
//!
//! The bearer token and the endpoint's path never reach a log, an error
//! or `Debug` output.

mod address;
mod connection;
mod http;

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use openrecord_application::ports::encoding::{AudioCodec, VideoCodec};
use openrecord_application::ports::streaming::{
    AbortSignal, PublishConnection, PublishError, PublishTransport, StreamFailure, StreamLayout,
    TransportCaps,
};
use openrecord_application::services::destinations::PublishTarget;
use openrecord_domain::stream::Protocol;
use rustls::ClientConfig;

use crate::annex_b::AnnexB;
use crate::nal::NalCodec;
use crate::tls::{self, TlsTrust};
use address::WhipAddress;
pub use connection::WhipConnection;
use connection::{Media, Plan};

/// What WHIP carries: H.264, which every WebRTC receiver decodes, and one
/// Opus track.
const WHIP_CAPS: TransportCaps = TransportCaps {
    video: &[VideoCodec::H264],
    audio: &[AudioCodec::Opus],
    max_audio_tracks: 1,
};

/// Settings of [`WhipTransport`].
#[derive(Debug, Clone)]
pub struct WhipConfig {
    /// Longest TCP connection attempt per resolved address.
    pub connect_timeout: Duration,
    /// Longest time from the start of a connection attempt to the media
    /// session.
    pub setup_timeout: Duration,
    /// Longest time `finish` spends telling the server.
    pub close_timeout: Duration,
    /// Trust anchors for HTTPS.
    pub trust: TlsTrust,
}

impl Default for WhipConfig {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(5),
            setup_timeout: Duration::from_secs(15),
            close_timeout: Duration::from_secs(2),
            trust: TlsTrust::Platform,
        }
    }
}

/// Publishes to WHIP endpoints. Each [`PublishTransport::connect`] opens
/// an independent session.
#[derive(Default)]
pub struct WhipTransport {
    config: WhipConfig,
    /// Built on the first HTTPS request, as RTMPS does.
    tls: Mutex<Option<Arc<ClientConfig>>>,
}

impl WhipTransport {
    /// A transport with `config`. Opens nothing.
    #[must_use]
    pub fn new(config: WhipConfig) -> Self {
        Self {
            config,
            tls: Mutex::new(None),
        }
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

impl fmt::Debug for WhipTransport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WhipTransport")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

/// What the session offers for `layout`, checked before any I/O.
fn media(layout: &StreamLayout) -> Result<Media, PublishError> {
    let internal = || PublishError::fatal(StreamFailure::Internal);
    layout.validate().map_err(|_| internal())?;
    WHIP_CAPS.check(layout).map_err(PublishError::fatal)?;
    let config = layout.video.decoder_config.as_ref();
    let annex_b = AnnexB::new(NalCodec::H264, config, false).map_err(|_| internal())?;
    // Profile, constraints and level: bytes 1 to 3 of the record.
    let profile_level = u32::from_be_bytes([0, config[1], config[2], config[3]]);
    let audio = layout.audio.first();
    // RFC 7587 fixes the clock at 48 kHz, for mono or stereo.
    if audio.is_some_and(|track| track.sample_rate != 48_000 || track.channels > 2) {
        return Err(PublishError::fatal(StreamFailure::UnsupportedCodec));
    }
    Ok(Media {
        annex_b,
        profile_level,
        audio: audio.is_some(),
        kbps: layout
            .video
            .bitrate_kbps
            .map(|kbps| kbps.saturating_add(audio.map_or(0, |track| track.bitrate_kbps))),
    })
}

impl PublishTransport for WhipTransport {
    fn capabilities(&self, protocol: Protocol) -> Option<TransportCaps> {
        (protocol == Protocol::Whip).then_some(WHIP_CAPS)
    }

    fn connect(
        &self,
        target: &PublishTarget,
        layout: &StreamLayout,
        abort: &AbortSignal,
    ) -> Result<Box<dyn PublishConnection>, PublishError> {
        if target.protocol != Protocol::Whip {
            return Err(PublishError::fatal(StreamFailure::UnsupportedProtocol));
        }
        let media = media(layout)?;
        let endpoint = WhipAddress::parse(&target.server_url)?;
        let token = target
            .stream_key
            .clone()
            .filter(|token| !token.expose().trim().is_empty());
        // It goes into a header line as it is.
        if token
            .as_ref()
            .is_some_and(|token| !token.expose().bytes().all(|byte| byte.is_ascii_graphic()))
        {
            return Err(PublishError::fatal(StreamFailure::NotConfigured));
        }
        let tls = if endpoint.tls {
            Some(self.tls_config()?)
        } else {
            None
        };
        let plan = Plan {
            endpoint,
            token,
            media,
            tls,
            config: self.config.clone(),
        };
        WhipConnection::open(plan, abort).map(|connection| Box::new(connection) as _)
    }
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;
    use openrecord_application::ports::destinations::Secret;
    use openrecord_application::ports::streaming::{AudioTrackInfo, NalFraming, VideoTrackInfo};
    use openrecord_domain::ids::DestinationId;
    use openrecord_domain::platform::PlatformId;
    use openrecord_media_core::FrameRate;

    use super::*;

    fn target(protocol: Protocol, url: &str, token: &str) -> PublishTarget {
        PublishTarget {
            destination: DestinationId::from_raw(1),
            platform: PlatformId::custom(),
            protocol,
            server_url: url.into(),
            stream_key: Some(Secret::new(token)),
            srt_passphrase: None,
        }
    }

    fn layout(video: VideoCodec, audio: Option<(AudioCodec, u32)>) -> StreamLayout {
        StreamLayout {
            video: VideoTrackInfo {
                codec: video,
                width: 64,
                height: 64,
                frame_rate: FrameRate::FPS_30,
                bitrate_kbps: Some(6_000),
                decoder_config: Bytes::from_static(&[1, 0x64, 0x00, 0x2A, 0xFF, 0xE0, 0]),
                nal_framing: NalFraming::AnnexB,
            },
            audio: audio
                .map(|(codec, sample_rate)| AudioTrackInfo {
                    codec,
                    sample_rate,
                    channels: 2,
                    bitrate_kbps: 160,
                    decoder_config: Bytes::from_static(b"OpusHead"),
                })
                .into_iter()
                .collect(),
        }
    }

    #[test]
    fn it_carries_whip_only() {
        let transport = WhipTransport::default();
        assert_eq!(transport.capabilities(Protocol::Whip), Some(WHIP_CAPS));
        for protocol in [Protocol::Rtmp, Protocol::Rtmps, Protocol::Srt] {
            assert_eq!(transport.capabilities(protocol), None);
        }
    }

    #[test]
    fn what_it_cannot_carry_fails_before_any_request() {
        let transport = WhipTransport::default();
        let opus = Some((AudioCodec::Opus, 48_000));
        let url = "https://127.0.0.1:9/whip";
        for (target, layout, failure) in [
            (
                target(Protocol::Srt, "srt://127.0.0.1:9", "T"),
                layout(VideoCodec::H264, opus),
                StreamFailure::UnsupportedProtocol,
            ),
            (
                target(Protocol::Whip, url, "T"),
                layout(VideoCodec::Hevc, opus),
                StreamFailure::UnsupportedCodec,
            ),
            (
                target(Protocol::Whip, url, "T"),
                layout(VideoCodec::H264, Some((AudioCodec::Aac, 48_000))),
                StreamFailure::UnsupportedCodec,
            ),
            (
                target(Protocol::Whip, url, "T"),
                layout(VideoCodec::H264, Some((AudioCodec::Opus, 44_100))),
                StreamFailure::UnsupportedCodec,
            ),
            (
                target(Protocol::Whip, "http://ingest.example/whip", "T"),
                layout(VideoCodec::H264, opus),
                StreamFailure::InvalidServerUrl,
            ),
            (
                target(Protocol::Whip, url, "T\r\nX-Other: 1"),
                layout(VideoCodec::H264, opus),
                StreamFailure::NotConfigured,
            ),
        ] {
            let error = transport
                .connect(&target, &layout, &AbortSignal::new())
                .unwrap_err();
            assert_eq!(error, PublishError::fatal(failure));
        }
    }

    #[test]
    fn the_offer_names_the_profile_of_the_stream() {
        let media = media(&layout(VideoCodec::H264, None)).unwrap();
        assert_eq!(media.profile_level, 0x64_00_2A);
        assert!(!media.audio);
        assert_eq!(media.kbps, Some(6_000));
    }
}
