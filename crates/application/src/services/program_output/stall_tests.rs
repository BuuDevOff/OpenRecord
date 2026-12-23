//! A recording whose muxer stalls (ADR-0246): while a stream is attached
//! the fan-out waits for its queue at most the stall limit, then cuts the
//! recording off with what it wrote and the stream keeps every frame; a
//! recording alone is never cut off, however long its disk takes.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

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
use crate::ports::streaming::{LinkStatus, StreamStatusPort};
use crate::services::destinations::{PublishTarget, ResolvedTarget};
use crate::services::recording::RecordingOutput;
use crate::services::streaming::StreamingService;

const HEALTHY: u64 = 1;

/// A short stall limit, so the tests run quickly; a cut-off never
/// depends on it being met in time, only on the writer staying blocked.
const STALL: Duration = Duration::from_millis(150);

/// Whether the blocked writer may go on.
#[derive(Debug, Default)]
struct Gate {
    open: Mutex<bool>,
    changed: Condvar,
    /// The writer is blocked at the gate.
    waiting: Mutex<bool>,
}

impl Gate {
    fn pass(&self) {
        let mut open = self.open.lock().unwrap();
        if !*open {
            *self.waiting.lock().unwrap() = true;
        }
        while !*open {
            open = self.changed.wait(open).unwrap();
        }
    }

    fn release(&self) {
        *self.open.lock().unwrap() = true;
        self.changed.notify_all();
    }

    fn is_waiting(&self) -> bool {
        *self.waiting.lock().unwrap()
    }
}

/// Opens the gate when dropped, so a failed test does not wait forever
/// for the writer's thread.
struct OpenAtEnd<'a>(&'a Gate);

impl Drop for OpenAtEnd<'_> {
    fn drop(&mut self) {
        self.0.release();
    }
}

/// What the fake file received: the decode time of each video packet.
type Kept = Arc<Mutex<Vec<i64>>>;

/// A writer that keeps its video packets and blocks at packet `block_at`
/// until the gate opens, as a disk that stops taking data does.
#[derive(Debug)]
struct StallingWriter {
    kept: Kept,
    block_at: usize,
    gate: Arc<Gate>,
}

