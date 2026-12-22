//! The program outputs over fake ports: one capture and one encoder for
//! a recording and a stream in either order, the encoder's rate switched
//! for a stream that joins a recording and back when it leaves
//! (ADR-0090), a recording that joins a stream at a keyframe, and a
//! stalled destination that never costs the recording a frame (TASK.md
//! 9.7a).

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicI64};
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::recording::RecordingState;
use openrecord_domain::stream::Protocol;

use super::fakes::{
    fake_rate, streaming, wait_until, AudioSeen, FakeAudio, FakeEngine, FakeLauncher,
    KeepingMuxing, LaneTransport, Switched, AUDIO_BLOCK, GOP,
};
use super::*;
use crate::ports::destinations::Secret;
use crate::ports::encoding::VideoCodec;
use crate::ports::streaming::{LinkStatus, StreamFailure, StreamStatusPort};
use crate::services::destinations::{PublishTarget, ResolvedTarget};
use crate::services::streaming::StreamingService;

const HEALTHY: u64 = 1;
const STALLED: u64 = 2;
const REFUSING: u64 = 3;

fn target(destination: u64) -> ResolvedTarget {
    let id = DestinationId::from_raw(destination);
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
    engine: Arc<FakeEngine>,
    muxing: Arc<KeepingMuxing>,
    outputs: ProgramOutputs,
    transport: Arc<LaneTransport>,
    service: Arc<StreamingService>,
}

impl Rig {
    fn new(transport: LaneTransport) -> Self {
        Self::over(
            transport,
            FakeLauncher::new(VideoCodec::H264),
            Arc::default(),
        )
    }

    /// A rig whose pipelines encode `tracks` audio tracks, the first
    /// `recorded` recorded and `streamed` streamed.
    fn with_audio(
        transport: LaneTransport,
        tracks: usize,
        recorded: usize,
        streamed: Option<usize>,
    ) -> Self {
        let engine = Arc::new(FakeEngine::default());
        let launcher = FakeLauncher::with_audio(FakeAudio {
            engine: Arc::clone(&engine),
            tracks,
            recorded,
            streamed,
            routed: None,
            plan: None,
        });
        Self::over(transport, launcher, engine)
    }

    fn over(transport: LaneTransport, launcher: FakeLauncher, engine: Arc<FakeEngine>) -> Self {
        let launcher = Arc::new(launcher);
        let muxing = Arc::new(KeepingMuxing::default());
        let outputs = ProgramOutputs::new(
            Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
            Arc::clone(&muxing) as Arc<dyn MuxingPort>,
        );
        let transport = Arc::new(transport);
        let service = Arc::new(streaming(Arc::clone(&transport)));
        Self {
            launcher,
            engine,
            muxing,
            outputs,
            transport,
            service,
        }
    }

    fn record(&self) -> RecordingClock {
        self.outputs
            .start_recording(RecordingTarget {
                container: Container::FMp4,
                sync_policy: SyncPolicy::Never,
                output: RecordingOutput {
                    sink: Box::new(Vec::<u8>::new()),
                    journal: None,
                },
            })
            .expect("the recording starts")
    }

    fn go_live(&self, destinations: &[u64], max_kbps: Option<u32>) -> ProgramVideo {
        let resolved = destinations.iter().map(|&id| target(id)).collect();
        let service = &self.service;
        self.outputs
            .start_stream(max_kbps, |layout| service.start(resolved, layout))
            .expect("the stream starts")
    }

    fn feed(&self, frames: i64) {
        assert_eq!(self.launcher.capture.feed(frames), frames);
    }

