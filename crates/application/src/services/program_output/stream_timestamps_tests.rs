//! The stream's timestamp guard on the program pipeline (ADR-0100): a
//! packet that repeats the previous one's time is left out before any
//! destination sees it, the stream resumes at a keyframe asked of the
//! encoder at once, not at the encoder's own next one, and the stream's
//! health counts it while the stream runs, apart from the recording's
//! guard.

use std::sync::Arc;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;

use super::fakes::{streaming, wait_until, FakeLauncher, KeepingMuxing, LaneTransport, GOP};
use super::*;
use crate::ports::destinations::Secret;
use crate::ports::encoding::VideoCodec;
use crate::ports::streaming::{LinkStatus, StreamStatusPort};
use crate::services::destinations::{PublishTarget, ResolvedTarget};
use crate::services::streaming::StreamingService;

const CHANNEL: u64 = 1;

fn target() -> ResolvedTarget {
    let id = DestinationId::from_raw(CHANNEL);
    (
        id,
        Ok(PublishTarget {
            destination: id,
            platform: PlatformId::custom(),
            protocol: Protocol::Rtmp,
            server_url: "rtmp://127.0.0.1/live".into(),
            stream_key: Some(Secret::new("test-key")),
            srt_passphrase: None,
        }),
    )
}

struct Rig {
    launcher: Arc<FakeLauncher>,
    muxing: Arc<KeepingMuxing>,
    outputs: ProgramOutputs,
    transport: Arc<LaneTransport>,
    service: StreamingService,
}

impl Rig {
    /// A rig whose encoder stamps frame `repeat_at` with the time of the
    /// frame before it.
    fn repeating_at(repeat_at: Option<i64>) -> Self {
        let launcher = Arc::new(FakeLauncher::new(VideoCodec::H264));
        *launcher.encoding.repeat_time_at.lock().unwrap() = repeat_at;
        let muxing = Arc::new(KeepingMuxing::default());
        let outputs = ProgramOutputs::new(
            Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
            Arc::clone(&muxing) as Arc<dyn MuxingPort>,
        );
        let transport = Arc::new(LaneTransport::default());
        let service = streaming(Arc::clone(&transport));
        Self {
            launcher,
            muxing,
            outputs,
            transport,
            service,
        }
    }

    fn go_live(&self) {
        let service = &self.service;
        self.outputs
            .start_stream(None, |layout| service.start(vec![target()], layout))
            .expect("the stream starts");
        wait_until("the channel to go live", || {
            self.service
                .statuses()
                .iter()
                .all(|status| matches!(status.status, LinkStatus::Live { .. }))
        });
    }

    fn health(&self) -> StreamHealth {
        self.outputs.stream_health().expect("a stream runs")
    }

    /// Feed one frame and wait until the stream's guard judged it: the
    /// channel received it, or the guard left it out.
    fn feed_one(&self) {
        let before =
            self.transport.received(CHANNEL).len() as u64 + self.health().timestamps.rejected();
        assert_eq!(self.launcher.capture.feed(1), 1);
        wait_until("the guard to judge the frame", || {
            self.transport.received(CHANNEL).len() as u64 + self.health().timestamps.rejected()
                > before
        });
    }
}

#[test]
fn a_repeated_time_is_left_out_of_the_stream_until_a_keyframe_it_asks_for() {
    let rig = Rig::repeating_at(Some(5));
    assert_eq!(rig.outputs.stream_health(), None, "no stream yet");
    rig.go_live();
    assert_eq!(rig.health(), StreamHealth::default());

    for _ in 0..12 {
        rig.feed_one();
    }
    let received = rig.transport.received(CHANNEL);
    let health = rig.health();
    // Frame 5 repeats frame 4's time: left out, then every picture up to
    // the keyframe the fan-out asked for, which comes well before the
    // encoder's own at frame 15.
    assert_eq!(health.timestamps.decode_not_increasing, 1);
    assert_eq!(
        received.len() as u64 + health.timestamps.rejected(),
        12,
        "every frame was sent or left out: {received:?}"
    );
    let times: Vec<i64> = received.iter().map(|&(time, _)| time).collect();
    assert_eq!(&times[..5], &[0, 1, 2, 3, 4]);
    let resumed = received[5];
    assert!(resumed.1, "the stream resumes at a keyframe: {received:?}");
    assert!(
        resumed.0 < GOP,
        "the asked keyframe came first: {received:?}"
    );
    assert!(
        times.windows(2).all(|pair| pair[1] > pair[0]),
        "the channel saw its times move forward: {times:?}"
    );
    assert_eq!(
        received[5..]
            .iter()
            .filter(|&&(_, keyframe)| keyframe)
            .count(),
        1,
        "one keyframe asked for the resync: {received:?}"
    );
    assert_eq!(health.frames_lost, 0);

    let report = rig.outputs.stop_stream().expect("the stream stops");
    let channel = report.destinations[0];
    assert_eq!(channel.counters.rejected, 0, "the lane refused nothing");
    assert_eq!(rig.outputs.stream_health(), None, "the stream ended");
}

#[test]
fn the_stream_and_the_recording_judge_their_times_apart() {
    let rig = Rig::repeating_at(None);
    rig.go_live();
    let clock = rig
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
    // Half a second at a time: a channel that is behind by more than its
    // queue holds leaves frames out, as it should.
    for frames in [15, 30] {
        assert_eq!(rig.launcher.capture.feed(GOP), GOP);
        wait_until("every frame recorded and streamed", || {
            rig.muxing.len(0) == frames && rig.transport.received(CHANNEL).len() == frames
        });
    }
    assert!(clock.timestamps().clean());
    assert_eq!(rig.health(), StreamHealth::default());

    // The stream leaves; the recording goes on, its guard untouched.
    rig.outputs.stop_stream().expect("the stream stops");
    assert_eq!(rig.outputs.stream_health(), None);
    assert!(rig.outputs.is_recording());
    assert_eq!(rig.launcher.capture.feed(GOP), GOP);
    wait_until("the recording to go on", || rig.muxing.len(0) == 45);
    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert!(report.timestamps.clean());
    assert_eq!(report.mux.packets_written, 45);
}
