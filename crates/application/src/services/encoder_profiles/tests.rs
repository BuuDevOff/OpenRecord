use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use bytes::Bytes;
use crossbeam_channel::{bounded, Receiver, Sender};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, VideoFrame};

use super::*;
use crate::errors::ApplicationError;
use crate::ports::capture::CaptureSourceId;
use crate::ports::encoding::{
    AudioEncoder, AudioEncoderConfig, BackendDescriptor, PacketFraming, RateControlModeKind,
};

/// Frames between the fake encoder's own keyframes.
const GOP: i64 = 10;

/// One packet per frame, each payload its own allocation; a keyframe every
/// [`GOP`] frames and on request.
#[derive(Debug)]
struct FakeEncoder {
    config: VideoEncoderConfig,
    pending: Vec<EncodedPacket>,
    frames: i64,
    requested: bool,
}

impl VideoEncoder for FakeEncoder {
    fn feed(&mut self, frame: &VideoFrame) -> Result<(), EncoderError> {
        let keyframe = self.frames % GOP == 0 || self.requested;
        self.requested = false;
        self.frames += 1;
        self.pending.push(EncodedPacket {
            video_codec: Some(self.config.codec),
            framing: PacketFraming::LengthPrefixed4,
            data: Bytes::from(vec![u8::from(keyframe); 8]),
            pts: frame.pts(),
            dts: frame.pts(),
            is_keyframe: keyframe,
        });
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        out.append(&mut self.pending);
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.drain(out)
    }

    fn request_keyframe(&mut self) {
        self.requested = true;
    }

    fn config(&self) -> &VideoEncoderConfig {
        &self.config
    }

    fn codec_config(&self) -> Option<Bytes> {
        Some(Bytes::from_static(b"avcC"))
    }
}

/// Opens fake encoders and remembers the rate of each.
#[derive(Debug, Default)]
struct FakePort {
    opened: AtomicUsize,
    rates: Mutex<Vec<RateControlMode>>,
}

#[async_trait]
impl EncodingPort for FakePort {
    async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
        Ok(Vec::new())
    }

    async fn open_video_encoder(
        &self,
        _backend: &BackendId,
        config: VideoEncoderConfig,
    ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
        self.opened.fetch_add(1, Ordering::SeqCst);
        self.rates.lock().unwrap().push(config.rate_control);
        Ok(Box::new(FakeEncoder {
            config,
            pending: Vec::new(),
            frames: 0,
            requested: false,
        }))
    }

    async fn open_audio_encoder(
        &self,
        _backend: &BackendId,
        _config: AudioEncoderConfig,
    ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
        Err(EncoderError::UnsupportedConfig("video only".into()))
    }
}

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    futures::executor::block_on(future)
}

const RECORDING: RateControlMode = RateControlMode::ConstantQuality { quality: 23 };
const STREAM: RateControlMode = RateControlMode::ConstantBitrate {
    bitrate_kbps: 6000,
    buffer_ms: 1000,
};

fn profile(source: &str, rate_control: RateControlMode) -> VideoProfile {
    let config = VideoEncoderConfig {
        codec: VideoCodec::H264,
        input_pixel_format: PixelFormat::Bgra8,
        width: 1,
        height: 1,
        frame_rate: FrameRate::FPS_30,
        color_space: ColorSpace::SRGB,
        rate_control,
        gop: GopConfig::streaming_default(30),
        preset: QualityPreset::Balanced,
        latency: LatencyMode::LowLatency,
    };
    VideoProfile::new(source, BackendId::new("fake"), &config)
}

fn frame(index: i64) -> CapturedVideoFrame {
    let pts = FrameRate::FPS_30.pts(index);
    CapturedVideoFrame {
        frame: VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 1,
            height: 1,
            stride: 4,
            data: Arc::from(vec![0_u8; 4].into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts,
        },
        source: CaptureSourceId::new("test:canvas"),
        capture_pts: pts,
        dropped_since_last: 0,
    }
}

fn feed(input: &Sender<CapturedVideoFrame>, frames: std::ops::Range<i64>) {
    for index in frames {
        input.send(frame(index)).unwrap();
    }
}

/// Every packet of `packets` until it closes, failing after five seconds.
fn collect(packets: &Receiver<EncodedPacket>) -> Vec<EncodedPacket> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut out = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match packets.recv_timeout(left) {
            Ok(packet) => out.push(packet),
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => return out,
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                panic!("the output's queue never closed")
            }
        }
    }
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn indexes(packets: &[EncodedPacket]) -> Vec<i64> {
    packets
        .iter()
        // At 30/1 the time base is 30 and one frame is one tick.
        .map(|packet| packet.pts.ticks)
        .collect()
}

