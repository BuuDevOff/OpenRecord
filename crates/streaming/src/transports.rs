//! Every protocol behind one [`PublishTransport`] (ADR-0312).

use std::sync::Arc;

use openrecord_application::ports::streaming::{
    AbortSignal, PublishConnection, PublishError, PublishTransport, StreamFailure, StreamLayout,
    TransportCaps,
};
use openrecord_application::services::destinations::PublishTarget;
use openrecord_domain::stream::Protocol;

use crate::{RtmpTransport, SrtTransport, WhipTransport};

/// Publishes to each destination over the protocol it uses. Opens nothing
/// until a destination connects.
#[derive(Debug, Default)]
pub struct StreamTransports {
    /// RTMP and RTMPS.
    pub rtmp: RtmpTransport,
    /// SRT.
    pub srt: SrtTransport,
    /// WHIP.
    pub whip: WhipTransport,
    /// The plugins that take the stream (ADR-0452); without them, a
    /// destination that is one is refused.
    pub plugins: Option<Arc<dyn PublishTransport>>,
}

impl StreamTransports {
    fn of(&self, protocol: Protocol) -> Option<&dyn PublishTransport> {
        Some(match protocol {
            Protocol::Rtmp | Protocol::Rtmps => &self.rtmp,
            Protocol::Srt => &self.srt,
            Protocol::Whip => &self.whip,
            Protocol::Plugin => return self.plugins.as_deref(),
        })
    }
}

impl PublishTransport for StreamTransports {
    fn capabilities(&self, protocol: Protocol) -> Option<TransportCaps> {
        self.of(protocol)?.capabilities(protocol)
    }

    fn target_capabilities(&self, target: &PublishTarget) -> Option<TransportCaps> {
        self.of(target.protocol)?.target_capabilities(target)
    }

    fn connect(
        &self,
        target: &PublishTarget,
        layout: &StreamLayout,
        abort: &AbortSignal,
    ) -> Result<Box<dyn PublishConnection>, PublishError> {
        self.of(target.protocol)
            .ok_or(PublishError::fatal(StreamFailure::UnsupportedProtocol))?
            .connect(target, layout, abort)
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::encoding::{AudioCodec, VideoCodec};
    use openrecord_domain::ids::DestinationId;
    use openrecord_domain::platform::PlatformId;
    use openrecord_domain::stream::profile::{protocol_carries_codec, StreamCodec};

    use super::*;

    fn network() -> impl Iterator<Item = Protocol> {
        let all = Protocol::ALL.into_iter();
        all.filter(|protocol| *protocol != Protocol::Plugin)
    }

    #[test]
    fn every_protocol_has_a_transport_with_its_own_codecs() {
        let transports = StreamTransports::default();
        let caps = |protocol| transports.capabilities(protocol).unwrap();
        for protocol in network() {
            assert!(caps(protocol).supports_video(VideoCodec::H264));
        }
        assert_eq!(transports.capabilities(Protocol::Plugin), None);
        assert!(caps(Protocol::Rtmps).supports_video(VideoCodec::Av1));
        assert!(!caps(Protocol::Srt).supports_video(VideoCodec::Av1));
        assert!(caps(Protocol::Srt).supports_audio(AudioCodec::Aac));
        assert!(!caps(Protocol::Whip).supports_audio(AudioCodec::Aac));
        assert!(caps(Protocol::Whip).supports_audio(AudioCodec::Opus));
    }

    /// The destination form offers the codecs the domain says each protocol
    /// carries: the same ones the transports take.
    #[test]
    fn the_codecs_offered_for_a_protocol_are_those_its_transport_carries() {
        let transports = StreamTransports::default();
        for protocol in network() {
            let caps = transports.capabilities(protocol).unwrap();
            for (offered, codec) in [
                (StreamCodec::H264, VideoCodec::H264),
                (StreamCodec::Hevc, VideoCodec::Hevc),
                (StreamCodec::Av1, VideoCodec::Av1),
            ] {
                assert_eq!(
                    protocol_carries_codec(protocol, offered),
                    caps.supports_video(codec),
                    "{offered} over {protocol:?}"
                );
            }
        }
    }

    #[test]
    fn a_platform_keeps_what_its_transport_gives_it() {
        let transports = StreamTransports::default();
        let target = PublishTarget {
            destination: DestinationId::from_raw(1),
            platform: PlatformId::new("twitch"),
            protocol: Protocol::Rtmps,
            server_url: "rtmps://127.0.0.1:9/app/".into(),
            stream_key: None,
            srt_passphrase: None,
        };
        let caps = transports.target_capabilities(&target).unwrap();
        assert_eq!(caps.max_audio_tracks, 2);
    }
}