    /// Run `action` while frames are fed one at a time, as a capture
    /// delivers them, so that a rate switch it asks for meets a frame.
    /// Returns what it returned and how many frames were fed.
    fn while_feeding<T>(&self, action: impl FnOnce() -> T) -> (T, i64) {
        let done = AtomicBool::new(false);
        let fed = AtomicI64::new(0);
        let result = std::thread::scope(|scope| {
            scope.spawn(|| {
                while !done.load(Ordering::SeqCst) {
                    if self.launcher.capture.feed(1) == 1 {
                        fed.fetch_add(1, Ordering::SeqCst);
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            });
            let result = action();
            done.store(true, Ordering::SeqCst);
            result
        });
        (result, fed.load(Ordering::SeqCst))
    }

    /// Feed `frames` ten at a time (a third of a second), each ten once
    /// `healthy` has every frame fed so far. A capture delivers at its
    /// frame rate; a burst of more than 700 ms of video
    /// (`CongestionPolicy::DEFAULT`) to a lane starved of CPU by a loaded
    /// machine is congestion, and the lane drops frames, as it should.
    fn feed_paced(&self, frames: i64, healthy: u64) {
        let start = i64::try_from(self.transport.received(healthy).len()).unwrap();
        let mut fed = 0;
        while fed < frames {
            let step = (frames - fed).min(10);
            self.feed(step);
            fed += step;
            let want = usize::try_from(start + fed).unwrap();
            wait_until("the healthy lane to keep up", || {
                self.transport.received(healthy).len() >= want
            });
        }
    }

    /// Feed `frames` frames ten at a time, each ten with the audio that
    /// covers them fed first, and, with `healthy`, once that destination
    /// has every frame fed so far.
    fn feed_av(&self, frames: i64, healthy: Option<u64>) {
        let start = self.launcher.capture.next_index();
        let healthy_start = healthy.map_or(0, |id| {
            i64::try_from(self.transport.received(id).len()).unwrap()
        });
        let mut fed = 0;
        while fed < frames {
            let step = (frames - fed).min(10);
            self.engine
                .feed_until((start + fed + step) * SAMPLES_PER_FRAME);
            self.feed(step);
            fed += step;
            if let Some(id) = healthy {
                let want = usize::try_from(healthy_start + fed).unwrap();
                wait_until("the healthy lane to keep up", || {
                    self.transport.received(id).len() >= want
                });
            }
        }
    }

    fn status(&self, destination: u64) -> LinkStatus {
        self.service
            .statuses()
            .into_iter()
            .find(|status| status.destination.get() == destination)
            .map(|status| status.status)
            .expect("the destination has a status")
    }

    fn wait_live(&self, destinations: &[u64]) {
        wait_until("the destinations to go live", || {
            destinations
                .iter()
                .all(|&id| matches!(self.status(id), LinkStatus::Live { .. }))
        });
    }
}

/// `count` packets with decode times `first..`, a keyframe first.
/// Engine samples in one frame at 30 fps.
const SAMPLES_PER_FRAME: i64 = 1_600;

/// Check that `packets` follow each other without gap or overlap, from
/// `first`, and end at `end`: the gate cuts blocks where the video was,
/// so a packet may carry part of one.
fn seamless(packets: &[AudioSeen], first: i64, end: i64) {
    assert_eq!(packets.first().map(|packet| packet.pts), Some(first));
    for pair in packets.windows(2) {
        assert_eq!(pair[1].pts, pair[0].pts + pair[0].samples, "{pair:?}");
    }
    let last = packets.last().expect("packets");
    assert_eq!(last.pts + last.samples, end);
}

fn contiguous(file: &[(i64, bool)], first: i64, count: usize) {
    assert_eq!(file.len(), count, "packets in the file");
    assert!(file[0].1, "the file starts with a keyframe");
    for (offset, (dts, _)) in file.iter().enumerate() {
        assert_eq!(*dts, first + i64::try_from(offset).unwrap(), "{file:?}");
    }
}

#[test]
fn a_recording_then_a_stream_share_one_capture_and_one_encoder() {
    let rig = Rig::new(LaneTransport::default());
    let recording = rig.record();
    rig.feed(30);
    wait_until("30 recorded packets", || rig.muxing.len(0) == 30);

    let (video, joining) = rig.while_feeding(|| rig.go_live(&[HEALTHY], Some(4_500)));
    // The encoder was opened for the recording at constant quality; the
    // stream switched it to its bitrate (ADR-0090).
    assert_eq!(video.bitrate_kbps, Some(4_500));
    assert_eq!(video.codec, VideoCodec::H264);
    let switched = rig.launcher.encoding.switched();
    assert_eq!(switched.len(), 1, "{switched:?}");
    assert_eq!(
        switched[0].mode,
        fake_rate(ProgramRate::Stream {
            max_kbps: Some(4_500)
        })
    );
    assert!(
        !switched[0].keyframe,
        "the stream asks for its own keyframe"
    );
    assert!(
        (30..=30 + joining).contains(&switched[0].frame),
        "{switched:?}"
    );
    rig.wait_live(&[HEALTHY]);
    rig.feed_paced(60, HEALTHY);
    let fed = 90 + joining;
    wait_until("every frame recorded", || {
        rig.muxing.len(0) == usize::try_from(fed).unwrap()
    });

    // The stream starts on a keyframe at its rate, and has every frame
    // from there on.
    let streamed = rig.transport.received(HEALTHY);
    let (first, key) = streamed[0];
    assert!(key, "the stream starts on a keyframe");
    assert!(first >= switched[0].frame, "{first}");
    assert_eq!(streamed.last().map(|packet| packet.0), Some(fed - 1));
    assert_eq!(streamed.len(), usize::try_from(fed - first).unwrap());

    let (stream, leaving) = rig.while_feeding(|| rig.outputs.stop_stream());
    let stream = stream.expect("the stream stops");
    assert_eq!(stream.destinations[0].status, LinkStatus::Stopped);
    assert!(rig.outputs.is_recording(), "the recording goes on");
    // The switch back is asked for without waiting: it lands on a later
    // frame.
    rig.feed(30);
    wait_until("the switch back", || {
        rig.launcher.encoding.switched().len() == 2
    });
    let back = rig.launcher.encoding.switched()[1];
    assert_eq!(back.mode, fake_rate(ProgramRate::Recording));
    assert!(!back.keyframe);

    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert!(recording.recorded() > Duration::ZERO);
    let total = fed + leaving + 30;

    assert_eq!(rig.launcher.launches(), [ProgramRate::Recording]);
    assert_eq!(rig.launcher.capture.opens.load(Ordering::SeqCst), 1);
    assert_eq!(rig.launcher.encoding.opens.load(Ordering::SeqCst), 1);
    assert_eq!(report.state, RecordingState::Stopped);
    assert_eq!(report.joined_after, 0);
    assert_eq!(report.sent, u64::try_from(total).unwrap());
    // The recording runs through both switches without a gap.
    contiguous(&rig.muxing.file(0), 0, usize::try_from(total).unwrap());
    let pipeline = report
        .pipeline
        .expect("the pipeline stopped with the recording");
    assert!(pipeline.healthy(), "{pipeline:?}");
    assert_eq!(
        pipeline.encode.packets_forwarded,
        u64::try_from(total).unwrap()
    );
}

#[test]
fn a_stream_cannot_join_a_recording_at_constant_quality() {
    // A launcher whose encoder cannot switch: the stream is refused at
    // once and the recording goes on.
    let mut launcher = FakeLauncher::new(VideoCodec::H264);
    launcher.switches = false;
    let rig = Rig::over(LaneTransport::default(), launcher, Arc::default());
    rig.record();
    rig.feed(10);
    let resolved = vec![target(HEALTHY)];
    let refused = rig
        .outputs
        .start_stream(Some(4_500), |layout| rig.service.start(resolved, layout));
    assert!(
        matches!(&refused, Err(OutputError::RateSwitch(reason)) if reason == RATE_CANNOT_SWITCH),
        "{refused:?}"
    );
    assert!(!rig.outputs.is_streaming());
    assert!(rig.outputs.is_recording());

    // An encoder that refuses the switch: the stream is refused with the
    // encoder's reason for the user, and the recording goes on.
    let rig = Rig::new(LaneTransport::default());
    rig.launcher
        .encoding
        .refuse_switch
        .store(true, Ordering::SeqCst);
    rig.record();
    rig.feed(10);
    let resolved = vec![target(HEALTHY)];
    let (refused, joining) = rig.while_feeding(|| {
        rig.outputs
            .start_stream(Some(4_500), |layout| rig.service.start(resolved, layout))
    });
    assert!(
        matches!(&refused, Err(OutputError::RateSwitch(reason)) if reason == RATE_NOT_SWITCHED),
        "{refused:?}"
    );
    assert!(!rig.outputs.is_streaming());
    rig.feed(10);
    let total = 20 + joining;
    wait_until("every frame recorded", || {
        rig.muxing.len(0) == usize::try_from(total).unwrap()
    });
    let report = rig.outputs.stop_recording().expect("the recording stops");
    contiguous(&rig.muxing.file(0), 0, usize::try_from(total).unwrap());
    assert!(report.pipeline.expect("stopped with it").healthy());
}

#[test]
fn a_recording_left_by_its_stream_goes_back_to_constant_quality() {
    // The stream starts the pipeline at its bitrate and the recording
    // joins it as it is; when the stream leaves, the recording switches
    // back to constant quality.
    let rig = Rig::new(LaneTransport::default());
    rig.go_live(&[HEALTHY], Some(4_500));
    rig.wait_live(&[HEALTHY]);
    rig.feed_paced(20, HEALTHY);
    rig.record();
    rig.feed_paced(20, HEALTHY);
    assert_eq!(rig.launcher.encoding.switched(), Vec::<Switched>::new());
    rig.outputs.stop_stream().expect("the stream stops");
    rig.feed(10);
    wait_until("the switch back", || {
        rig.launcher.encoding.switched().len() == 1
    });
    let back = rig.launcher.encoding.switched()[0];
    assert_eq!(back.mode, fake_rate(ProgramRate::Recording));
    assert_eq!(back.frame, 40, "the next frame after the stream left");
    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Stopped);
}

#[test]
fn a_recording_that_joins_a_stream_starts_at_a_keyframe_from_zero() {
    let rig = Rig::new(LaneTransport::default());
    let video = rig.go_live(&[HEALTHY], Some(4_500));
    assert_eq!(video.bitrate_kbps, Some(4_500));
    let layout = video.stream_layout();
    assert!(layout.audio.is_empty(), "video only");
    assert_eq!(&layout.video.decoder_config[..], super::fakes::AVCC);
    rig.wait_live(&[HEALTHY]);
    // Not a multiple of the GOP: the next scheduled keyframe is 8 frames
    // away, so the recording's must be the one it asked for.
    rig.feed_paced(22, HEALTHY);
    wait_until("22 streamed packets", || {
        rig.transport.received(HEALTHY).len() == 22
    });

    rig.record();
    rig.feed_paced(40, HEALTHY);
    wait_until("40 recorded packets", || rig.muxing.len(0) == 40);
    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert!(report.pipeline.is_none(), "the stream keeps the pipeline");
    assert_eq!(report.state, RecordingState::Stopped);
    assert_eq!(report.joined_after, 0);
    // Frame 22 became a keyframe on request, and the file starts at 0.
    contiguous(&rig.muxing.file(0), 0, 40);
    let streamed = rig.transport.received(HEALTHY);
    assert_eq!(streamed[22], (22, true), "the requested keyframe");

    rig.feed(10);
    wait_until("72 streamed packets", || {
        rig.transport.received(HEALTHY).len() == 72
    });
    rig.outputs.stop_stream().expect("the stream stops");
    assert_eq!(
        rig.launcher.launches(),
        [ProgramRate::Stream {
            max_kbps: Some(4_500)
        }]
    );
    assert_eq!(rig.launcher.capture.opens.load(Ordering::SeqCst), 1);
    assert_eq!(rig.launcher.encoding.opens.load(Ordering::SeqCst), 1);
    assert!(!rig.outputs.is_streaming());
}

#[test]
fn a_stalled_destination_never_costs_the_recording_a_frame() {
    let rig = Rig::new(LaneTransport {
        stalled: HashSet::from([STALLED]),
        refusing: HashSet::from([REFUSING]),
        ..LaneTransport::default()
    });
    rig.go_live(&[HEALTHY, STALLED, REFUSING], None);
    rig.record();
    rig.wait_live(&[HEALTHY, STALLED]);

    // Ten seconds of video, a second at a time. The stalled
    // destination's first send never returns meanwhile.
    let started = Instant::now();
    rig.feed_paced(300, HEALTHY);
    wait_until("300 recorded packets", || rig.muxing.len(0) == 300);
    let fed_in = started.elapsed();
    wait_until("300 healthy packets", || {
        rig.transport.received(HEALTHY).len() == 300
    });
    let stalled = rig
        .service
        .statuses()
        .into_iter()
        .find(|status| status.destination.get() == STALLED)
        .expect("a status");
    println!(
        "300 frames recorded in {fed_in:?} while one destination stalled: {:?}",
        stalled.counters
    );
    assert!(stalled.counters.dropped_gop > 0, "{:?}", stalled.counters);
    assert!(stalled.counters.congestion_events > 0);
    // The fake encoder, like NVENC without B-frames, marks no frame
    // disposable: congestion drops whole groups of pictures.
    assert_eq!(stalled.counters.dropped_disposable, 0);
    assert_eq!(rig.transport.received(STALLED).len(), 0);
    wait_until("the refusing destination to fail", || {
        matches!(
            rig.status(REFUSING),
            LinkStatus::Failed {
                reason: StreamFailure::ConnectionRefused
            }
        )
    });

    // Released, it sends what its lane kept, then resumes at a keyframe.
    rig.transport.release();
    rig.feed_paced(60, HEALTHY);
    wait_until("360 recorded packets", || rig.muxing.len(0) == 360);
    // Every frame reaches the healthy destination before the stream
    // stops: a stop drains for a bounded time, which a loaded machine can
    // use up, and what is checked here is the lanes, not the drain.
    wait_until("360 healthy packets", || {
        rig.transport.received(HEALTHY).len() == 360
    });
    wait_until("the stalled destination to resume", || {
        rig.transport
            .received(STALLED)
            .iter()
            .any(|&(dts, keyframe)| keyframe && dts >= 300)
    });
    let recording = rig.outputs.stop_recording().expect("the recording stops");
    let stopping = Instant::now();
    let report = rig.outputs.stop_stream().expect("the stream stops");
    let stop_took = stopping.elapsed();
    println!("the stream stopped in {stop_took:?}");

    // The recording: every frame, from 0, none skipped.
    assert_eq!(recording.state, RecordingState::Stopped);
    assert_eq!(recording.sent, 360);
    contiguous(&rig.muxing.file(0), 0, 360);
    // The healthy destination: every frame too.
    let healthy = rig.transport.received(HEALTHY);
    assert_eq!(healthy.len(), 360);
    assert!(healthy
        .iter()
        .enumerate()
        .all(|(index, &(dts, _))| dts == i64::try_from(index).unwrap()));
    let status = |id: u64| {
        report
            .destinations
            .iter()
            .find(|status| status.destination.get() == id)
            .copied()
            .expect("a status")
    };
    assert_eq!(status(HEALTHY).status, LinkStatus::Stopped);
    assert_eq!(status(HEALTHY).counters.dropped_frames(), 0);
    assert_eq!(status(HEALTHY).counters.video_frames_sent, 360);
    // The stalled one recovered and ended cleanly.
    assert_eq!(status(STALLED).status, LinkStatus::Stopped);
    let resumed = rig.transport.received(STALLED);
    let first_after = resumed
        .iter()
        .position(|&(dts, _)| dts >= 300)
        .expect("frames after the release");
    assert!(resumed[first_after].1, "it resumed on a keyframe");
    assert_eq!(rig.transport.connects(STALLED), 1, "no reconnect");
    assert_eq!(
        status(REFUSING).status,
        LinkStatus::Failed {
            reason: StreamFailure::ConnectionRefused
        }
    );
    assert!(stop_took < Duration::from_secs(2), "{stop_took:?}");
    assert_eq!(rig.launcher.capture.opens.load(Ordering::SeqCst), 1);
    assert_eq!(rig.launcher.encoding.opens.load(Ordering::SeqCst), 1);
    let _ = GOP;
}

#[test]
fn ending_a_stream_still_stalled_takes_at_most_the_drain_time() {
    let rig = Rig::new(LaneTransport {
        stalled: HashSet::from([STALLED]),
        ..LaneTransport::default()
    });
    rig.go_live(&[HEALTHY, STALLED], None);
    rig.record();
    rig.wait_live(&[HEALTHY, STALLED]);
    rig.feed_paced(90, HEALTHY);
    wait_until("90 recorded packets", || rig.muxing.len(0) == 90);
    wait_until("90 healthy packets", || {
        rig.transport.received(HEALTHY).len() == 90
    });

    let stopping = Instant::now();
    let report = rig.outputs.stop_stream().expect("the stream stops");
    let stop_took = stopping.elapsed();
    println!("stopped with one destination stalled in {stop_took:?}");
    // Two seconds to drain (StreamingConfig::DEFAULT), then the stalled
    // send is interrupted.
    assert!(stop_took >= Duration::from_secs(2), "{stop_took:?}");
    assert!(stop_took < Duration::from_millis(2_500), "{stop_took:?}");
    assert_eq!(report.destinations[0].status, LinkStatus::Stopped);
    assert_eq!(report.destinations[0].counters.video_frames_sent, 90);

    // The recording did not notice.
    rig.feed(30);
    let recording = rig.outputs.stop_recording().expect("the recording stops");
    assert_eq!(recording.state, RecordingState::Stopped);
    contiguous(&rig.muxing.file(0), 0, 120);
}

#[test]
fn a_second_recording_or_stream_is_refused_and_a_failed_start_stops_the_pipeline() {
    let rig = Rig::new(LaneTransport::default());
    rig.record();
    assert!(matches!(
        rig.outputs.start_recording(RecordingTarget {
            container: Container::FMp4,
            sync_policy: SyncPolicy::Never,
            output: RecordingOutput {
                sink: Box::new(Vec::<u8>::new()),
                journal: None,
            },
        }),
        Err(OutputError::AlreadyRecording)
    ));
    rig.outputs.stop_recording().expect("the recording stops");
    assert!(matches!(
        rig.outputs.stop_recording(),
        Err(OutputError::NotRecording)
    ));
    assert!(matches!(
        rig.outputs.stop_stream(),
        Err(OutputError::NotStreaming)
    ));

    // A stream that cannot start leaves no pipeline behind.
    let failed = rig.outputs.start_stream(None, |_| {
        Err(StreamingError::DuplicateDestination(
            DestinationId::from_raw(1),
        ))
    });
    assert!(
        matches!(failed, Err(OutputError::Streaming(_))),
        "{failed:?}"
    );
    assert_eq!(rig.launcher.launches().len(), 2);
    // The capture of the failed start was closed: feeding sends nothing.
    assert_eq!(rig.launcher.capture.feed(1), 0);

    // A container that does not take the codec is refused before the
    // file is opened, and the pipeline started for it stops again.
    let refused = rig.outputs.start_recording(RecordingTarget {
        container: Container::WebM,
        sync_policy: SyncPolicy::Never,
        output: RecordingOutput {
            sink: Box::new(Vec::<u8>::new()),
            journal: None,
        },
    });
    assert!(
        matches!(
            refused,
            Err(OutputError::Recording(RecordingError::InvalidPlan(_)))
        ),
        "{refused:?}"
    );
    assert_eq!(rig.muxing.opened(), 1);
    assert_eq!(rig.launcher.capture.feed(1), 0);
}

#[test]
fn nothing_starts_when_the_launcher_has_nothing_to_capture() {
    let launcher = Arc::new(FakeLauncher::unavailable("No display."));
    let outputs = ProgramOutputs::new(
        Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
        Arc::new(KeepingMuxing::default()),
    );
    let refused = outputs.start_stream(None, |_| unreachable!("no layout without a pipeline"));
    assert!(
        matches!(&refused, Err(OutputError::Unavailable(reason)) if reason == "No display."),
        "{refused:?}"
    );
    assert_eq!(launcher.launches(), Vec::<ProgramRate>::new());
}

#[test]
fn a_recording_joining_late_skips_to_the_next_keyframe_and_rebases() {
    let origin = Timestamp::new(300, 30);
    let packet = EncodedPacket {
        video_codec: Some(VideoCodec::H264),
        framing: crate::ports::encoding::PacketFraming::LengthPrefixed4,
        data: Bytes::from_static(b"x"),
        pts: Timestamp::new(302, 30),
        dts: Timestamp::new(301, 30),
        is_keyframe: false,
    };
    let rebased = rebased(&packet, origin);
    assert_eq!(rebased.pts, Timestamp::new(2, 30));
    assert_eq!(rebased.dts, Timestamp::new(1, 30));
    // Another time base: the origin is rescaled to the packet's.
    let rebased = super::rebased(&packet, Timestamp::new(10_000_000_000, 1_000_000_000));
    assert_eq!(rebased.dts, Timestamp::new(1, 30));

    let (sender, packets) = bounded(4);
    let mut branch = RecordBranch {
        sender,
        audio: Vec::new(),
        origin: None,
        counters: Arc::default(),
        stall_limit: RECORDING_STALL_LIMIT,
    };
    assert!(branch.take(&packet).is_none(), "not a keyframe");
    let key = EncodedPacket {
        is_keyframe: true,
        pts: Timestamp::new(303, 30),
        dts: Timestamp::new(303, 30),
        ..packet.clone()
    };
    let first = branch.take(&key).expect("a keyframe starts the branch");
    assert_eq!(first.dts, Timestamp::new(0, 30));
    let next = EncodedPacket {
        pts: Timestamp::new(304, 30),
        dts: Timestamp::new(304, 30),
        ..packet
    };
    assert_eq!(
        branch.take(&next).expect("then every packet").dts,
        Timestamp::new(1, 30)
    );
    assert_eq!(branch.counters.skipped.load(Ordering::Relaxed), 1);
    drop(packets);
}

/// Wait until the pipeline has ended on its own.
fn wait_pipeline_ended(rig: &Rig) {
    wait_until("the pipeline to end on its own", || {
        lock(&rig.outputs.outputs)
            .pipeline
            .as_ref()
            .is_some_and(|pipeline| !pipeline.is_running())
    });
}

#[test]
fn a_recording_cut_short_by_the_encoder_fails_while_a_stream_runs() {
    let rig = Rig::new(LaneTransport::default());
    *rig.launcher.encoding.fail_after.lock().unwrap() = Some(40);
    rig.go_live(&[HEALTHY], None);
    rig.record();
    rig.wait_live(&[HEALTHY]);
    rig.feed(30);
    wait_until("30 recorded packets", || rig.muxing.len(0) == 30);
    // The encoder fails at frame 40: the pipeline ends under both outputs,
    // and the capture's queue closes once the canvas has stopped.
    let _ = rig.launcher.capture.feed(30);
    wait_pipeline_ended(&rig);

    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Failed, "{report:?}");
    assert_eq!(report.sent, 40);
    let pipeline = report.pipeline.expect("the ended pipeline's report");
    assert!(matches!(
        pipeline.encode.exit,
        EncodeLoopExit::Failed(EncoderError::DeviceLost)
    ));
    assert!(rig.outputs.is_streaming(), "the stream is still attached");
    rig.outputs.stop_stream().expect("the stream stops");
}

