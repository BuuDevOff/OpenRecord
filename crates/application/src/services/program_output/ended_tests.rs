//! Outputs that fail on their own (TASK.md 7.7): a recording whose file
//! cannot be written says so at once and stops into a failed report while
//! the stream on the same pipeline keeps every frame; a recording whose
//! pipeline ended says so too; and a stream whose destinations all fail
//! never stops the recording.

use std::collections::HashSet;
use std::io;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::recording::RecordingState;
use openrecord_domain::stream::Protocol;

use super::fakes::{streaming, wait_until, FakeLauncher, LaneTransport};
use super::*;
use crate::ports::destinations::Secret;
use crate::ports::encoding::VideoCodec;
use crate::ports::muxing::{Checkpoint, ContainerWriter, MuxError, MuxSink, MuxSummary};
use crate::ports::muxing::{MuxingPort, TrackIndex};
use crate::ports::streaming::{LinkStatus, StreamFailure, StreamStatusPort};
use crate::services::destinations::{PublishTarget, ResolvedTarget};
use crate::services::recording::RecordingOutput;
use crate::services::streaming::StreamingService;

const HEALTHY: u64 = 1;
const REFUSING: u64 = 3;

/// What one fake file received: the decode time of each video packet.
type Kept = Arc<Mutex<Vec<i64>>>;

/// A writer that keeps its video packets and fails on a full disk at
/// packet `fail_at`, as a recording whose disk filled up does.
#[derive(Debug)]
struct FillingWriter {
    kept: Kept,
    fail_at: Option<usize>,
}

