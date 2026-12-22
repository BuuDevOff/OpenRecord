//! Headless pipeline harness (ADR-0007, TASK.md 2.9b).
//!
//! Wires the Null capture fixture to the Null encoder through the real
//! ports and the application's encode loop, on real threads, without a
//! GPU, a window or audio hardware.

use std::time::{Duration, Instant};

use crossbeam_channel::{bounded, Receiver};
use futures::executor::block_on;
use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::capture::{VideoCaptureConfig, VideoCaptureOpenResult};
use openrecord_application::ports::encoding::{
    BackendId, EncodedPacket, EncodingPort, GopConfig, LatencyMode, QualityPreset, RateControlMode,
    VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::services::encode_loop::{
    spawn_encode_loop, EncodeLoopExit, EncodeLoopReport,
};
use openrecord_capture::{NullVideoCapturePort, PumpOutcome};
use openrecord_encoding::NullBackendRegistry;
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat};

const TIMEOUT: Duration = Duration::from_secs(10);

fn encoder_config() -> VideoEncoderConfig {
    VideoEncoderConfig {
        codec: VideoCodec::H264,
        input_pixel_format: PixelFormat::Nv12,
        width: 1920,
        height: 1080,
        frame_rate: FrameRate::FPS_60,
        color_space: ColorSpace::BT709_SDR,
        rate_control: RateControlMode::ConstantBitrate {
            bitrate_kbps: 6_000,
            buffer_ms: 2_000,
        },
        gop: GopConfig::streaming_default(60),
        preset: QualityPreset::Balanced,
        latency: LatencyMode::LowLatency,
    }
}

fn open_encoder() -> Box<dyn VideoEncoder + Send> {
    block_on(
        NullBackendRegistry
            .open_video_encoder(&BackendId::new(NullBackendRegistry::ID), encoder_config()),
    )
    .expect("fixture encoder opens")
}

/// Join a thread's result with a timeout so a deadlock fails the test
/// instead of hanging it.
fn report_with_timeout(
    handle: std::thread::JoinHandle<EncodeLoopReport>,
) -> Receiver<EncodeLoopReport> {
    let (done_tx, done_rx) = bounded(1);
    std::thread::spawn(move || {
        let _ = done_tx.send(handle.join().expect("encode loop panicked"));
    });
    done_rx
}

#[test]
fn every_captured_frame_reaches_the_consumer_in_order() {
    const FRAMES: i64 = 240;
    let config = VideoCaptureConfig {
        frame_queue_capacity: 256,
        ..VideoCaptureConfig::default()
    };
    let (opened, pump) = NullVideoCapturePort
        .open_with_pump(&NullVideoCapturePort::descriptor(), &config)
        .expect("fixture capture opens");
    let VideoCaptureOpenResult {
        mut session,
        frames,
        events: _events,
    } = opened;

    let (packets_tx, packets_rx) = bounded::<EncodedPacket>(256);
    let (_canceller, token) = cancellation_pair();
    let encoder = spawn_encode_loop("harness-encode", open_encoder(), frames, packets_tx, token)
        .expect("encode thread starts");
    let done = report_with_timeout(encoder);

    session.start().unwrap();
    for index in 0..FRAMES {
        assert_eq!(pump.pump_frame(index), PumpOutcome::Accepted);
    }
    // Graceful stop: stopping and dropping both halves of the capture
    // session closes the frame queue, so the loop drains it, flushes the
    // encoder and exits.
    session.stop().unwrap();
    drop(session);
    drop(pump);

    let report = done.recv_timeout(TIMEOUT).expect("encode loop finishes");
    assert!(matches!(report.exit, EncodeLoopExit::InputClosed));
    assert_eq!(report.frames_encoded, 240);
    assert_eq!(report.packets_forwarded, 240);

    let packets: Vec<EncodedPacket> = packets_rx.try_iter().collect();
    assert_eq!(packets.len(), 240);
    for (index, packet) in (0_i64..).zip(&packets) {
        assert_eq!(packet.pts, FrameRate::FPS_60.pts(index));
        assert_eq!(packet.data.as_ref(), &index.to_le_bytes());
        // GopConfig::streaming_default(60): one keyframe every 2 seconds.
        assert_eq!(packet.is_keyframe, index % 120 == 0, "frame {index}");
    }
}

#[test]
fn a_stalled_consumer_pushes_backpressure_to_the_capture_queue() {
    let config = VideoCaptureConfig {
        frame_queue_capacity: 2,
        ..VideoCaptureConfig::default()
    };
    let (opened, pump) = NullVideoCapturePort
        .open_with_pump(&NullVideoCapturePort::descriptor(), &config)
        .expect("fixture capture opens");
    let VideoCaptureOpenResult {
        mut session,
        frames,
        events: _events,
    } = opened;

    // The consumer accepts one packet and then never reads again.
    let (packets_tx, packets_rx) = bounded::<EncodedPacket>(1);
    let (canceller, token) = cancellation_pair();
    let encoder = spawn_encode_loop("harness-stall", open_encoder(), frames, packets_tx, token)
        .expect("encode thread starts");
    let done = report_with_timeout(encoder);

    session.start().unwrap();
    let deadline = Instant::now() + TIMEOUT;
    // Wait for the first packet to reach the consumer, so a busy machine
    // cannot fill the capture queue before the encoder takes a frame.
    assert_eq!(pump.pump_frame(0), PumpOutcome::Accepted);
    while packets_rx.is_empty() {
        assert!(Instant::now() < deadline, "first packet never arrived");
        std::thread::sleep(Duration::from_millis(1));
    }
    let mut index = 1;
    while pump.pump_frame(index) != PumpOutcome::DroppedFull {
        assert!(Instant::now() < deadline, "capture queue never filled");
        index += 1;
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(session.metrics().frames_dropped >= 1);

    // The encoder is blocked forwarding its second packet; only
    // cancellation can stop it now.
    canceller.cancel();
    let report = done.recv_timeout(TIMEOUT).expect("encode loop stops");
    assert!(matches!(report.exit, EncodeLoopExit::Cancelled));
    assert_eq!(report.packets_forwarded, 1);
}
