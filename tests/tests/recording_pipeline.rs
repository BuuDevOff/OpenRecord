//! The recording use case end to end (ADR-0011): a synthetic BGRA source
//! on its own thread, the CPU converter, rav1e and the fragmented MP4
//! muxer, through `Recording::start` / `Recording::stop`, into a file that
//! ffprobe decodes on the Linux CI runner.

mod common;

use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use async_trait::async_trait;
use crossbeam_channel::{bounded, Sender};
use futures::executor::block_on;
use openrecord_application::ports::capture::{
    CaptureError, CaptureEvent, CaptureSourceId, CapturedVideoFrame, PermissionKind,
    PermissionState, VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult,
    VideoCapturePort, VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_application::ports::encoding::{
    BackendId, GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec,
    VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{Container, MuxSummary};
use openrecord_application::services::encode_loop::EncodeLoopExit;
use openrecord_application::services::mux_loop::MuxLoopExit;
use openrecord_application::services::recording::{Recording, RecordingPlan, RecordingReport};
use openrecord_application::ApplicationError;
use openrecord_compositor::CpuConverter;
use openrecord_domain::ids::RecordingSessionId;
use openrecord_domain::recording::RecordingState;
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{ColorSpace, FrameRate, ManualMediaClock, PixelFormat, VideoFrame};
use openrecord_muxing::Muxer;

const SOURCE: (u32, u32) = (320, 180);
const CANVAS: (u32, u32) = (160, 90);

/// A synthetic source: on start, a producer thread sends `frames` BGRA
/// frames of a moving pattern, then closes the stream.
#[derive(Debug)]
struct PatternSource {
    frames: i64,
}

#[derive(Debug)]
struct PatternSession {
    frames: i64,
    descriptor: VideoCaptureSourceDescriptor,
    sender: Option<Sender<CapturedVideoFrame>>,
    producer: Option<JoinHandle<u64>>,
    delivered: u64,
}

fn pattern(index: i64) -> VideoFrame {
    let (width, height) = (SOURCE.0 as usize, SOURCE.1 as usize);
    let shift = usize::try_from(index).unwrap() * 5;
    let mut data = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            let bar = ((x + shift) / 40) % 2 == 0;
            let red = u8::try_from((x + shift) % 256).unwrap();
            let green = u8::try_from(y % 256).unwrap();
            let blue = if bar { 200 } else { 40 };
            data.extend_from_slice(&[blue, green, red, 255]);
        }
    }
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: SOURCE.0,
        height: SOURCE.1,
        stride: SOURCE.0 * 4,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: FrameRate::FPS_30.pts(index),
    }
}

impl VideoCaptureSession for PatternSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        let sender = self.sender.take().ok_or(CaptureError::SourceClosed)?;
        let source = self.descriptor.id.clone();
        let frames = self.frames;
        self.producer = Some(std::thread::spawn(move || {
            let mut sent = 0;
            for index in 0..frames {
                let frame = pattern(index);
                let captured = CapturedVideoFrame {
                    capture_pts: frame.pts(),
                    frame,
                    source: source.clone(),
                    dropped_since_last: 0,
                };
                // A test source may block: every frame must reach the file.
                if sender.send(captured).is_err() {
                    break;
                }
                sent += 1;
            }
            sent
        }));
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        if let Some(producer) = self.producer.take() {
            self.delivered = producer.join().unwrap_or(0);
        }
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot {
            frames_delivered: self.delivered,
            ..VideoCaptureMetricsSnapshot::default()
        }
    }
}

fn descriptor() -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: CaptureSourceId::new("test.pattern"),
        kind: VideoSourceKind::SyntheticTest,
        display_name: "Moving pattern".into(),
        native_resolution: Some(SOURCE),
        max_frame_rate: Some(FrameRate::FPS_30),
        supports_hdr: false,
        has_audio: false,
    }
}

#[async_trait]
impl VideoCapturePort for PatternSource {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![descriptor()])
    }

    async fn permission_state(
        &self,
        _kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        Ok(PermissionState::Granted)
    }

    async fn open(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        let (frames_tx, frames_rx) = bounded(config.frame_queue_capacity);
        let (_events_tx, events_rx) = bounded::<CaptureEvent>(1);
        Ok(VideoCaptureOpenResult {
            session: Box::new(PatternSession {
                frames: self.frames,
                descriptor: source.clone(),
                sender: Some(frames_tx),
                producer: None,
                delivered: 0,
            }),
            frames: frames_rx,
            events: events_rx,
        })
    }
}