#[test]
fn a_recording_whose_pipeline_ended_and_was_replaced_still_fails() {
    let rig = Rig::new(LaneTransport::default());
    *rig.launcher.encoding.fail_after.lock().unwrap() = Some(20);
    rig.record();
    let _ = rig.launcher.capture.feed(30);
    wait_pipeline_ended(&rig);

    // Going live replaces the ended pipeline with a new one.
    *rig.launcher.encoding.fail_after.lock().unwrap() = None;
    rig.go_live(&[HEALTHY], None);
    assert_eq!(rig.launcher.launches().len(), 2);

    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Failed, "{report:?}");
    assert_eq!(report.sent, 20);
    assert!(report.pipeline.is_some(), "the ended pipeline's report");
    rig.outputs.stop_stream().expect("the stream stops");
}

#[test]
fn a_recording_on_the_pipeline_holds_its_audio_tracks_cut_to_its_video() {
    let rig = Rig::with_audio(LaneTransport::default(), 2, 2, Some(0));
    rig.record();
    assert_eq!(rig.engine.taps(), 2, "one tap per track");
    rig.feed_av(60, None);
    wait_until("60 recorded packets", || rig.muxing.len(0) == 60);
    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Stopped);
    let pipeline = report.pipeline.expect("the pipeline stopped with it");
    assert!(pipeline.healthy(), "{pipeline:?}");

    // The file: the video and two audio tracks, each cut to the video's
    // two seconds, 96,000 samples from zero.
    let tracks = rig.muxing.tracks(0);
    assert_eq!(tracks.len(), 3);
    assert!(matches!(tracks[1], TrackConfig::Audio(_)));
    let audio = pipeline.audio.expect("the audio report");
    assert_eq!(audio.gate.origin, Some(0));
    assert_eq!(audio.gate.end, Some(60 * SAMPLES_PER_FRAME));
    for track in &audio.tracks {
        assert!(track.gate.reached_end, "{track:?}");
        assert_eq!(
            track.gate.samples_forwarded,
            u64::try_from(60 * SAMPLES_PER_FRAME).unwrap()
        );
    }
    let written = rig.muxing.audio(0);
    for track in [1, 2] {
        let packets: Vec<AudioSeen> = written
            .iter()
            .copied()
            .filter(|packet| packet.track == track)
            .collect();
        seamless(&packets, 0, 60 * SAMPLES_PER_FRAME);
    }
    assert_eq!(report.audio_sent, u64::try_from(written.len()).unwrap());
    // One encoder per track, opened once.
    assert_eq!(audio.tracks.len(), 2);
}

