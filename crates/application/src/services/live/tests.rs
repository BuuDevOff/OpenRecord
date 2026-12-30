//! The Go Live service over fake ports and in-memory destinations. The
//! transport is a fake: nothing here opens a socket.

use std::collections::HashSet;
use std::sync::Arc;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::Protocol;

use super::*;
use crate::in_memory::{InMemoryCredentialStore, InMemoryDestinationRepository};
use crate::ports::destinations::Secret;
use crate::ports::live::GoLive;
use crate::ports::muxing::Container;
use crate::ports::muxing::MuxingPort;
use crate::ports::streaming::{LinkStatus, StreamStatusPort};
use crate::services::destinations::{DestinationDraft, StreamKeyChange};
use crate::services::mux_loop::SyncPolicy;
use crate::services::program_output::fakes::{
    streaming, wait_until, FakeLauncher, KeepingMuxing, LaneTransport,
};
use crate::services::program_output::{ProgramLauncher, ProgramRate, RecordingTarget, StreamLife};
use crate::services::recording::RecordingOutput;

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
            srt_passphrase: None,
        }),
    )
}

struct Rig {
    launcher: Arc<FakeLauncher>,
    outputs: Arc<ProgramOutputs>,
    muxing: Arc<KeepingMuxing>,
    destinations: Arc<DestinationService>,
    transport: Arc<LaneTransport>,
    streaming: Arc<StreamingService>,
    live: LiveService,
}

fn rig(launcher: FakeLauncher) -> Rig {
    rig_over(launcher, LaneTransport::default())
}

fn rig_over(launcher: FakeLauncher, transport: LaneTransport) -> Rig {
    let launcher = Arc::new(launcher);
    let muxing = Arc::new(KeepingMuxing::default());
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
        Arc::clone(&muxing) as Arc<dyn MuxingPort>,
    ));
    let destinations = Arc::new(DestinationService::new(
        Arc::new(InMemoryDestinationRepository::default()),
        Arc::new(InMemoryCredentialStore::default()),
    ));
    let transport = Arc::new(transport);
    let streaming = Arc::new(streaming(Arc::clone(&transport)));
    let live = LiveService::new(
        Arc::clone(&outputs),
        Arc::clone(&streaming),
        Arc::clone(&destinations),
    );
    Rig {
        launcher,
        outputs,
        muxing,
        destinations,
        transport,
        streaming,
        live,
    }
}

/// Feed `count` frames ten at a time, the next ten once every channel of
/// `ids` holds `base` plus what was fed so far. Ten frames are a third
/// of a second of media: fed at once, more than 700 ms of it would let
/// the congestion policy drop frames from a queue whose sender a busy
/// machine runs late, as it should for a real stream.
fn feed_in_steps(rig: &Rig, count: i64, ids: &[DestinationId], base: usize) {
    let mut fed = 0;
    while fed < count {
        let step = (count - fed).min(10);
        assert_eq!(rig.launcher.capture.feed(step), step);
        fed += step;
        let want = base + usize::try_from(fed).unwrap();
        wait_until(&format!("{want} frames on each channel"), || {
            ids.iter()
                .all(|id| rig.transport.received(id.get()).len() >= want)
        });
    }
}

