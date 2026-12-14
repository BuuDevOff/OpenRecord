//! The Go Live service over fake ports and in-memory destinations. The
//! transport is a fake: nothing here opens a socket.

use std::sync::Arc;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::Protocol;

use super::*;
use crate::in_memory::{InMemoryCredentialStore, InMemoryDestinationRepository};
use crate::ports::destinations::Secret;
use crate::ports::live::GoLive;
use crate::ports::muxing::MuxingPort;
use crate::ports::streaming::{LinkStatus, StreamStatusPort};
use crate::services::destinations::DestinationDraft;
use crate::services::program_output::fakes::{
    streaming, wait_until, FakeLauncher, KeepingMuxing, LaneTransport,
};
use crate::services::program_output::{ProgramLauncher, ProgramRate};

fn draft(platform: &str, url: Option<&str>) -> DestinationDraft {
    DestinationDraft {
        platform: PlatformId::new(platform),
        channel: "test_channel".into(),
        protocol: Protocol::Rtmp,
        ingest_url: url.map(str::to_owned),
        enabled: true,
    }
}

fn resolved(platform: &str) -> ResolvedTarget {
    let id = DestinationId::from_raw(1);
    (
        id,
        Ok(PublishTarget {
            destination: id,
            platform: PlatformId::new(platform),
            protocol: Protocol::Rtmp,
            server_url: "rtmp://127.0.0.1/live".into(),
            stream_key: None,
        }),
    )
}

struct Rig {
    launcher: Arc<FakeLauncher>,
    destinations: Arc<DestinationService>,
    transport: Arc<LaneTransport>,
    streaming: Arc<StreamingService>,
    live: LiveService,
}

fn rig(launcher: FakeLauncher) -> Rig {
    let launcher = Arc::new(launcher);
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
        Arc::new(KeepingMuxing::default()) as Arc<dyn MuxingPort>,
    ));
    let destinations = Arc::new(DestinationService::new(
        Arc::new(InMemoryDestinationRepository::default()),
        Arc::new(InMemoryCredentialStore::default()),
    ));
    let transport = Arc::new(LaneTransport::default());
    let streaming = Arc::new(streaming(Arc::clone(&transport)));
    let live = LiveService::new(outputs, Arc::clone(&streaming), Arc::clone(&destinations));
    Rig {
        launcher,
        destinations,
        transport,
        streaming,
        live,
    }
}

#[test]
fn every_platform_takes_h264_and_only_a_custom_server_takes_more() {
    for platform in ["twitch", "youtube", "kick", "custom"] {
        assert!(platform_takes(&PlatformId::new(platform), VideoCodec::H264));
    }
    for codec in [VideoCodec::Av1, VideoCodec::Hevc] {
        assert!(platform_takes(&PlatformId::custom(), codec));
        for platform in ["twitch", "youtube", "kick"] {
            assert!(
                !platform_takes(&PlatformId::new(platform), codec),
                "{platform}"
            );
        }
    }
    assert!(!platform_takes(
        &PlatformId::new("not-in-catalog"),
        VideoCodec::Av1
    ));
}

#[test]
fn the_stream_bitrate_is_the_lowest_documented_limit() {
    // Twitch documents 6000 kbps, Kick 8000; a custom server nothing.
    assert_eq!(
        bitrate_cap(&[resolved("kick"), resolved("twitch"), resolved("custom")]),
        Some(6_000)
    );
    assert_eq!(bitrate_cap(&[resolved("custom")]), None);
    let unresolved = (
        DestinationId::from_raw(2),
        Err(crate::services::destinations::DestinationError::IngestUrlRequired),
    );
    assert_eq!(bitrate_cap(&[unresolved, resolved("kick")]), Some(8_000));
}