#[test]
fn the_stream_carries_its_track_from_its_first_keyframe() {
    let rig = Rig::with_audio(LaneTransport::default(), 2, 2, Some(1));
    let service = &rig.service;
    let audio_tracks = std::cell::Cell::new(None);
    rig.outputs
        .start_stream(None, |layout| {
            audio_tracks.set(Some(layout.audio.len()));
            service.start(vec![target(HEALTHY)], layout)
        })
        .expect("the stream starts");
    assert_eq!(audio_tracks.get(), Some(1), "the layout declares one track");
    rig.wait_live(&[HEALTHY]);
    rig.feed_av(60, Some(HEALTHY));
    // Without a recording the pipeline stops first: the stream gets the
    // tail of the video and of the audio.
    rig.outputs.stop_stream().expect("the stream stops");
    let audio = rig.transport.received_audio(HEALTHY);
    // A packet that reached the lane before the first keyframe is
    // dropped there, as a stream must start on one: the stream's audio
    // starts within its first frame and runs to the video's end.
    let first = audio.first().expect("audio was streamed").pts;
    assert!((0..SAMPLES_PER_FRAME).contains(&first), "{first}");
    seamless(&audio, first, 60 * SAMPLES_PER_FRAME);
    assert_eq!(rig.transport.received(HEALTHY).len(), 60);
}

