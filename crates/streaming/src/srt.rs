//! Publishing an MPEG transport stream over SRT (ADR-0312).
//!
//! Open Record calls the server (caller mode) and streams live. The
//! protocol itself, its encryption and its retransmissions are the
//! `srt-protocol` crate's, which does no I/O; this module owns the
//! socket and the clock. Like an RTMP connection, one connection lives on
//! the thread that owns it: [`SrtConnection::send`] returns once the
//! packet left and the receiver keeps up, so a link too slow for the
//! stream fills the destination's queue and its congestion policy drops
//! whole pictures, instead of the protocol dropping packets out of the
//! middle of them.
//!
//! # Secrets
//!
//! The passphrase and the stream ID never reach a log, an error or
//! `Debug` output. The desktop application also turns off the crate's own
//! logging, which prints handshakes.

mod address;
mod connection;

use std::time::Duration;

use openrecord_application::ports::encoding::{AudioCodec, VideoCodec};
use openrecord_application::ports::streaming::{
    AbortSignal, PublishConnection, PublishError, PublishTransport, StreamFailure, StreamLayout,
    TransportCaps,
};
use openrecord_application::services::destinations::PublishTarget;
use openrecord_domain::stream::Protocol;

use crate::mpegts::{TsError, TsMuxer};
use address::SrtAddress;
pub use connection::SrtConnection;

/// What a transport stream over SRT carries: H.264 or HEVC and one AAC
/// track. AV1 and Opus have no mapping every SRT ingest reads.
const SRT_CAPS: TransportCaps = TransportCaps {
    video: &[VideoCodec::H264, VideoCodec::Hevc],
    audio: &[AudioCodec::Aac],
    max_audio_tracks: 1,
};

/// Settings of [`SrtTransport`].
#[derive(Debug, Clone, Copy)]
pub struct SrtConfig {
    /// Longest time one address may take to complete the handshake.
    pub connect_timeout: Duration,
    /// Longest time the receiver may lag before a live connection fails
    /// with [`StreamFailure::Stalled`].
    pub stall_timeout: Duration,
    /// Longest time `finish` waits for the receiver to get everything.
    pub close_timeout: Duration,
}

impl Default for SrtConfig {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(5),
            stall_timeout: Duration::from_secs(10),
            close_timeout: Duration::from_secs(2),
        }
    }
}

/// Publishes over SRT. Each [`PublishTransport::connect`] opens an
/// independent connection on a socket of its own.
#[derive(Debug, Default)]
pub struct SrtTransport {
    config: SrtConfig,
}

impl SrtTransport {
    /// A transport with `config`. Opens nothing.
    #[must_use]
    pub fn new(config: SrtConfig) -> Self {
        Self { config }
    }
}

impl PublishTransport for SrtTransport {
    fn capabilities(&self, protocol: Protocol) -> Option<TransportCaps> {
        (protocol == Protocol::Srt).then_some(SRT_CAPS)
    }

    fn connect(
        &self,
        target: &PublishTarget,
        layout: &StreamLayout,
        abort: &AbortSignal,
    ) -> Result<Box<dyn PublishConnection>, PublishError> {
        if target.protocol != Protocol::Srt {
            return Err(PublishError::fatal(StreamFailure::UnsupportedProtocol));
        }
        layout
            .validate()
            .map_err(|_| PublishError::fatal(StreamFailure::Internal))?;
        SRT_CAPS.check(layout).map_err(PublishError::fatal)?;
        let muxer =
            TsMuxer::new(layout, SRT_CAPS.carried_audio_tracks(layout)).map_err(|error| {
                PublishError::fatal(match error {
                    TsError::Unsupported => StreamFailure::UnsupportedCodec,
                    TsError::Invalid => StreamFailure::Internal,
                })
            })?;
        let address = SrtAddress::new(
            &target.server_url,
            target.stream_key.as_ref(),
            target.srt_passphrase.as_ref(),
        )?;
        SrtConnection::open(&address, muxer, nominal_kbps(layout), &self.config, abort)
            .map(|connection| Box::new(connection) as _)
    }
}

/// The bitrate the encoders aim at, when the video has one.
fn nominal_kbps(layout: &StreamLayout) -> Option<u32> {
    let audio = layout.audio.first().map_or(0, |track| track.bitrate_kbps);
    Some(layout.video.bitrate_kbps?.saturating_add(audio))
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

    fn target(protocol: Protocol, url: &str) -> PublishTarget {
        PublishTarget {
            destination: DestinationId::from_raw(1),
            platform: PlatformId::custom(),
            protocol,
            server_url: url.into(),
            stream_key: Some(Secret::new("id_TEST")),
            srt_passphrase: None,
        }
    }

    fn layout(video: VideoCodec, audio: AudioCodec) -> StreamLayout {
        StreamLayout {
            video: VideoTrackInfo {
                codec: video,
                width: 64,
                height: 64,
                frame_rate: FrameRate::FPS_30,
                bitrate_kbps: Some(6_000),
                decoder_config: Bytes::from_static(&[1, 0x42, 0xC0, 0x1E, 0xFF, 0xE0, 0]),
                nal_framing: NalFraming::AnnexB,
            },
            audio: vec![AudioTrackInfo {
                codec: audio,
                sample_rate: 48_000,
                channels: 2,
                bitrate_kbps: 160,
                decoder_config: Bytes::from_static(&[0x11, 0x90]),
            }],
        }
    }

    #[test]
    fn it_carries_srt_only() {
        let transport = SrtTransport::default();
        assert_eq!(transport.capabilities(Protocol::Srt), Some(SRT_CAPS));
        for protocol in [Protocol::Rtmp, Protocol::Rtmps, Protocol::Whip] {
            assert_eq!(transport.capabilities(protocol), None);
        }
    }

    #[test]
    fn what_it_cannot_carry_fails_before_any_socket() {
        let transport = SrtTransport::default();
        let h264 = || layout(VideoCodec::H264, AudioCodec::Aac);
        let server = "srt://127.0.0.1:9";
        for (target, layout, failure) in [
            (
                target(Protocol::Whip, "https://127.0.0.1/whip"),
                h264(),
                StreamFailure::UnsupportedProtocol,
            ),
            (
                target(Protocol::Srt, server),
                layout(VideoCodec::Av1, AudioCodec::Aac),
                StreamFailure::UnsupportedCodec,
            ),
            (
                target(Protocol::Srt, server),
                layout(VideoCodec::H264, AudioCodec::Opus),
                StreamFailure::UnsupportedCodec,
            ),
            (
                target(Protocol::Srt, "srt://127.0.0.1:9?mode=listener"),
                h264(),
                StreamFailure::InvalidServerUrl,
            ),
        ] {
            let error = transport
                .connect(&target, &layout, &AbortSignal::new())
                .unwrap_err();
            assert_eq!(error, PublishError::fatal(failure));
        }
    }

    #[test]
    fn the_pace_is_known_when_the_encoder_has_a_target() {
        let mut layout = layout(VideoCodec::H264, AudioCodec::Aac);
        assert_eq!(nominal_kbps(&layout), Some(6_160));
        layout.audio.clear();
        assert_eq!(nominal_kbps(&layout), Some(6_000));
        layout.video.bitrate_kbps = None;
        assert_eq!(nominal_kbps(&layout), None);
    }
}