impl ContainerWriter for StallingWriter {
    fn write_packet(&mut self, track: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        if self.kept.lock().unwrap().len() >= self.block_at {
            self.gate.pass();
        }
        if track == 0 {
            self.kept.lock().unwrap().push(packet.dts.ticks);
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

#[derive(Debug)]
struct StallingMuxing {
    block_at: usize,
    gate: Arc<Gate>,
    kept: Kept,
}

impl MuxingPort for StallingMuxing {
    fn supported_containers(&self) -> Vec<Container> {
        vec![Container::FMp4]
    }

    fn open(
        &self,
        _container: Container,
        _tracks: Vec<TrackConfig>,
        _sink: MuxSink,
    ) -> Result<Box<dyn ContainerWriter>, MuxError> {
        Ok(Box::new(StallingWriter {
            kept: Arc::clone(&self.kept),
            block_at: self.block_at,
            gate: Arc::clone(&self.gate),
        }))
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
    muxing: Arc<StallingMuxing>,
    outputs: ProgramOutputs,
    transport: Arc<LaneTransport>,
    service: StreamingService,
}

impl Rig {
    /// Outputs whose file blocks at packet `block_at`.
    fn new(block_at: usize) -> Self {
        let launcher = Arc::new(FakeLauncher::new(VideoCodec::H264));
        let muxing = Arc::new(StallingMuxing {
            block_at,
            gate: Arc::default(),
            kept: Kept::default(),
        });
        let outputs = ProgramOutputs::new(
            Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
            Arc::clone(&muxing) as Arc<dyn MuxingPort>,
        )
        .with_recording_stall(STALL);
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

    fn go_live(&self) {
        let service = &self.service;
        self.outputs
            .start_stream(None, |layout| service.start(vec![target(HEALTHY)], layout))
            .expect("the stream starts");
    }

    fn live(&self) -> bool {
        self.service
            .statuses()
            .into_iter()
            .any(|status| matches!(status.status, LinkStatus::Live { .. }))
    }

    /// Feed `frames` frames ten at a time, each ten once the destination
    /// has every frame fed so far.
    fn feed_paced(&self, frames: i64) {
        let start = self.transport.received(HEALTHY).len();
        let mut fed = 0;
        while fed < frames {
            let step = (frames - fed).min(10);
            assert_eq!(self.launcher.capture.feed(step), step);
            fed += step;
            let want = start + usize::try_from(fed).unwrap();
            wait_until("the destination to keep up", || {
                self.transport.received(HEALTHY).len() >= want
            });
        }
    }

    fn written(&self) -> Vec<i64> {
        self.muxing.kept.lock().unwrap().clone()
    }
}

/// `count` decode times from `first`, one after the other.
fn from(first: i64, count: usize) -> Vec<i64> {
    (first..).take(count).collect()
}

#[test]
fn a_recording_whose_disk_stalls_while_live_is_cut_off_and_the_stream_goes_on() {
    let rig = Rig::new(20);
    rig.go_live();
    let recording = rig.record();
    wait_until("the destination to go live", || rig.live());

    // The file takes 20 packets, then its disk stops taking data. The
    // fan-out fills the recording's queue, waits the stall limit for
    // room, then cuts the recording off; the capture is never dropped
    // from, so the destination gets every frame.
    rig.feed_paced(60);
    wait_until("the recording to be cut off", || {
        recording.ended().is_some()
    });
    assert_eq!(recording.ended(), Some(RecordingEnd::Stalled));
    assert_eq!(
        RecordingEnd::Stalled.sentence(),
        "The recording stopped because its disk stopped taking data, so the stream could go on; what was recorded was kept."
    );
    assert!(rig.muxing.gate.is_waiting(), "the writer is still blocked");
    rig.feed_paced(30);
    let streamed: Vec<i64> = rig
        .transport
        .received(HEALTHY)
        .iter()
        .map(|&(dts, _)| dts)
        .collect();
    let first = streamed[0];
    assert_eq!(streamed, from(first, 90), "no frame lost on the stream");

    // The disk comes back: the muxer writes what its queue held and
    // ends; the recording stops failed with every packet it got, in
    // order from the first.
    rig.muxing.gate.release();
    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Failed, "{report:?}");
    assert!(
        matches!(report.mux.exit, MuxLoopExit::Finished(_)),
        "{:?}",
        report.mux.exit
    );
    let written = rig.written();
    assert!(
        written.len() > 20,
        "the queued packets are kept: {written:?}"
    );
    assert!(
        written.len() < 90,
        "the cut-off ended the file: {written:?}"
    );
    assert_eq!(written, from(0, written.len()));
    assert_eq!(report.mux.packets_written, written.len() as u64);
    assert!(report.pipeline.is_none(), "the pipeline goes on");
    assert!(rig.outputs.is_streaming() && !rig.outputs.is_recording());

    rig.feed_paced(10);
    let stream = rig.outputs.stop_stream().expect("the stream stops");
    assert_eq!(stream.destinations[0].status, LinkStatus::Stopped);
    assert_eq!(stream.destinations[0].counters.dropped_frames(), 0);
    assert_eq!(rig.launcher.capture.opens.load(Ordering::SeqCst), 1);
}

/// A stop that waits for the file's disk holds up the recording alone:
/// the stream keeps its frames and ends while the disk is still stuck.
#[test]
fn the_stream_ends_while_a_stopped_recording_still_waits_for_its_disk() {
    let rig = Rig::new(5);
    rig.go_live();
    let _recording = rig.record();
    wait_until("the destination to go live", || rig.live());
    rig.feed_paced(10);
    wait_until("the writer to block", || rig.muxing.gate.is_waiting());

    let outputs = &rig.outputs;
    std::thread::scope(|scope| {
        let _open = OpenAtEnd(&rig.muxing.gate);
        let (stopped, recording) = std::sync::mpsc::channel();
        scope.spawn(move || {
            // Nobody receives it once the test has failed.
            let _ = stopped.send(outputs.stop_recording());
        });
        // Read without waiting, so a stop that holds the outputs fails
        // here instead of blocking the test.
        let detached = || {
            outputs
                .attached_now()
                .is_some_and(|now| !now.recording && now.streaming)
        };
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while !detached() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        let free = detached();
        if free {
            rig.feed_paced(20);
            let stream = outputs.stop_stream().expect("the stream stops");
            assert_eq!(stream.destinations[0].status, LinkStatus::Stopped);
        }
        let waiting = recording.try_recv().is_err();
        rig.muxing.gate.release();
        assert!(free, "the stop held the outputs while its disk was stuck");
        assert!(waiting, "the recording's stop still waited for its disk");
        let report = recording
            .recv()
            .unwrap()
            .expect("the recording stops once its disk is back");
        assert_eq!(report.mux.packets_written, rig.written().len() as u64);
    });
    assert_eq!(rig.transport.received(HEALTHY).len(), 30);
    assert!(!outputs.is_streaming() && !outputs.is_recording());
}

#[test]
fn a_recording_alone_waits_for_its_disk_however_long_it_takes() {
    let rig = Rig::new(5);
    let recording = rig.record();
    let capture = Arc::clone(&rig.launcher.capture);
    // More frames than every queue of the pipeline holds: the feeder
    // blocks until the disk comes back.
    let feeder = std::thread::spawn(move || capture.feed(60));
    wait_until("the writer to block", || rig.muxing.gate.is_waiting());
    // Several stall limits pass with nobody else waiting: the recording
    // is not cut off.
    std::thread::sleep(STALL * 4);
    assert_eq!(recording.ended(), None);
    assert!(!feeder.is_finished(), "the pipeline holds the capture back");

    rig.muxing.gate.release();
    assert_eq!(feeder.join().unwrap(), 60);
    wait_until("every frame to be written", || rig.written().len() == 60);
    assert_eq!(recording.ended(), None);
    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Stopped, "{report:?}");
    assert_eq!(rig.written(), from(0, 60), "every frame, in order");
}