#[test]
fn a_recording_joining_a_stream_starts_its_audio_with_its_first_keyframe() {
    let rig = Rig::with_audio(LaneTransport::default(), 1, 1, Some(0));
    rig.go_live(&[HEALTHY], None);
    rig.wait_live(&[HEALTHY]);
    rig.feed_av(22, Some(HEALTHY));
    rig.record();
    rig.feed_av(40, Some(HEALTHY));
    wait_until("the recording's first packets", || rig.muxing.len(0) > 0);
    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Stopped);
    let video = rig.muxing.file(0);
    assert_eq!(video.first(), Some(&(0, true)), "rebased to its keyframe");
    let audio = rig.muxing.audio(0);
    assert!(!audio.is_empty(), "the audio track is written");
    // On the same timeline as its video: from zero, within one block,
    // then without a gap.
    let first = audio[0].pts;
    assert!((0..AUDIO_BLOCK).contains(&first), "{first}");
    for pair in audio.windows(2) {
        assert_eq!(pair[1].pts, pair[0].pts + pair[0].samples, "{pair:?}");
    }
    assert_eq!(report.audio_sent, u64::try_from(audio.len()).unwrap());
    rig.outputs.stop_stream().expect("the stream stops");
}

/// A rig whose pipelines run on a manual clock, for pauses placed on the
/// frames' grid.
fn paused_rig() -> (Rig, Arc<openrecord_media_core::ManualMediaClock>) {
    let clock = Arc::new(openrecord_media_core::ManualMediaClock::new());
    let mut launcher = FakeLauncher::new(VideoCodec::H264);
    launcher.clock = Some(Arc::clone(&clock));
    (
        Rig::over(LaneTransport::default(), launcher, Arc::default()),
        clock,
    )
}