fn video(index: i64, keyframe: bool) -> EncodedPacket {
    let pts = FrameRate::FPS_30.pts(index);
    EncodedPacket {
        video_codec: Some(VideoCodec::H264),
        framing: PacketFraming::LengthPrefixed4,
        data: Bytes::from_static(&[0; 4]),
        pts,
        dts: pts,
        is_keyframe: keyframe,
    }
}

fn audio(index: i64) -> EncodedPacket {
    let pts = openrecord_media_core::Timestamp::new(index * 1024, 48_000);
    EncodedPacket {
        video_codec: None,
        framing: PacketFraming::Raw,
        data: Bytes::from_static(&[0; 4]),
        pts,
        dts: pts,
        is_keyframe: true,
    }
}

#[test]
fn outputs_with_equal_profiles_are_planned_on_one_encoder() {
    let plan = plan_encoders([
        ("recording", profile("program", RECORDING)),
        ("twitch", profile("program", STREAM)),
        ("youtube", profile("program", STREAM)),
        ("preview", profile("preview", STREAM)),
    ]);
    assert_eq!(plan.len(), 3);
    assert_eq!(plan[0].outputs, ["recording"]);
    assert_eq!(plan[0].profile.rate_control, RECORDING);
    assert_eq!(plan[1].outputs, ["twitch", "youtube"]);
    assert_eq!(plan[2].outputs, ["preview"]);
    // Every setting counts: a GOP of its own is a profile of its own.
    let mut longer_gop = profile("program", STREAM);
    longer_gop.gop.keyframe_interval_frames *= 2;
    assert_eq!(
        plan_encoders([(1, profile("program", STREAM)), (2, longer_gop)]).len(),
        2
    );
    assert_eq!(plan_encoders::<u8>([]).len(), 0);
}

#[test]
fn a_profile_gives_back_the_settings_it_was_made_from() {
    let made = profile("program", STREAM);
    assert_eq!(
        VideoProfile::new("program", BackendId::new("fake"), &made.config()),
        made
    );
}

#[test]
fn outputs_with_the_same_profile_share_one_encode_and_its_bytes() {
    let port = Arc::new(FakePort::default());
    let hub = VideoEncodeHub::new(Arc::clone(&port) as Arc<dyn EncodingPort>);
    let (input, frames) = bounded(64);
    let twitch = block_on(
        hub.subscribe(profile("program", STREAM), Delivery::Lossy, 64, || {
            Ok(frames)
        }),
    )
    .unwrap();
    let youtube = block_on(
        hub.subscribe(profile("program", STREAM), Delivery::Lossy, 64, || {
            panic!("a running encode is joined, not opened again")
        }),
    )
    .unwrap();
    assert!(!twitch.shared && youtube.shared);
    assert_eq!(youtube.codec_config.as_deref(), Some(&b"avcC"[..]));
    assert_eq!(hub.active_encoders(), 1);
    assert_eq!(twitch.handle.outputs(), 2);
    feed(&input, 0..30);
    drop(input);
    let first = collect(&twitch.packets);
    let second = collect(&youtube.packets);
    assert_eq!(port.opened.load(Ordering::SeqCst), 1);
    assert_eq!(indexes(&first), (0..30).collect::<Vec<_>>());
    assert_eq!(indexes(&second), indexes(&first));
    // One encode: the same bytes, not a copy, in both outputs.
    for (a, b) in first.iter().zip(&second) {
        assert_eq!(a.data.as_ptr(), b.data.as_ptr());
    }
    assert_eq!(twitch.handle.encode_packets(), 30);
    assert_eq!(twitch.handle.keyframe_requests(), 0);
    let stats = youtube.handle.stats();
    assert_eq!((stats.delivered, stats.dropped, stats.skipped), (30, 0, 0));
    wait_until("the encode to report", || {
        twitch.handle.encode_report().is_some()
    });
    assert_eq!(hub.active_encoders(), 0);
}