#[test]
fn going_live_with_no_channel_on_says_so_and_starts_nothing() {
    let rig = rig(FakeLauncher::new(VideoCodec::H264));
    assert_eq!(rig.live.status(), LiveStatus::Ready { problem: None });
    assert_eq!(rig.live.start(), Err(LiveError::NoDestination));
    assert_eq!(
        rig.live.status(),
        LiveStatus::Ready {
            problem: Some("Could not go live: Turn on a channel first.".into())
        }
    );
    assert_eq!(rig.launcher.launches(), Vec::<ProgramRate>::new());
    assert_eq!(rig.live.stop(), Err(LiveError::NotLive));
}

#[test]
fn nothing_to_capture_makes_go_live_unavailable() {
    let rig = rig(FakeLauncher::unavailable("No display to stream."));
    assert_eq!(
        rig.live.status(),
        LiveStatus::Unavailable {
            reason: "No display to stream.".into()
        }
    );
    assert_eq!(
        rig.live.start(),
        Err(LiveError::Unavailable("No display to stream.".into()))
    );
}

#[test]
fn going_live_streams_to_every_enabled_destination_until_stopped() {
    let rig = rig(FakeLauncher::new(VideoCodec::H264));
    let first = rig
        .destinations
        .add(
            &draft("custom", Some("rtmp://127.0.0.1/first")),
            Some(Secret::new("key-one")),
        )
        .unwrap();
    let second = rig
        .destinations
        .add(&draft("twitch", None), Some(Secret::new("key-two")))
        .unwrap();
    let off = rig
        .destinations
        .add(
            &draft("custom", Some("rtmp://127.0.0.1/off")),
            Some(Secret::new("key-three")),
        )
        .unwrap();
    rig.destinations.set_enabled(off, false).unwrap();

    assert_eq!(rig.live.start(), Ok(2));
    assert_eq!(rig.live.status(), LiveStatus::Live { destinations: 2 });
    assert_eq!(rig.live.start(), Err(LiveError::Busy));
    // Twitch documents 6000 kbps: the pipeline started for the stream
    // encodes at that constant bitrate.
    assert_eq!(
        rig.launcher.launches(),
        [ProgramRate::Stream {
            max_kbps: Some(6_000)
        }]
    );
    wait_until("both destinations to go live", || {
        rig.streaming
            .statuses()
            .iter()
            .all(|status| matches!(status.status, LinkStatus::Live { .. }))
    });
    assert_eq!(rig.launcher.capture.feed(30), 30);
    wait_until("30 frames on each destination", || {
        [first, second]
            .iter()
            .all(|id| rig.transport.received(id.get()).len() == 30)
    });
    assert_eq!(rig.transport.connects(off.get()), 0);

    assert_eq!(rig.live.stop(), Ok(()));
    assert_eq!(rig.live.status(), LiveStatus::Ready { problem: None });
    assert!(rig
        .streaming
        .statuses()
        .iter()
        .all(|status| status.status == LinkStatus::Stopped));
    // The pipeline stopped with the stream: its capture is closed.
    assert_eq!(rig.launcher.capture.feed(1), 0);
}

#[test]
fn av1_goes_only_to_a_custom_server() {
    let rig = rig(FakeLauncher::new(VideoCodec::Av1));
    let custom = rig
        .destinations
        .add(
            &draft("custom", Some("rtmp://127.0.0.1/own")),
            Some(Secret::new("key-one")),
        )
        .unwrap();
    let twitch = rig
        .destinations
        .add(&draft("twitch", None), Some(Secret::new("key-two")))
        .unwrap();
    assert_eq!(rig.live.start(), Ok(2));
    wait_until("the custom server to go live", || {
        rig.streaming.statuses().iter().any(|status| {
            status.destination == custom && matches!(status.status, LinkStatus::Live { .. })
        })
    });
    let refused = rig
        .streaming
        .statuses()
        .into_iter()
        .find(|status| status.destination == twitch)
        .unwrap();
    assert_eq!(
        refused.status,
        LinkStatus::Failed {
            reason: StreamFailure::UnsupportedCodec
        }
    );
    assert_eq!(rig.transport.connects(twitch.get()), 0, "no network I/O");
    assert_eq!(rig.transport.connects(custom.get()), 1);
    assert_eq!(rig.live.stop(), Ok(()));
}