fn canvas() -> CanvasFormat {
    CanvasFormat {
        width: CANVAS.0,
        height: CANVAS.1,
        pixel_format: PixelFormat::I420,
        color_space: ColorSpace::BT709_SDR,
    }
}

fn plan() -> RecordingPlan {
    RecordingPlan {
        id: RecordingSessionId::from_raw(1),
        title: "pipeline test".into(),
        source: descriptor(),
        capture: VideoCaptureConfig {
            frame_rate: FrameRate::FPS_30,
            frame_queue_capacity: 4,
            ..VideoCaptureConfig::default()
        },
        encoder_backend: BackendId::new(RAV1E_BACKEND_ID),
        encoder: VideoEncoderConfig {
            codec: VideoCodec::Av1,
            input_pixel_format: PixelFormat::I420,
            width: CANVAS.0,
            height: CANVAS.1,
            frame_rate: FrameRate::FPS_30,
            color_space: ColorSpace::BT709_SDR,
            rate_control: RateControlMode::ConstantQuality { quality: 32 },
            gop: GopConfig {
                keyframe_interval_frames: 30,
                max_b_frames: 0,
                scene_cut_detection: false,
            },
            preset: QualityPreset::UltraFast,
            latency: LatencyMode::LowLatency,
        },
        container: Container::FMp4,
        packet_queue_capacity: 16,
        drain_timeout: Duration::from_secs(60),
    }
}

/// Record `frames` pattern frames over two seconds of media clock.
fn record(frames: i64, file_name: &str) -> (RecordingReport, std::path::PathBuf) {
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(file_name);
    let file = std::fs::File::create(&path).expect("create output");
    let clock = Arc::new(ManualMediaClock::new());
    let recording = block_on(Recording::start(
        plan(),
        clock.clone(),
        &PatternSource { frames },
        &Rav1eBackend,
        Box::new(CpuConverter::new(canvas()).unwrap()),
        &Muxer::default(),
        Box::new(file),
    ))
    .expect("recording starts");
    assert_eq!(recording.state(), RecordingState::Recording);
    clock.advance(Duration::from_secs(2));
    let report = recording.stop().expect("recording stops");
    println!("{report:#?}");
    (report, path)
}

#[test]
fn a_recording_runs_capture_conversion_encoding_and_muxing_into_a_file() {
    let (report, path) = record(60, "recording_pipeline.mp4");
    assert_eq!(report.state, RecordingState::Stopped);
    assert_eq!(report.recorded, Duration::from_secs(2));
    assert_eq!(report.capture.frames_delivered, 60);
    assert!(matches!(report.encode.exit, EncodeLoopExit::InputClosed));
    assert_eq!(report.encode.frames_encoded, 60);
    assert_eq!(report.encode.packets_forwarded, 60);
    assert_eq!(report.mux.packets_written, 60);
    let MuxLoopExit::Finished(summary) = report.mux.exit else {
        panic!("mux loop did not finish: {:?}", report.mux.exit);
    };
    assert_eq!(summary.samples, 60);
    assert_eq!(summary.duration, Duration::from_secs(2));
    assert_eq!(
        std::fs::metadata(&path).unwrap().len(),
        summary.bytes_written
    );

    if let Some(probe) = common::probe_video(&path) {
        common::assert_decoded(&probe, CANVAS, 60, 2.0);
        common::assert_bt709_limited(&probe);
    }
}

#[test]
fn a_recording_without_frames_stops_cleanly_and_writes_nothing() {
    let (report, path) = record(0, "recording_pipeline_empty.mp4");
    assert_eq!(report.state, RecordingState::Stopped);
    assert!(matches!(report.encode.exit, EncodeLoopExit::InputClosed));
    assert_eq!(report.mux.packets_written, 0);
    assert!(matches!(
        report.mux.exit,
        MuxLoopExit::Finished(summary) if summary == MuxSummary::default()
    ));
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
}