#[test]
fn a_recording_alone_pauses_and_resumes_without_a_gap() {
    let (rig, clock) = paused_rig();
    let at = |frame: i64| openrecord_media_core::FrameRate::FPS_30.pts(frame);
    let recording = rig.record();
    rig.feed(30);
    wait_until("30 recorded packets", || rig.muxing.len(0) == 30);

    clock.set(at(30)).unwrap();
    rig.outputs.pause_recording().expect("it pauses");
    assert!(rig.outputs.is_paused());
    assert!(
        recording.is_paused(),
        "the clock says so too, without the lock"
    );
    assert!(matches!(
        rig.outputs.pause_recording(),
        Err(OutputError::Pause(
            crate::services::pause::PauseError::Paused
        ))
    ));
    // Frames 30 to 44 come while paused: none reaches the encoder.
    rig.feed(15);
    clock.set(at(45)).unwrap();
    assert_eq!(
        recording.recorded(),
        Duration::from_secs(1),
        "frozen at the pause"
    );
    rig.outputs.resume_recording().expect("it resumes");
    assert!(!rig.outputs.is_paused());
    assert!(!recording.is_paused());
    rig.feed(30);
    wait_until("60 recorded packets", || rig.muxing.len(0) == 60);
    clock.set(at(75)).unwrap();
    assert_eq!(
        recording.recorded(),
        Duration::from_secs(2),
        "the pause left out"
    );

    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Stopped);
    // The file plays on without a gap: frame 45 follows frame 29.
    contiguous(&rig.muxing.file(0), 0, 60);
    assert_eq!(
        report.pauses,
        [crate::services::pause::PausedSpan {
            start: at(30),
            end: Some(at(45)),
        }]
    );
    let pipeline = report.pipeline.expect("it stopped the pipeline");
    assert_eq!(pipeline.encode.packets_forwarded, 60);
}

