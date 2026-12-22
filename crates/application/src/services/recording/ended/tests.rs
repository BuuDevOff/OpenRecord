//! A recording on a pipeline of its own says why it ended on its own,
//! before its stop, and its stop still reports what the mux loop did.

use std::io;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use openrecord_domain::ids::RecordingSessionId;
use openrecord_media_core::{FrameRate, ManualMediaClock, VideoFrame};

use super::*;
use crate::ports::capture::{
    CaptureSourceId, VideoCaptureConfig, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use crate::ports::compositor::{CanvasFormat, CompositorError, FrameConverter};
use crate::ports::encoding::{
    BackendId, EncodedPacket, GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec,
    VideoEncoderConfig,
};
use crate::ports::muxing::{
    Checkpoint, Container, ContainerWriter, MuxError, MuxSink, MuxSummary, MuxingPort, TrackConfig,
    TrackIndex,
};
use crate::services::mux_loop::SyncPolicy;
use crate::services::program_output::fakes::{self, wait_until, FakeEncoding, ManualCapture};
use crate::services::recording::{RecordingOutput, RecordingPlan};

#[derive(Debug)]
struct PassThrough;

impl FrameConverter for PassThrough {
    fn canvas(&self) -> CanvasFormat {
        fakes::CANVAS
    }

    fn convert(&mut self, frame: &VideoFrame) -> Result<VideoFrame, CompositorError> {
        Ok(frame.clone())
    }
}

/// Packets written so far.
type Written = Arc<Mutex<usize>>;

/// A file whose disk is full once it holds `room` packets.
#[derive(Debug)]
struct FullDisk {
    written: Written,
    room: usize,
}

impl ContainerWriter for FullDisk {
    fn write_packet(
        &mut self,
        _track: TrackIndex,
        _packet: &EncodedPacket,
    ) -> Result<(), MuxError> {
        let mut written = self.written.lock().unwrap();
        if *written >= self.room {
            return Err(MuxError::Io(io::Error::new(
                io::ErrorKind::StorageFull,
                "no space left on the device",
            )));
        }
        *written += 1;
        Ok(())
    }

    fn finish(&mut self) -> Result<MuxSummary, MuxError> {
        Ok(MuxSummary::default())
    }

    fn checkpoint(&self) -> Checkpoint {
        Checkpoint::default()
    }

    fn sync(&mut self) -> Result<(), MuxError> {
        Ok(())
    }
}

/// Opens one [`FullDisk`] with room for `room` packets.
#[derive(Debug, Default)]
struct FullDiskMuxing {
    room: usize,
    written: Written,
}

impl MuxingPort for FullDiskMuxing {
    fn supported_containers(&self) -> Vec<Container> {
        vec![Container::FMp4]
    }

    fn open(
        &self,
        _container: Container,
        _tracks: Vec<TrackConfig>,
        _sink: MuxSink,
    ) -> Result<Box<dyn ContainerWriter>, MuxError> {
        Ok(Box::new(FullDisk {
            written: Arc::clone(&self.written),
            room: self.room,
        }))
    }
}

fn plan() -> RecordingPlan {
    RecordingPlan {
        id: RecordingSessionId::from_raw(9),
        title: "ended".into(),
        source: VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new("test:manual"),
            kind: VideoSourceKind::SyntheticTest,
            display_name: "manual".into(),
            native_resolution: Some((fakes::CANVAS.width, fakes::CANVAS.height)),
            max_frame_rate: None,
            supports_hdr: false,
            has_audio: false,
        },
        capture: VideoCaptureConfig::default(),
        encoder_backend: BackendId::new("fake"),
        encoder: VideoEncoderConfig {
            codec: VideoCodec::H264,
            input_pixel_format: fakes::CANVAS.pixel_format,
            width: fakes::CANVAS.width,
            height: fakes::CANVAS.height,
            frame_rate: FrameRate::FPS_30,
            color_space: fakes::CANVAS.color_space,
            rate_control: RateControlMode::ConstantQuantization { qp: 30 },
            gop: GopConfig::streaming_default(30),
            preset: QualityPreset::Balanced,
            latency: LatencyMode::ZeroLatency,
        },
        repeat_after: None,
        container: Container::FMp4,
        sync_policy: SyncPolicy::Never,
        packet_queue_capacity: 64,
        // Generous: the stops below drain at once, a loaded machine
        // only makes them slower.
        drain_timeout: Duration::from_secs(30),
    }
}