#[test]
fn a_recording_and_a_stream_with_their_own_profiles_get_their_own_encoders() {
    let port = Arc::new(FakePort::default());
    let hub = VideoEncodeHub::new(Arc::clone(&port) as Arc<dyn EncodingPort>);
    let (record_input, record_frames) = bounded(64);
    let (stream_input, stream_frames) = bounded(64);
    let recording = block_on(hub.subscribe(
        profile("program", RECORDING),
        Delivery::Reliable,
        8,
        || Ok(record_frames),
    ))
    .unwrap();
    let stream = block_on(
        hub.subscribe(profile("program", STREAM), Delivery::Lossy, 64, || {
            Ok(stream_frames)
        }),
    )
    .unwrap();
    assert!(!recording.shared && !stream.shared);
    assert_eq!(hub.active_encoders(), 2);
    assert_eq!(
        port.rates
            .lock()
            .unwrap()
            .iter()
            .map(|rate| rate.kind())
            .collect::<Vec<_>>(),
        [RateControlModeKind::Cq, RateControlModeKind::Cbr]
    );
    assert_eq!(recording.handle.profile().rate_control, RECORDING);
    assert_eq!(stream.handle.profile().rate_control, STREAM);
    // The recording's encode ends; the stream's goes on alone.
    let reader = std::thread::spawn(move || collect(&recording.packets));
    feed(&record_input, 0..12);
    drop(record_input);
    feed(&stream_input, 0..20);
    let recorded = reader.join().unwrap();
    assert_eq!(indexes(&recorded), (0..12).collect::<Vec<_>>());
    wait_until("the recording's encode to stop", || {
        hub.active_encoders() == 1
    });
    drop(stream_input);
    let streamed = collect(&stream.packets);
    assert_eq!(indexes(&streamed), (0..20).collect::<Vec<_>>());
    assert_eq!(port.opened.load(Ordering::SeqCst), 2);
}

#[test]
fn a_slow_output_drops_at_its_own_queue_without_stalling_the_others() {
    let port = Arc::new(FakePort::default());
    let hub = VideoEncodeHub::new(Arc::clone(&port) as Arc<dyn EncodingPort>);
    let (input, frames) = bounded(128);
    let recording = block_on(hub.subscribe(
        profile("program", STREAM),
        Delivery::Reliable,
        4,
        || Ok(frames),
    ))
    .unwrap();
    let fast = block_on(hub.subscribe(
        profile("program", STREAM),
        Delivery::Lossy,
        128,
        || unreachable!(),
    ))
    .unwrap();
    // Never read until the end: a destination whose network stalled.
    let slow = block_on(hub.subscribe(
        profile("program", STREAM),
        Delivery::Lossy,
        2,
        || unreachable!(),
    ))
    .unwrap();
    let recording_handle = recording.handle.clone();
    let reader = std::thread::spawn(move || collect(&recording.packets));
    feed(&input, 0..100);
    drop(input);
    // Every other output got every packet while the slow one was full.
    let recorded = reader.join().unwrap();
    let fast_packets = collect(&fast.packets);
    assert_eq!(indexes(&recorded), (0..100).collect::<Vec<_>>());
    assert_eq!(indexes(&fast_packets), (0..100).collect::<Vec<_>>());
    let slow_packets = collect(&slow.packets);
    assert_eq!(indexes(&slow_packets), [0, 1]);
    let stats = slow.handle.stats();
    assert_eq!(stats.delivered, 2);
    // Its own GOP keyframes at 10, 20, ... found the queue full too; the
    // pictures between them were skipped, not queued.
    assert_eq!(stats.dropped, 10);
    assert_eq!(stats.skipped, 88);
    assert_eq!(fast.handle.stats().dropped, 0);
    assert_eq!(recording_handle.stats().delivered, 100);
    // A drop asks the encoder for nothing: the others' GOP stays as it was.
    assert_eq!(recording_handle.keyframe_requests(), 0);
    assert_eq!(
        recorded.iter().filter(|packet| packet.is_keyframe).count(),
        10
    );
}

#[test]
fn a_lossy_output_resumes_at_a_keyframe_after_a_drop() {
    let fan = PacketFanOut::new();
    let (packets, tap) = fan.join(Delivery::Lossy, 2).unwrap();
    assert_eq!(fan.offer(&video(0, true)), 1);
    fan.offer(&video(1, false));
    // Full: dropped, and the pictures after it may reference it.
    fan.offer(&video(2, false));
    fan.offer(&video(3, false));
    assert_eq!(indexes(&packets.try_iter().collect::<Vec<_>>()), [0, 1]);
    // Room again, but no keyframe yet.
    fan.offer(&video(4, false));
    fan.offer(&video(5, true));
    fan.offer(&video(6, false));
    assert_eq!(indexes(&packets.try_iter().collect::<Vec<_>>()), [5, 6]);
    assert_eq!(
        tap.stats(),
        OutputStats {
            delivered: 4,
            dropped: 1,
            skipped: 2,
        }
    );
    // Nothing was asked of the encoder for the drop.
    assert!(!fan.keyframe_flag().load(Ordering::Acquire));
}