#[test]
fn a_recording_does_not_pause_while_live_nor_goes_live_paused() {
    let (rig, clock) = paused_rig();
    let at = |frame: i64| openrecord_media_core::FrameRate::FPS_30.pts(frame);
    rig.go_live(&[HEALTHY], Some(4_500));
    rig.wait_live(&[HEALTHY]);
    rig.record();
    rig.feed_paced(10, HEALTHY);
    clock.set(at(10)).unwrap();
    assert!(matches!(
        rig.outputs.pause_recording(),
        Err(OutputError::PauseWhileLive)
    ));

    rig.outputs.stop_stream().expect("the stream stops");
    rig.feed(5);
    clock.set(at(15)).unwrap();
    rig.outputs.pause_recording().expect("it pauses once alone");
    let resolved = vec![target(HEALTHY)];
    let refused = rig
        .outputs
        .start_stream(None, |layout| rig.service.start(resolved, layout));
    assert!(matches!(refused, Err(OutputError::Paused)), "{refused:?}");
    assert!(rig.outputs.is_recording() && rig.outputs.is_paused());
    // Frames 15 to 20 come while paused. Frame 21 is 0.7 s, a whole
    // number of nanoseconds: the pause rounds a press up to the next slot.
    rig.feed(6);
    clock.set(at(21)).unwrap();
    rig.outputs.resume_recording().expect("it resumes");
    assert!(matches!(
        rig.outputs.resume_recording(),
        Err(OutputError::Pause(
            crate::services::pause::PauseError::NotPaused
        ))
    ));
    rig.feed(10);
    wait_until("25 recorded packets", || rig.muxing.len(0) == 25);
    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.pauses.len(), 1);
    contiguous(&rig.muxing.file(0), 0, 25);
}