impl ContainerWriter for FillingWriter {
    fn write_packet(&mut self, track: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        let mut kept = self.kept.lock().unwrap();
        if self.fail_at.is_some_and(|at| kept.len() >= at) {
            return Err(MuxError::Io(io::Error::new(
                io::ErrorKind::StorageFull,
                "no space left on the device",
            )));
        }
        if track == 0 {
            kept.push(packet.dts.ticks);
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<MuxSummary, MuxError> {
        Ok(MuxSummary {
            samples: self.kept.lock().unwrap().len() as u64,
            ..MuxSummary::default()
        })
    }

    fn checkpoint(&self) -> Checkpoint {
        Checkpoint::default()
    }

    fn sync(&mut self) -> Result<(), MuxError> {
        Ok(())
    }
}

/// Opens [`FillingWriter`]s: the first file fails at `fail_at`, later
/// ones never do.
#[derive(Debug, Default)]
struct FillingMuxing {
    fail_at: Option<usize>,
    files: Mutex<Vec<Kept>>,
}

impl FillingMuxing {
    fn file(&self, index: usize) -> Vec<i64> {
        self.files.lock().unwrap()[index].lock().unwrap().clone()
    }

    fn len(&self, index: usize) -> usize {
        self.files
            .lock()
            .unwrap()
            .get(index)
            .map_or(0, |file| file.lock().unwrap().len())
    }
}

impl MuxingPort for FillingMuxing {
    fn supported_containers(&self) -> Vec<Container> {
        vec![Container::FMp4]
    }

    fn open(
        &self,
        _container: Container,
        _tracks: Vec<TrackConfig>,
        _sink: MuxSink,
    ) -> Result<Box<dyn ContainerWriter>, MuxError> {
        let kept = Kept::default();
        let mut files = self.files.lock().unwrap();
        let fail_at = if files.is_empty() { self.fail_at } else { None };
        files.push(Arc::clone(&kept));
        Ok(Box::new(FillingWriter { kept, fail_at }))
    }
}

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
    muxing: Arc<FillingMuxing>,
    outputs: ProgramOutputs,
    transport: Arc<LaneTransport>,
    service: StreamingService,
}

impl Rig {
    /// Outputs whose first file fails at packet `fail_at`.
    fn new(transport: LaneTransport, fail_at: Option<usize>) -> Self {
        let launcher = Arc::new(FakeLauncher::new(VideoCodec::H264));
        let muxing = Arc::new(FillingMuxing {
            fail_at,
            ..FillingMuxing::default()
        });
        let outputs = ProgramOutputs::new(
            Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
            Arc::clone(&muxing) as Arc<dyn MuxingPort>,
        );
        let transport = Arc::new(transport);
        let service = streaming(Arc::clone(&transport));
        Self {
            launcher,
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

    fn go_live(&self, destinations: &[u64]) {
        let resolved = destinations.iter().map(|&id| target(id)).collect();
        let service = &self.service;
        self.outputs
            .start_stream(None, |layout| service.start(resolved, layout))
            .expect("the stream starts");
    }

    fn status(&self, destination: u64) -> LinkStatus {
        self.service
            .statuses()
            .into_iter()
            .find(|status| status.destination.get() == destination)
            .map(|status| status.status)
            .expect("the destination has a status")
    }

    /// Feed `frames` frames ten at a time, each ten once `healthy` has
    /// every frame fed so far, as a capture paces them.
    fn feed_paced(&self, frames: i64, healthy: u64) {
        let start = self.transport.received(healthy).len();
        let mut fed = 0;
        while fed < frames {
            let step = (frames - fed).min(10);
            assert_eq!(self.launcher.capture.feed(step), step);
            fed += step;
            let want = start + usize::try_from(fed).unwrap();
            wait_until("the healthy lane to keep up", || {
                self.transport.received(healthy).len() >= want
            });
        }
    }
}

/// `count` decode times from `first`, one after the other.
fn from(first: i64, count: usize) -> Vec<i64> {
    (first..).take(count).collect()
}

#[test]
fn a_recording_whose_disk_fills_up_ends_on_its_own_while_the_stream_goes_on() {
    let rig = Rig::new(LaneTransport::default(), Some(20));
    rig.go_live(&[HEALTHY]);
    let recording = rig.record();
    wait_until("the destination to go live", || {
        matches!(rig.status(HEALTHY), LinkStatus::Live { .. })
    });
    assert_eq!(recording.ended(), None, "a running recording");

    // The file takes 20 packets, then the disk is full: the muxer stops
    // and the fan-out lets the recording go at the next packet.
    rig.feed_paced(40, HEALTHY);
    wait_until("the recording to end on its own", || {
        recording.ended().is_some()
    });
    assert_eq!(recording.ended(), Some(RecordingEnd::Write));
    assert_eq!(
        RecordingEnd::Write.sentence(),
        "The recording stopped because its file could not be written; what was recorded was kept."
    );
    assert_eq!(rig.muxing.file(0), from(0, 20), "what was written is kept");

    // The stream never noticed: every frame, before and after.
    rig.feed_paced(30, HEALTHY);
    assert_eq!(rig.transport.received(HEALTHY).len(), 70);

    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Failed, "{report:?}");
    assert!(
        matches!(&report.mux.exit, MuxLoopExit::Failed(MuxError::Io(error)) if error.kind() == io::ErrorKind::StorageFull),
        "{:?}",
        report.mux.exit
    );
    assert_eq!(report.mux.packets_written, 20);
    assert!(report.pipeline.is_none(), "the pipeline goes on");
    assert!(rig.outputs.is_streaming(), "the stream goes on");
    assert!(!rig.outputs.is_recording());

    rig.feed_paced(30, HEALTHY);
    let streamed: Vec<i64> = rig
        .transport
        .received(HEALTHY)
        .iter()
        .map(|&(dts, _)| dts)
        .collect();
    let first = streamed[0];
    assert_eq!(streamed, from(first, 100), "no frame lost on the stream");

    // A new recording joins the same pipeline and writes again.
    let again = rig.record();
    rig.feed_paced(30, HEALTHY);
    wait_until("the new file to fill", || rig.muxing.len(1) == 30);
    assert_eq!(again.ended(), None);
    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Stopped, "{report:?}");
    let stream = rig.outputs.stop_stream().expect("the stream stops");
    assert_eq!(stream.destinations[0].status, LinkStatus::Stopped);
    assert_eq!(stream.destinations[0].counters.dropped_frames(), 0);
    assert_eq!(rig.launcher.capture.opens.load(Ordering::SeqCst), 1);
    assert_eq!(rig.launcher.encoding.opens.load(Ordering::SeqCst), 1);
}

#[test]
fn a_recording_alone_whose_disk_fills_up_ends_and_the_next_one_starts() {
    let rig = Rig::new(LaneTransport::default(), Some(10));
    let recording = rig.record();
    assert_eq!(rig.launcher.capture.feed(30), 30);
    wait_until("the recording to end on its own", || {
        recording.ended().is_some()
    });
    assert_eq!(recording.ended(), Some(RecordingEnd::Write));

    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Failed, "{report:?}");
    assert_eq!(report.mux.packets_written, 10);
    assert_eq!(rig.muxing.file(0), from(0, 10));
    // The pipeline, idle now, stopped with it and drained.
    let pipeline = report.pipeline.expect("the pipeline stopped with it");
    assert!(pipeline.healthy(), "{pipeline:?}");