#[test]
fn audio_packets_need_no_keyframe() {
    let fan = PacketFanOut::new();
    let (packets, tap) = fan.join(Delivery::Lossy, 1).unwrap();
    fan.offer(&audio(0));
    fan.offer(&audio(1));
    assert_eq!(packets.try_iter().count(), 1);
    fan.offer(&audio(2));
    assert_eq!(packets.try_iter().count(), 1);
    assert_eq!(
        tap.stats(),
        OutputStats {
            delivered: 2,
            dropped: 1,
            skipped: 0,
        }
    );
}

#[test]
fn an_output_that_joins_a_running_encode_starts_at_a_keyframe_asked_for_it() {
    let port = Arc::new(FakePort::default());
    let hub = VideoEncodeHub::new(Arc::clone(&port) as Arc<dyn EncodingPort>);
    let (input, frames) = bounded(64);
    let recording = block_on(hub.subscribe(
        profile("program", STREAM),
        Delivery::Reliable,
        64,
        || Ok(frames),
    ))
    .unwrap();
    feed(&input, 0..3);
    wait_until("three packets", || recording.packets.len() == 3);
    let stream = block_on(hub.subscribe(
        profile("program", STREAM),
        Delivery::Lossy,
        64,
        || unreachable!(),
    ))
    .unwrap();
    assert!(stream.shared);
    feed(&input, 3..6);
    drop(input);
    let streamed = collect(&stream.packets);
    let recorded = collect(&recording.packets);
    // Frame 3 became a keyframe on request, well before the GOP's next.
    assert_eq!(indexes(&streamed), [3, 4, 5]);
    assert!(streamed[0].is_keyframe);
    assert_eq!(indexes(&recorded), (0..6).collect::<Vec<_>>());
    assert_eq!(stream.handle.keyframe_requests(), 1);
    assert_eq!(port.opened.load(Ordering::SeqCst), 1);
}

#[test]
fn a_reliable_output_that_joins_late_skips_to_its_first_keyframe() {
    let fan = PacketFanOut::new();
    let (_first, _) = fan.join(Delivery::Lossy, 16).unwrap();
    fan.offer(&video(0, true));
    fan.offer(&video(1, false));
    let (packets, tap) = fan.join(Delivery::Reliable, 16).unwrap();
    // Packets have gone out: the joiner asks for a keyframe.
    assert!(fan.keyframe_flag().load(Ordering::Acquire));
    fan.offer(&video(2, false));
    fan.offer(&video(3, true));
    fan.offer(&video(4, false));
    assert_eq!(indexes(&packets.try_iter().collect::<Vec<_>>()), [3, 4]);
    assert_eq!(tap.stats().skipped, 1);
}

#[test]
fn the_encoder_stops_when_every_output_has_gone() {
    let port = Arc::new(FakePort::default());
    let hub = VideoEncodeHub::new(Arc::clone(&port) as Arc<dyn EncodingPort>);
    let (input, frames) = bounded(64);
    let only = block_on(
        hub.subscribe(profile("program", STREAM), Delivery::Lossy, 4, || {
            Ok(frames)
        }),
    )
    .unwrap();
    let handle = only.handle.clone();
    drop(only);
    // The input stays open: only the outputs' absence stops the encoder.
    feed(&input, 0..2);
    wait_until("the encoder to stop", || handle.encode_report().is_some());
    assert_eq!(hub.active_encoders(), 0);
    assert_eq!(handle.outputs(), 0);
    // A new output of the same profile opens a new encoder.
    let (_again_input, again_frames) = bounded(4);
    let again = block_on(
        hub.subscribe(profile("program", STREAM), Delivery::Lossy, 4, || {
            Ok(again_frames)
        }),
    )
    .unwrap();
    assert!(!again.shared);
    assert_eq!(port.opened.load(Ordering::SeqCst), 2);
    drop(input);
}

#[test]
fn a_closed_fan_out_takes_no_more_outputs() {
    let fan = PacketFanOut::new();
    let (packets, _) = fan.join(Delivery::Reliable, 4).unwrap();
    drop(packets);
    assert_eq!(fan.offer(&video(0, true)), 0);
    assert!(fan.is_closed());
    assert!(fan.join(Delivery::Lossy, 4).is_none());
}