#[test]
fn a_pause_cuts_the_same_span_out_of_every_audio_track() {
    let engine = Arc::new(FakeEngine::default());
    let clock = Arc::new(openrecord_media_core::ManualMediaClock::new());
    let mut launcher = FakeLauncher::with_audio(FakeAudio {
        engine: Arc::clone(&engine),
        tracks: 2,
        recorded: 2,
        streamed: Some(0),
        routed: None,
        plan: None,
    });
    launcher.clock = Some(Arc::clone(&clock));
    let rig = Rig::over(LaneTransport::default(), launcher, engine);
    let at = |frame: i64| openrecord_media_core::FrameRate::FPS_30.pts(frame);
    rig.record();
    rig.feed_av(30, None);
    wait_until("30 recorded packets", || rig.muxing.len(0) == 30);
    clock.set(at(30)).unwrap();
    rig.outputs.pause_recording().expect("it pauses");
    rig.feed_av(15, None);
    clock.set(at(45)).unwrap();
    rig.outputs.resume_recording().expect("it resumes");
    rig.feed_av(30, None);
    wait_until("60 recorded packets", || rig.muxing.len(0) == 60);
    let report = rig.outputs.stop_recording().expect("the recording stops");
    let pipeline = report.pipeline.expect("the pipeline stopped with it");
    assert!(pipeline.healthy(), "{pipeline:?}");

    // Each track holds two seconds without a gap, as the video does: the
    // half second paused is cut out of every one, to the sample.
    contiguous(&rig.muxing.file(0), 0, 60);
    let audio = pipeline.audio.expect("the audio report");
    for track in &audio.tracks {
        assert_eq!(
            track.gate.samples_forwarded,
            u64::try_from(60 * SAMPLES_PER_FRAME).unwrap(),
            "{track:?}"
        );
    }
    let written = rig.muxing.audio(0);
    for track in [1, 2] {
        let packets: Vec<AudioSeen> = written
            .iter()
            .copied()
            .filter(|packet| packet.track == track)
            .collect();
        seamless(&packets, 0, 60 * SAMPLES_PER_FRAME);
    }
}