#[test]
fn every_platform_takes_h264_and_only_a_custom_server_or_a_plugin_takes_more() {
    for platform in ["twitch", "youtube", "kick", "custom"] {
        assert!(platform_takes(&PlatformId::new(platform), VideoCodec::H264));
    }
    for codec in [VideoCodec::Av1, VideoCodec::Hevc] {
        assert!(platform_takes(&PlatformId::custom(), codec));
        assert!(platform_takes(&PlatformId::new("plugin"), codec));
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
    feed_in_steps(&rig, 30, &[first, second], 0);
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

fn status_of(rig: &Rig, id: DestinationId) -> LinkStatus {
    rig.streaming
        .statuses()
        .into_iter()
        .find(|status| status.destination == id)
        .map(|status| status.status)
        .expect("the destination has a status")
}

#[test]
fn a_retry_connects_one_failed_channel_while_the_others_and_the_recording_go_on() {
    let rig = rig(FakeLauncher::new(VideoCodec::H264));
    let healthy = rig
        .destinations
        .add(
            &draft("custom", Some("rtmp://127.0.0.1/own")),
            Some(Secret::new("key-one")),
        )
        .unwrap();
    // No key yet: it fails as the stream starts.
    let keyless = rig.destinations.add(&draft("twitch", None), None).unwrap();
    // Live first, then the recording joins at the stream's rate: a stream
    // joining a recording would switch the encoder's rate on a frame
    // (ADR-0090), which the program output tests cover.
    assert_eq!(rig.live.start(), Ok(2));
    rig.outputs
        .start_recording(RecordingTarget {
            container: Container::FMp4,
            sync_policy: SyncPolicy::Never,
            output: RecordingOutput {
                sink: Box::new(Vec::<u8>::new()),
                journal: None,
            },
        })
        .expect("the recording starts");
    wait_until("the healthy channel to go live", || {
        matches!(status_of(&rig, healthy), LinkStatus::Live { .. })
    });
    assert_eq!(
        status_of(&rig, keyless),
        LinkStatus::Failed {
            reason: StreamFailure::NotConfigured
        }
    );
    assert_eq!(rig.live.retry(healthy), Err(LiveError::NotFailed));
    // 37 frames: the encoder's own keyframes fall every 15, so the frame
    // after them is not one unless something asks for it.
    feed_in_steps(&rig, 37, &[healthy], 0);
    wait_until("37 frames on the healthy channel", || {
        rig.transport.received(healthy.get()).len() == 37
    });

    // Still no key: the retry reads it again and fails again.
    assert_eq!(rig.live.retry(keyless), Ok(()));
    assert_eq!(
        status_of(&rig, keyless),
        LinkStatus::Failed {
            reason: StreamFailure::NotConfigured
        }
    );
    // The key is set in Settings; the next retry connects.
    rig.destinations
        .edit(
            keyless,
            &draft("twitch", None),
            StreamKeyChange::Replace(Secret::new("key-two")),
        )
        .unwrap();
    assert_eq!(rig.live.retry(keyless), Ok(()));
    wait_until("the retried channel to go live", || {
        matches!(status_of(&rig, keyless), LinkStatus::Live { .. })
    });
    // The first frame after it goes live finds it waiting for a keyframe,
    // which the fan-out then asks of the encoder.
    assert_eq!(rig.launcher.capture.feed(1), 1);
    wait_until("38 frames on the healthy channel", || {
        rig.transport.received(healthy.get()).len() == 38
    });
    feed_in_steps(&rig, 29, &[healthy], 38);
    wait_until("67 frames on the healthy channel", || {
        rig.transport.received(healthy.get()).len() == 67
    });
    // The encoder's own next keyframe is frame 45, which would leave the
    // retried channel 22 frames: more means the asked keyframe came first.
    wait_until(
        "the retried channel to start before the encoder's keyframe",
        || rig.transport.received(keyless.get()).len() > 22,
    );
    let retried = rig.transport.received(keyless.get());
    assert!(retried[0].1, "the retried channel starts at a keyframe");
    assert_eq!(
        rig.transport.connects(healthy.get()),
        1,
        "never reconnected"
    );
    assert_eq!(rig.transport.connects(keyless.get()), 1);
    assert!(rig.outputs.is_recording(), "the recording runs on");

    assert_eq!(rig.live.stop(), Ok(()));
    assert_eq!(rig.live.retry(keyless), Err(LiveError::NotLive));
    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert_eq!(
        report.state,
        openrecord_domain::recording::RecordingState::Stopped
    );
    assert_eq!(rig.muxing.len(0), 67, "the recording kept every frame");
}

#[test]
fn going_live_while_the_recording_is_paused_says_to_resume_first() {
    let clock = Arc::new(openrecord_media_core::ManualMediaClock::new());
    let mut launcher = FakeLauncher::new(VideoCodec::H264);
    launcher.clock = Some(Arc::clone(&clock));
    let rig = rig(launcher);
    rig.destinations
        .add(
            &draft("custom", Some("rtmp://127.0.0.1/own")),
            Some(Secret::new("key-one")),
        )
        .unwrap();
    rig.outputs
        .start_recording(RecordingTarget {
            container: Container::FMp4,
            sync_policy: SyncPolicy::Never,
            output: RecordingOutput {
                sink: Box::new(Vec::<u8>::new()),
                journal: None,
            },
        })
        .expect("the recording starts");
    assert_eq!(rig.launcher.capture.feed(5), 5);
    wait_until("5 recorded packets", || rig.muxing.len(0) == 5);
    clock
        .set(openrecord_media_core::FrameRate::FPS_30.pts(5))
        .unwrap();
    rig.outputs.pause_recording().expect("it pauses");

    assert_eq!(
        rig.live.start(),
        Err(LiveError::Failed(super::RESUME_FIRST.to_owned()))
    );
    assert!(matches!(rig.live.status(), LiveStatus::Ready { .. }));
    assert!(rig.outputs.is_paused(), "the recording stays paused");
    rig.outputs.stop_recording().expect("the recording stops");
}

#[test]
fn a_stalled_channel_reads_congested_while_the_others_and_the_recording_keep_every_frame() {
    // The in-memory repository numbers destinations from 1, in order.
    const STALLED: u64 = 2;
    let rig = rig_over(
        FakeLauncher::new(VideoCodec::H264),
        LaneTransport {
            stalled: HashSet::from([STALLED]),
            ..LaneTransport::default()
        },
    );
    let healthy = rig
        .destinations
        .add(
            &draft("custom", Some("rtmp://127.0.0.1/own")),
            Some(Secret::new("key-one")),
        )
        .unwrap();
    let stalled = rig
        .destinations
        .add(
            &draft("custom", Some("rtmp://127.0.0.1/slow")),
            Some(Secret::new("key-two")),
        )
        .unwrap();
    assert_eq!(stalled.get(), STALLED);
    assert_eq!(rig.live.health(), None, "not live yet");
    assert_eq!(rig.live.start(), Ok(2));
    rig.outputs
        .start_recording(RecordingTarget {
            container: Container::FMp4,
            sync_policy: SyncPolicy::Never,
            output: RecordingOutput {
                sink: Box::new(Vec::<u8>::new()),
                journal: None,
            },
        })
        .expect("the recording starts");
    wait_until("both channels to go live", || {
        matches!(status_of(&rig, healthy), LinkStatus::Live { .. })
            && matches!(status_of(&rig, stalled), LinkStatus::Live { .. })
    });

    // Ten seconds of media: the stalled channel's first send never
    // returns meanwhile, so its own queue fills and drops.
    feed_in_steps(&rig, 300, &[healthy], 0);
    wait_until("300 recorded packets", || rig.muxing.len(0) == 300);
    // Its queue never drains: the port reads it congested now, with
    // the frames it dropped.
    wait_until("the stalled channel to read congested", || {
        rig.streaming.statuses().iter().any(|status| {
            status.destination == stalled
                && matches!(
                    status.status,
                    LinkStatus::Live {
                        dropped_frames,
                        congested: true,
                        ..
                    } if dropped_frames > 0
                )
        })
    });
    let slow = rig
        .streaming
        .statuses()
        .into_iter()
        .find(|status| status.destination == stalled)
        .expect("a status");
    assert!(slow.counters.dropped_gop > 0, "{:?}", slow.counters);
    assert!(slow.counters.congestion_events > 0, "{:?}", slow.counters);
    assert_eq!(rig.transport.received(stalled.get()).len(), 0);
    assert_eq!(
        rig.transport.connects(stalled.get()),
        1,
        "never reconnected"
    );
    // The healthy channel: every frame, in order, nothing dropped.
    let sent = rig.transport.received(healthy.get());
    assert_eq!(sent.len(), 300);
    assert!(sent
        .iter()
        .enumerate()
        .all(|(index, &(time, _))| time == i64::try_from(index).unwrap()));
    assert!(matches!(
        status_of(&rig, healthy),
        LinkStatus::Live {
            dropped_frames: 0,
            ..
        }
    ));
    // The program side is clean: nothing lost, nothing left out.
    let health = rig.live.health().expect("live");
    assert!(health.clean(), "{health:?}");
    assert_eq!(rig.live.status(), LiveStatus::Live { destinations: 2 });

    rig.transport.release();
    assert_eq!(rig.live.stop(), Ok(()));
    assert_eq!(rig.live.health(), None, "no stream any more");
    assert!(rig.outputs.is_recording(), "the recording goes on");
    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert_eq!(
        report.state,
        openrecord_domain::recording::RecordingState::Stopped
    );
    assert_eq!(rig.muxing.len(0), 300, "the recording kept every frame");
}

#[test]
fn going_live_gives_each_destination_the_mix_the_program_selects_for_it() {
    use crate::ports::audio_engine::TapId;
    use crate::ports::encoding::{AudioCodec, AudioEncoderConfig};
    use crate::services::audio_plan::outputs::StreamAudio;
    use crate::services::program_output::fakes::{tap_tag, FakeAudio, FakeEngine};
    use crate::services::recording_audio::{AudioTrackPlan, AAC_FRAME_SAMPLES};
    use openrecord_domain::ids::AudioTrackId;

    // The in-memory repository numbers destinations from 1, in order:
    // the first streams the streaming mix (Track 1), the second a mix of
    // its own.
    let own = DestinationId::from_raw(2);
    let track = |tap: TapId| AudioTrackPlan {
        tap,
        name: tap.to_string(),
        language: *b"und",
        default: false,
        encoder: AudioEncoderConfig {
            codec: AudioCodec::Aac,
            sample_rate: 48_000,
            channels: 2,
            bitrate_kbps: 160,
        },
        frame_samples: AAC_FRAME_SAMPLES,
    };
    let (streaming_mix, own_mix) = (
        TapId::Track(AudioTrackId::from_raw(1)),
        TapId::Destination(own),
    );
    let engine = Arc::new(FakeEngine::default());
    let rig = rig(FakeLauncher::with_audio(FakeAudio {
        engine: Arc::clone(&engine),
        tracks: 2,
        recorded: 0,
        streamed: Some(0),
        routed: Some(StreamAudio {
            tracks: vec![0, 1],
            streaming: Some(0),
            default: vec![0],
            destinations: vec![(own, vec![1])],
            ..StreamAudio::default()
        }),
        plan: Some(vec![track(streaming_mix), track(own_mix)]),
    }));
    let ids: Vec<DestinationId> = ["first", "second"]
        .iter()
        .map(|name| {
            rig.destinations
                .add(
                    &draft("custom", Some(&format!("rtmp://127.0.0.1/{name}"))),
                    Some(Secret::new("key")),
                )
                .unwrap()
        })
        .collect();
    assert_eq!(ids[1], own);

    assert_eq!(rig.live.start(), Ok(2));
    wait_until("both destinations to go live", || {
        rig.streaming
            .statuses()
            .iter()
            .all(|status| matches!(status.status, LinkStatus::Live { .. }))
    });
    // 1600 engine samples per frame at 30 fps.
    for step in 1..=3 {
        engine.feed_until(step * 10 * 1_600);
        feed_in_steps(&rig, 10, &ids, usize::try_from((step - 1) * 10).unwrap());
    }
    assert_eq!(rig.live.stop(), Ok(()));

    for (id, mix) in [(ids[0], streaming_mix), (ids[1], own_mix)] {
        let audio = rig.transport.received_audio(id.get());
        assert!(audio.len() > 20, "{audio:?}");
        assert!(
            audio
                .iter()
                .all(|seen| seen.track == 0 && seen.tag.to_bits() == tap_tag(mix).to_bits()),
            "destination {} publishes its own mix alone: {audio:?}",
            id.get()
        );
    }
    // One encoder per mix.
    assert_eq!(
        rig.launcher
            .encoding
            .audio_opens
            .load(std::sync::atomic::Ordering::SeqCst),
        2
    );
}

#[test]
fn the_stream_bitrate_follows_the_destinations_profiles() {
    use openrecord_domain::canvas::CanvasSet;
    use openrecord_domain::stream::profile::DestinationProfile;

    let rig = rig(FakeLauncher::new(VideoCodec::H264));
    let twitch = rig
        .destinations
        .add(&draft("twitch", None), Some(Secret::new("key-one")))
        .unwrap();
    let custom = rig
        .destinations
        .add(
            &draft("custom", Some("rtmp://127.0.0.1/own")),
            Some(Secret::new("key-two")),
        )
        .unwrap();
    rig.destinations
        .set_profile(
            custom,
            &DestinationProfile {
                video_kbps: Some(3_500),
                ..DestinationProfile::default()
            },
            &CanvasSet::standard(),
        )
        .unwrap();
    assert_eq!(rig.live.start(), Ok(2));
    // Twitch documents 6000 kbps; the custom server asks for 3500.
    assert_eq!(
        rig.launcher.launches(),
        [ProgramRate::Stream {
            max_kbps: Some(3_500)
        }]
    );
    wait_until("both destinations to go live", || {
        [twitch, custom]
            .iter()
            .all(|id| matches!(status_of(&rig, *id), LinkStatus::Live { .. }))
    });
    assert_eq!(rig.live.stop(), Ok(()));
}

#[test]
fn a_destination_asking_for_another_codec_fails_alone_without_network_io() {
    use openrecord_domain::canvas::CanvasSet;
    use openrecord_domain::stream::profile::{DestinationProfile, StreamCodec};

    let rig = rig(FakeLauncher::new(VideoCodec::H264));
    let plain = rig
        .destinations
        .add(
            &draft("custom", Some("rtmp://127.0.0.1/plain")),
            Some(Secret::new("key-one")),
        )
        .unwrap();
    let hevc = rig
        .destinations
        .add(
            &draft("custom", Some("rtmp://127.0.0.1/hevc")),
            Some(Secret::new("key-two")),
        )
        .unwrap();
    rig.destinations
        .set_profile(
            hevc,
            &DestinationProfile {
                codec: Some(StreamCodec::Hevc),
                ..DestinationProfile::default()
            },
            &CanvasSet::standard(),
        )
        .unwrap();
    assert_eq!(rig.live.start(), Ok(2));
    wait_until("the plain destination to go live", || {
        matches!(status_of(&rig, plain), LinkStatus::Live { .. })
    });
    assert_eq!(
        status_of(&rig, hevc),
        LinkStatus::Failed {
            reason: StreamFailure::UnsupportedCodec
        }
    );
    assert_eq!(rig.transport.connects(hevc.get()), 0, "no network I/O");
    // A retry reads the profile again and is refused the same way.
    assert_eq!(rig.live.retry(hevc), Ok(()));
    assert_eq!(
        status_of(&rig, hevc),
        LinkStatus::Failed {
            reason: StreamFailure::UnsupportedCodec
        }
    );
    assert_eq!(rig.transport.connects(hevc.get()), 0);
    assert_eq!(rig.live.stop(), Ok(()));
}

// ----- one channel stopped and started alone (ADR-0234) ------------------------

mod one_channel;

#[test]
fn a_stream_whose_encoder_fails_ends_with_why_and_the_next_one_starts() {
    let rig = rig(FakeLauncher::new(VideoCodec::H264));
    let id = rig
        .destinations
        .add(
            &draft("custom", Some("rtmp://127.0.0.1/own")),
            Some(Secret::new("test-key")),
        )
        .unwrap();
    *rig.launcher.encoding.fail_after.lock().unwrap() = Some(5);
    assert_eq!(rig.live.start(), Ok(1));
    let _ = rig.launcher.capture.feed(12);
    wait_until("the stream to end on its own", || {
        rig.live.status()
            == LiveStatus::Ready {
                problem: Some(STREAM_LOST.into()),
            }
    });
    assert!(!rig.outputs.is_streaming());
    assert_eq!(rig.live.health(), None);
    let statuses = rig.streaming.statuses();
    assert_eq!(statuses[0].status, LinkStatus::Stopped);
    assert_eq!(rig.live.stop(), Err(LiveError::NotLive));

    *rig.launcher.encoding.fail_after.lock().unwrap() = None;
    assert_eq!(rig.live.start(), Ok(1));
    let before = rig.transport.received(id.get()).len();
    wait_until("the channel live again", || {
        matches!(rig.streaming.statuses()[0].status, LinkStatus::Live { .. })
    });
    assert_eq!(rig.launcher.capture.feed(3), 3);
    wait_until("the frames of the new stream", || {
        rig.transport.received(id.get()).len() == before + 3
    });
    assert_eq!(rig.live.stop(), Ok(()));
}

/// A stream whose every channel failed ends after the grace, says why,
/// and leaves the recording on the program running.
#[test]
fn a_stream_whose_every_channel_failed_ends_and_the_recording_goes_on() {
    // The server of the second channel refuses every connection.
    let mut rig = rig_over(
        FakeLauncher::new(VideoCodec::H264),
        LaneTransport {
            refusing: HashSet::from([2]),
            ..LaneTransport::default()
        },
    );
    rig.live = rig.live.with_all_failed_grace(Duration::ZERO);
    // The first has no key: it fails as the stream starts.
    let first = rig.destinations.add(&draft("twitch", None), None).unwrap();
    let refused = rig
        .destinations
        .add(
            &draft("custom", Some("rtmp://127.0.0.1/own")),
            Some(Secret::new("test-key")),
        )
        .unwrap();
    assert_eq!(refused.get(), 2);
    assert_eq!(rig.live.start(), Ok(2));
    rig.outputs
        .start_recording(RecordingTarget {
            container: Container::FMp4,
            sync_policy: SyncPolicy::Never,
            output: RecordingOutput {
                sink: Box::new(Vec::<u8>::new()),
                journal: None,
            },
        })
        .expect("the recording starts");
    assert_eq!(
        status_of(&rig, first),
        LinkStatus::Failed {
            reason: StreamFailure::NotConfigured
        }
    );
    wait_until("the stream to end", || {
        rig.live.status()
            == LiveStatus::Ready {
                problem: Some(EVERY_CHANNEL_FAILED.into()),
            }
    });
    assert!(
        rig.transport.connects(refused.get()) > 1,
        "the reconnections came first"
    );
    assert!(!rig.outputs.is_streaming());
    assert_eq!(rig.live.stop(), Err(LiveError::NotLive));
    assert!(rig.outputs.is_recording(), "the recording goes on");
    let before = rig.muxing.len(0);
    assert_eq!(rig.launcher.capture.feed(6), 6);
    wait_until("the recording's frames", || rig.muxing.len(0) == before + 6);
    rig.outputs.stop_recording().expect("the recording stops");
}

/// The stream stays live while one channel is up, while the user stopped
/// one alone, and during the grace, when a channel connected again keeps
/// it.
#[test]
fn a_failed_channel_alone_or_a_stopped_one_does_not_end_the_stream() {
    let mut rig = rig(FakeLauncher::new(VideoCodec::H264));
    rig.live = rig.live.with_all_failed_grace(Duration::ZERO);
    let healthy = rig
        .destinations
        .add(
            &draft("custom", Some("rtmp://127.0.0.1/own")),
            Some(Secret::new("test-key")),
        )
        .unwrap();
    let keyless = rig.destinations.add(&draft("twitch", None), None).unwrap();
    assert_eq!(rig.live.start(), Ok(2));
    wait_until("the healthy channel to go live", || {
        matches!(status_of(&rig, healthy), LinkStatus::Live { .. })
    });
    assert_eq!(rig.live.status(), LiveStatus::Live { destinations: 2 });
    rig.live.stop_destination(healthy).expect("stopped alone");
    assert_eq!(rig.live.status(), LiveStatus::Live { destinations: 2 });
    assert_eq!(rig.live.stop(), Ok(()));

    // Alone and failed, within the grace: a retry still finds a stream.
    rig.live = rig.live.with_all_failed_grace(ALL_FAILED_GRACE);
    rig.destinations.set_enabled(healthy, false).unwrap();
    assert_eq!(rig.live.start(), Ok(1));
    assert_eq!(rig.live.status(), LiveStatus::Live { destinations: 1 });
    assert_eq!(rig.live.retry(keyless), Ok(()));
    assert_eq!(rig.live.status(), LiveStatus::Live { destinations: 1 });
    assert_eq!(rig.live.stop(), Ok(()));
}

#[test]
fn a_recording_started_over_a_lost_stream_does_not_make_it_read_live() {
    let rig = rig(FakeLauncher::new(VideoCodec::H264));
    rig.destinations
        .add(
            &draft("custom", Some("rtmp://127.0.0.1/own")),
            Some(Secret::new("test-key")),
        )
        .unwrap();
    *rig.launcher.encoding.fail_after.lock().unwrap() = Some(5);
    assert_eq!(rig.live.start(), Ok(1));
    let _ = rig.launcher.capture.feed(12);
    wait_until("the pipeline to end", || {
        rig.outputs.stream_life() == StreamLife::Ended
    });
    // Nobody read the status yet: Record starts a pipeline of its own.
    *rig.launcher.encoding.fail_after.lock().unwrap() = None;
    let recording = rig
        .outputs
        .start_recording(RecordingTarget {
            container: Container::FMp4,
            sync_policy: SyncPolicy::Never,
            output: RecordingOutput {
                sink: Box::new(Vec::<u8>::new()),
                journal: None,
            },
        })
        .expect("the recording starts");
    assert_eq!(rig.outputs.stream_life(), StreamLife::Ended);
    wait_until("the stream to end on its own", || {
        matches!(rig.live.status(), LiveStatus::Ready { problem: Some(_) })
    });
    assert_eq!(rig.launcher.capture.feed(6), 6);
    wait_until("the recording to go on", || rig.muxing.len(0) == 6);
    assert_eq!(recording.ended(), None);
    rig.outputs.stop_recording().expect("the recording stops");
}

/// The scene on air, as a test sets it.
#[derive(Default)]
struct OnAir(Mutex<Option<String>>);

impl SceneOnAir for OnAir {
    fn scene_on_air(&self) -> Option<String> {
        self.0.lock().unwrap().clone()
    }
}

#[test]
fn going_live_without_a_scene_is_refused_until_there_is_one() {
    let mut rig = rig(FakeLauncher::new(VideoCodec::H264));
    let scene = Arc::new(OnAir::default());
    rig.live = rig.live.with_scene(Arc::clone(&scene) as _);
    rig.destinations
        .add(&draft("custom", Some("rtmp://127.0.0.1/live")), None)
        .unwrap();
    assert_eq!(rig.live.start(), Err(LiveError::NoScene));
    assert_eq!(
        rig.live.status(),
        LiveStatus::Ready {
            problem: Some("Could not go live: Add a scene first.".into())
        }
    );
    assert_eq!(rig.launcher.launches(), Vec::<ProgramRate>::new());
    *scene.0.lock().unwrap() = Some("Main".to_owned());
    assert_eq!(rig.live.start(), Ok(1));
    // A scene removed meanwhile does not hold the stream.
    *scene.0.lock().unwrap() = None;
    rig.live.stop().unwrap();
}