    // The next recording opens a pipeline of its own and a new file.
    let next = rig.record();
    assert_eq!(rig.launcher.capture.feed(15), 15);
    wait_until("the next file to fill", || rig.muxing.len(1) == 15);
    assert_eq!(next.ended(), None);
    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Stopped, "{report:?}");
    assert_eq!(rig.launcher.launches().len(), 2);
}

#[test]
fn a_recording_whose_pipeline_ended_says_so_before_its_stop() {
    let rig = Rig::new(LaneTransport::default(), None);
    *rig.launcher.encoding.fail_after.lock().unwrap() = Some(20);
    let recording = rig.record();
    let _ = rig.launcher.capture.feed(30);
    wait_until("the recording to end on its own", || {
        recording.ended().is_some()
    });
    assert_eq!(recording.ended(), Some(RecordingEnd::Pipeline));
    assert_eq!(
        RecordingEnd::Pipeline.sentence(),
        "The recording stopped because the capture or the encoder failed; what was recorded was kept."
    );
    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Failed, "{report:?}");
    assert_eq!(report.sent, 20);
}

#[test]
fn a_stream_whose_destinations_all_fail_never_stops_the_recording() {
    let rig = Rig::new(
        LaneTransport {
            refusing: HashSet::from([REFUSING]),
            ..LaneTransport::default()
        },
        None,
    );
    rig.go_live(&[REFUSING]);
    let recording = rig.record();
    assert_eq!(rig.launcher.capture.feed(30), 30);
    wait_until("30 recorded packets", || rig.muxing.len(0) == 30);
    wait_until("the destination to fail", || {
        matches!(
            rig.status(REFUSING),
            LinkStatus::Failed {
                reason: StreamFailure::ConnectionRefused
            }
        )
    });
    assert_eq!(recording.ended(), None, "the recording runs on");
    assert!(rig.outputs.is_recording() && rig.outputs.is_streaming());

    assert_eq!(rig.launcher.capture.feed(30), 30);
    wait_until("60 recorded packets", || rig.muxing.len(0) == 60);
    let stream = rig.outputs.stop_stream().expect("the stream stops");
    assert_eq!(
        stream.destinations[0].status,
        LinkStatus::Failed {
            reason: StreamFailure::ConnectionRefused
        }
    );
    assert_eq!(recording.ended(), None, "the recording outlives the stream");

    assert_eq!(rig.launcher.capture.feed(30), 30);
    wait_until("90 recorded packets", || rig.muxing.len(0) == 90);
    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Stopped, "{report:?}");
    assert_eq!(report.sent, 90);
    assert_eq!(rig.muxing.file(0), from(0, 90), "every frame, none skipped");
    assert_eq!(rig.launcher.capture.opens.load(Ordering::SeqCst), 1);
}
