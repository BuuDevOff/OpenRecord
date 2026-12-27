//! The Stats panel's feed from the program outputs (ADR-0240, ADR-0267):
//! the report of each stopped pipeline reaches the hook exactly once,
//! whichever output stops it and in whichever order, and the running
//! pipeline's counters are read without starting or waiting for one.

use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::Arc;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;

use super::fakes::{streaming, wait_until, FakeLauncher, KeepingMuxing, LaneTransport};
use super::*;
use crate::ports::destinations::Secret;
use crate::ports::encoding::VideoCodec;
use crate::services::destinations::{PublishTarget, ResolvedTarget};
use crate::services::recording::RecordingOutput;
use crate::services::streaming::StreamingService;

const HEALTHY: u64 = 1;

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

/// Outputs over fakes, with a hook that counts the reports it is given
/// and the frames each pipeline encoded.
struct Rig {
    launcher: Arc<FakeLauncher>,
    outputs: ProgramOutputs,
    service: Arc<StreamingService>,
    reports: Arc<AtomicUsize>,
    encoded: Arc<AtomicU64>,
}

impl Rig {
    fn new() -> Self {
        let launcher = Arc::new(FakeLauncher::new(VideoCodec::H264));
        let outputs = ProgramOutputs::new(
            Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
            Arc::new(KeepingMuxing::default()) as Arc<dyn MuxingPort>,
        );
        let reports = Arc::new(AtomicUsize::new(0));
        let encoded = Arc::new(AtomicU64::new(0));
        let (count, frames) = (Arc::clone(&reports), Arc::clone(&encoded));
        assert!(
            outputs.on_pipeline_stopped(Arc::new(move |report: &PipelineReport| {
                count.fetch_add(1, Ordering::SeqCst);
                frames.fetch_add(report.encode.frames_encoded, Ordering::SeqCst);
            }))
        );
        let service = Arc::new(streaming(Arc::new(LaneTransport::default())));
        Self {
            launcher,
            outputs,
            service,
            reports,
            encoded,
        }
    }

    fn record(&self) {
        self.outputs
            .start_recording(RecordingTarget {
                container: Container::FMp4,
                sync_policy: SyncPolicy::Never,
                output: RecordingOutput {
                    sink: Box::new(Vec::<u8>::new()),
                    journal: None,
                },
            })
            .expect("the recording starts");
    }

    /// Go live while frames are fed one at a time, as a capture delivers
    /// them, so that the rate switch of a stream joining a recording
    /// meets a frame.
    fn go_live(&self) {
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !done.load(Ordering::SeqCst) {
                    let _ = self.launcher.capture.feed(1);
                    std::thread::sleep(Duration::from_millis(5));
                }
            });
            let service = &self.service;
            let started = self
                .outputs
                .start_stream(None, |layout| service.start(vec![target(HEALTHY)], layout));
            done.store(true, Ordering::SeqCst);
            started.expect("the stream starts");
        });
    }

    fn reports(&self) -> usize {
        self.reports.load(Ordering::SeqCst)
    }
}

#[test]
fn idle_outputs_read_no_counters_and_start_nothing() {
    let rig = Rig::new();
    assert!(rig.outputs.pipeline_counters().is_none());
    assert_eq!(rig.outputs.pipeline_now(), Some(PipelineNow::default()));
    assert!(rig.launcher.launches().is_empty(), "no pipeline started");
    assert_eq!(rig.reports(), 0);
    // A second hook is refused: the first keeps every report.
    assert!(!rig
        .outputs
        .on_pipeline_stopped(Arc::new(|_: &PipelineReport| {})));
}

