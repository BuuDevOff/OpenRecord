//! Every protocol behind one [`PublishTransport`] (ADR-0312).

use openrecord_application::ports::streaming::{
    AbortSignal, PublishConnection, PublishError, PublishTransport, StreamLayout, TransportCaps,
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
}

impl StreamTransports {
    fn of(&self, protocol: Protocol) -> &dyn PublishTransport {
        match protocol {
            Protocol::Rtmp | Protocol::Rtmps => &self.rtmp,
            Protocol::Srt => &self.srt,
            Protocol::Whip => &self.whip,
        }
    }
}

impl PublishTransport for StreamTransports {
    fn capabilities(&self, protocol: Protocol) -> Option<TransportCaps> {
        self.of(protocol).capabilities(protocol)
    }

    fn target_capabilities(&self, target: &PublishTarget) -> Option<TransportCaps> {
        self.of(target.protocol).target_capabilities(target)
    }

    fn connect(
        &self,
        target: &PublishTarget,
        layout: &StreamLayout,
        abort: &AbortSignal,
    ) -> Result<Box<dyn PublishConnection>, PublishError> {
        self.of(target.protocol).connect(target, layout, abort)
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::encoding::{AudioCodec, VideoCodec};
    use openrecord_domain::ids::DestinationId;
    use openrecord_domain::platform::PlatformId;

    use super::*;

    #[test]
    fn every_protocol_has_a_transport_with_its_own_codecs() {
        let transports = StreamTransports::default();
        let caps = |protocol| transports.capabilities(protocol).unwrap();
        for protocol in Protocol::ALL {
            assert!(caps(protocol).supports_video(VideoCodec::H264));
        }
        assert!(caps(Protocol::Rtmps).supports_video(VideoCodec::Av1));
        assert!(!caps(Protocol::Srt).supports_video(VideoCodec::Av1));
        assert!(caps(Protocol::Srt).supports_audio(AudioCodec::Aac));
        assert!(!caps(Protocol::Whip).supports_audio(AudioCodec::Aac));
        assert!(caps(Protocol::Whip).supports_audio(AudioCodec::Opus));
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