fn output() -> RecordingOutput {
    RecordingOutput {
        sink: Box::new(Vec::<u8>::new()),
        journal: None,
    }
}

fn start(capture: &ManualCapture, encoding: &FakeEncoding, muxing: &dyn MuxingPort) -> Recording {
    futures::executor::block_on(Recording::start(
        plan(),
        Arc::new(ManualMediaClock::new()),
        capture,
        encoding,
        Box::new(PassThrough),
        muxing,
        output(),
    ))
    .expect("the recording starts")
}

/// The first answer of [`Recording::ended`] that is not `None`, polled
/// until there is one.
fn first_end(recording: &Recording) -> RecordingEnd {
    let first = Mutex::new(None);
    wait_until("the recording to end on its own", || {
        let end = recording.ended();
        *first.lock().unwrap() = end;
        end.is_some()
    });
    first.into_inner().unwrap().expect("it ended")
}

#[test]
fn a_recording_whose_disk_fills_up_says_its_file_could_not_be_written() {
    let capture = ManualCapture::default();
    let encoding = FakeEncoding::default();
    let muxing = FullDiskMuxing {
        room: 10,
        ..FullDiskMuxing::default()
    };
    let recording = start(&capture, &encoding, &muxing);
    assert_eq!(capture.feed(5), 5);
    wait_until("five packets to be written", || {
        *muxing.written.lock().unwrap() == 5
    });
    assert_eq!(recording.ended(), None, "a running recording");

    // Past its room the muxer fails; the encoder and the canvas follow,
    // and the capture may close before every frame is taken.
    let _ = capture.feed(20);
    // The first answer is the one the recorder acts on.
    assert_eq!(first_end(&recording), RecordingEnd::Write);
    assert_eq!(recording.ended(), Some(RecordingEnd::Write));
    assert_eq!(
        RecordingEnd::Write.sentence(),
        "The recording stopped because its file could not be written; what was recorded was kept."
    );

    // The stop still reports the mux loop the first look joined.
    let report = recording.stop().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Failed, "{report:?}");
    assert!(
        matches!(&report.mux.exit, MuxLoopExit::Failed(MuxError::Io(error)) if error.kind() == io::ErrorKind::StorageFull),
        "{:?}",
        report.mux.exit
    );
    assert_eq!(report.mux.packets_written, 10);
}

#[test]
fn a_recording_whose_encoder_fails_says_its_pipeline_ended() {
    let capture = ManualCapture::default();
    let encoding = FakeEncoding::default();
    *encoding.fail_after.lock().unwrap() = Some(8);
    let muxing = FullDiskMuxing {
        room: usize::MAX,
        ..FullDiskMuxing::default()
    };
    let recording = start(&capture, &encoding, &muxing);
    let _ = capture.feed(20);
    // However far the drain has gone, the file was never refused.
    assert_eq!(first_end(&recording), RecordingEnd::Pipeline);
    wait_until("the muxer to finish the file", || {
        recording.mux.is_finished()
    });
    assert_eq!(recording.ended(), Some(RecordingEnd::Pipeline));

    let report = recording.stop().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Failed, "{report:?}");
    assert!(
        matches!(report.mux.exit, MuxLoopExit::Finished(_)),
        "{:?}",
        report.mux.exit
    );
    assert_eq!(report.mux.packets_written, 8);
}

#[test]
fn a_recording_that_runs_has_not_ended_and_stops_cleanly() {
    let capture = ManualCapture::default();
    let encoding = FakeEncoding::default();
    let muxing = FullDiskMuxing {
        room: usize::MAX,
        ..FullDiskMuxing::default()
    };
    let recording = start(&capture, &encoding, &muxing);
    assert_eq!(capture.feed(12), 12);
    wait_until("the frames to be written", || {
        *muxing.written.lock().unwrap() >= 12
    });
    assert_eq!(recording.ended(), None);
    assert_eq!(capture.opens.load(Ordering::SeqCst), 1);

    let report = recording.stop().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Stopped, "{report:?}");
    assert!(
        matches!(report.mux.exit, MuxLoopExit::Finished(_)),
        "{:?}",
        report.mux.exit
    );
    assert_eq!(report.mux.packets_written, 12);
}