#[test]
fn a_recording_alone_hands_its_pipeline_report_once() {
    let rig = Rig::new();
    rig.record();
    assert_eq!(rig.launcher.capture.feed(5), 5);
    wait_until("the canvas to take five frames", || {
        rig.outputs
            .pipeline_counters()
            .is_some_and(|(_, pacing)| pacing.frames_in >= 5)
    });
    let now = rig
        .outputs
        .pipeline_now()
        .expect("nothing holds the outputs");
    assert!(now.recording && !now.streaming && !now.paused);
    assert_eq!(now.video.expect("it encodes").backend.as_str(), "fake");
    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert!(report.pipeline.is_some(), "the recording carries it too");
    assert_eq!(rig.reports(), 1);
    assert_eq!(rig.encoded.load(Ordering::SeqCst), 5);
    assert!(rig.outputs.pipeline_counters().is_none(), "none runs");
}

/// The running pipeline's encode latency is read while it encodes, and
/// none once it stopped: its report holds it then (ADR-0263).
#[test]
fn the_running_encode_latency_is_read_until_the_stop_report_holds_it() {
    let rig = Rig::new();
    assert!(rig.outputs.pipeline_encode_latency().is_none(), "none runs");
    rig.record();
    assert_eq!(rig.launcher.capture.feed(5), 5);
    wait_until("five packets timed", || {
        rig.outputs
            .pipeline_encode_latency()
            .is_some_and(|latency| latency.count() >= 5)
    });
    let report = rig.outputs.stop_recording().expect("the recording stops");
    let pipeline = report.pipeline.expect("the recording carries its report");
    assert!(pipeline.encode.feed_to_packet.count() >= 5);
    assert!(rig.outputs.pipeline_encode_latency().is_none(), "stopped");
}

#[test]
fn a_stream_alone_hands_its_pipeline_report_once() {
    let rig = Rig::new();
    rig.go_live();
    assert!(rig.outputs.pipeline_counters().is_some());
    rig.outputs.stop_stream().expect("the stream stops");
    assert_eq!(rig.reports(), 1);
}

#[test]
fn a_shared_pipeline_is_reported_once_by_the_last_output_to_stop() {
    let rig = Rig::new();
    rig.record();
    rig.go_live();
    rig.outputs.stop_recording().expect("the recording stops");
    assert_eq!(rig.reports(), 0, "the stream keeps the pipeline");
    rig.outputs.stop_stream().expect("the stream stops");
    assert_eq!(rig.reports(), 1);

    rig.go_live();
    rig.record();
    rig.outputs.stop_stream().expect("the stream stops");
    assert_eq!(rig.reports(), 1, "the recording keeps the pipeline");
    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert!(report.pipeline.is_some());
    assert_eq!(rig.reports(), 2);
}

#[test]
fn a_pipeline_that_ended_on_its_own_is_reported_once_when_replaced() {
    let rig = Rig::new();
    *rig.launcher.encoding.fail_after.lock().unwrap() = Some(10);
    rig.record();
    let _ = rig.launcher.capture.feed(20);
    wait_until("the pipeline to end on its own", || {
        lock(&rig.outputs.outputs)
            .pipeline
            .as_ref()
            .is_some_and(|pipeline| !pipeline.is_running())
    });
    // An ended pipeline reads no running counters.
    assert!(rig.outputs.pipeline_counters().is_none());
    *rig.launcher.encoding.fail_after.lock().unwrap() = None;
    rig.go_live();
    assert_eq!(
        rig.reports(),
        1,
        "the ended pipeline, stopped to be replaced"
    );
    // The recording's report carries the ended pipeline's report, which
    // the hook already had.
    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert!(report.pipeline.is_some());
    assert_eq!(rig.reports(), 1);
    rig.outputs.stop_stream().expect("the stream stops");
    assert_eq!(rig.reports(), 2);
}

#[test]
fn a_failed_start_reports_the_pipeline_it_started_and_stopped() {
    let rig = Rig::new();
    let failed = rig.outputs.start_stream(None, |_| {
        Err(StreamingError::DuplicateDestination(
            DestinationId::from_raw(1),
        ))
    });
    assert!(
        matches!(failed, Err(OutputError::Streaming(_))),
        "{failed:?}"
    );
    assert_eq!(rig.reports(), 1);
    assert!(rig.outputs.pipeline_counters().is_none());
}
