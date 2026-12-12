//! Live recording of the primary display on Windows (ADR-0008, ADR-0011):
//! Windows.Graphics.Capture → CPU converter → rav1e → fragmented MP4.
//!
//! Needs an interactive Windows desktop session, so it is ignored by
//! default. The CPU converter and the encoder must run optimized for the
//! numbers to mean anything:
//!
//! ```text
//! cargo test --release -p openrecord-tests --test wgc_recording_live -- --ignored --nocapture
//! ```
//!
//! The file is written to the Cargo target temporary directory, which Git
//! ignores. It holds whatever was on the screen.

#![cfg(windows)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{
    VideoCaptureConfig, VideoCapturePort, VideoCaptureSourceDescriptor,
};
use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_application::ports::encoding::{
    BackendId, GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec,
    VideoEncoderConfig,
};
use openrecord_application::ports::muxing::Container;
use openrecord_application::services::encode_loop::EncodeLoopExit;
use openrecord_application::services::mux_loop::MuxLoopExit;
use openrecord_application::services::recording::{Recording, RecordingPlan};
use openrecord_capture::windows::WindowsCapturePort;
use openrecord_compositor::CpuConverter;
use openrecord_domain::ids::RecordingSessionId;
use openrecord_domain::recording::RecordingState;
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, SystemMediaClock};
use openrecord_muxing::Muxer;

const CANVAS: (u32, u32) = (640, 360);
const RECORD_FOR: Duration = Duration::from_secs(5);

/// Top-level ISO BMFF boxes of `data`, as (type, size).
fn top_level_boxes(data: &[u8]) -> Vec<([u8; 4], u64)> {
    let mut boxes = Vec::new();
    let mut at = 0;
    while at + 8 <= data.len() {
        let mut size = u64::from(u32::from_be_bytes(data[at..at + 4].try_into().unwrap()));
        let kind: [u8; 4] = data[at + 4..at + 8].try_into().unwrap();
        if size == 1 {
            size = u64::from_be_bytes(data[at + 8..at + 16].try_into().unwrap());
        }
        assert!(size >= 8, "box {kind:?} at {at} has size {size}");
        boxes.push((kind, size));
        at += usize::try_from(size).unwrap();
    }
    assert_eq!(at, data.len(), "the last box is truncated");
    boxes
}

fn canvas() -> CanvasFormat {
    CanvasFormat {
        width: CANVAS.0,
        height: CANVAS.1,
        pixel_format: PixelFormat::I420,
        color_space: ColorSpace::BT709_SDR,
    }
}

fn plan(source: VideoCaptureSourceDescriptor) -> RecordingPlan {
    RecordingPlan {
        id: RecordingSessionId::from_raw(1),
        title: "live display".into(),
        source,
        capture: VideoCaptureConfig {
            frame_rate: FrameRate::FPS_30,
            frame_queue_capacity: 8,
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
            rate_control: RateControlMode::ConstantQuality { quality: 40 },
            gop: GopConfig {
                keyframe_interval_frames: 60,
                max_b_frames: 0,
                scene_cut_detection: false,
            },
            preset: QualityPreset::UltraFast,
            latency: LatencyMode::LowLatency,
        },
        container: Container::FMp4,
        packet_queue_capacity: 64,
        drain_timeout: Duration::from_secs(30),
    }
}

#[test]
#[ignore = "needs an interactive Windows desktop session; run with --ignored"]
fn records_the_primary_display_into_a_fragmented_mp4() {
    assert!(WindowsCapturePort::is_supported(), "WGC not supported");
    let clock = Arc::new(SystemMediaClock::new());
    let port = WindowsCapturePort::new(clock.clone());
    let sources = block_on(port.enumerate()).expect("enumerate displays");
    let primary = sources.first().expect("no display").clone();
    println!(
        "source {} {:?} max {:?}",
        primary.id.as_str(),
        primary.native_resolution,
        primary.max_frame_rate
    );

    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("wgc_recording_live.mp4");
    let file = std::fs::File::create(&path).expect("create output");
    let recording = block_on(Recording::start(
        plan(primary),
        clock,
        &port,
        &Rav1eBackend,
        Box::new(CpuConverter::new(canvas()).unwrap()),
        &Muxer::default(),
        Box::new(file),
    ))
    .expect("recording starts");
    std::thread::sleep(RECORD_FOR);
    let stopping = Instant::now();
    let report = recording.stop().expect("recording stops");
    let drain = stopping.elapsed();
    println!("{report:#?}");
    println!("stop drained the pipeline in {drain:?}");

    assert_eq!(report.state, RecordingState::Stopped);
    assert!(matches!(report.encode.exit, EncodeLoopExit::InputClosed));
    let MuxLoopExit::Finished(summary) = report.mux.exit else {
        panic!("mux loop did not finish: {:?}", report.mux.exit);
    };
    assert!(summary.samples > 0, "no frame was recorded");
    assert_eq!(summary.samples, report.mux.packets_written);
    assert_eq!(
        report.encode.frames_encoded,
        report.capture.frames_delivered
    );

    let data = std::fs::read(&path).expect("read output");
    assert_eq!(data.len() as u64, summary.bytes_written);
    let boxes = top_level_boxes(&data);
    let kinds: Vec<String> = boxes
        .iter()
        .map(|(kind, _)| String::from_utf8_lossy(kind).into_owned())
        .collect();
    assert_eq!(&kinds[..2], ["ftyp", "moov"]);
    let fragments = kinds[2..]
        .chunks(2)
        .filter(|pair| pair == &["moof", "mdat"])
        .count();
    assert_eq!(fragments as u64, summary.fragments);
    assert_eq!(
        kinds.len(),
        2 + 2 * fragments,
        "unexpected boxes: {kinds:?}"
    );

    let seconds = report.recorded.as_secs_f64();
    println!(
        "recorded {:.2} s (media clock), {:.2} s in the file; {} frames captured \
         ({:.1} fps), {} dropped at the source, {} skipped busy; {} bytes, {} fragments",
        seconds,
        summary.duration.as_secs_f64(),
        report.capture.frames_delivered,
        f64::from(u32::try_from(report.capture.frames_delivered).unwrap()) / seconds,
        report.capture.frames_dropped,
        report.encode.frames_skipped_busy,
        summary.bytes_written,
        summary.fragments
    );
}
