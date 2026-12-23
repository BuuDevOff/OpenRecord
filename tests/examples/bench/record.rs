//! The recording scenarios through the CPU path: a synthetic source, the
//! canvas loop and the CPU converter, rav1e AV1 and the fragmented MP4
//! muxer writing to a temporary folder; one canvas, or the PC and Mobile
//! canvases reading one shared capture (ADR-0276). On an idle GPU, and
//! only when asked for, the same canvases on the Direct3D 11 compositor
//! and NVENC H.264 (ADR-0326).

use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{
    VideoCaptureConfig, VideoCapturePort, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::ports::compositor::{CanvasFormat, CompositorError, FrameConverter};
use openrecord_application::ports::encoding::{
    BackendId, EncodingPort, GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec,
    VideoEncoderConfig,
};
use openrecord_application::ports::muxing::Container;
use openrecord_application::services::multi_canvas::CanvasCapturePort;
use openrecord_application::services::mux_loop::{MuxLoopExit, SyncPolicy};
use openrecord_application::services::recording::{
    Recording, RecordingOutput, RecordingPlan, RecordingReport, DEFAULT_REPEAT_AFTER,
};
use openrecord_compositor::CpuConverter;
use openrecord_domain::ids::RecordingSessionId;
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
#[cfg(windows)]
use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device, NVIDIA_VENDOR_ID};
use openrecord_media_core::{
    ColorSpace, FrameRate, FrameStorage, ManualMediaClock, MediaClock, PixelFormat,
    SystemMediaClock, VideoFrame,
};
use openrecord_muxing::Muxer;
use openrecord_telemetry::MediaMetrics;
use openrecord_tests::bench::{kbps, FrameTimes};
use openrecord_tests::quality::{write_y4m_frame, write_y4m_header, Y4mHeader};
use serde_json::{json, Value};

use crate::scenarios::{frame_times_json, latency_json, Running};
use crate::synthetic::{bars_frames, CaptureCounters, Spec, SyntheticCapture};
use crate::timed_encoding::TimedEncoding;

/// What draws and encodes a canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoder {
    /// The CPU converter and rav1e AV1.
    Rav1e,
    /// The Direct3D 11 compositor and NVENC H.264, as the app records with
    /// an NVIDIA GPU: the settings of the OBS protocol in
    /// `docs/benchmarks.md` (CBR, preset P4, low latency, 2 s keyframe
    /// interval, no B-frames).
    NvencH264,
}

/// One recorded canvas: its size and rate, the source drawn on it, and
/// rav1e's bitrate.
#[derive(Debug, Clone, Copy)]
pub struct RecordSpec {
    pub canvas: (u32, u32),
    pub rate: FrameRate,
    /// Frames a second of `rate`, for the 2 s keyframe interval.
    pub fps: u32,
    pub source: (u32, u32),
    /// Distinct frames the source cycles through.
    pub source_frames: u32,
    pub kbps: u32,
    pub encoder: Encoder,
}

impl RecordSpec {
    pub const fn new(canvas: (u32, u32), fps: u32, kbps: u32) -> Self {
        Self {
            canvas,
            rate: FrameRate { num: fps, den: 1 },
            fps,
            source: canvas,
            source_frames: 4,
            kbps,
            encoder: Encoder::Rav1e,
        }
    }

    /// The same canvas on the GPU, at the bitrate of the OBS protocol.
    pub const fn on_nvenc(self, kbps: u32) -> Self {
        Self {
            kbps,
            encoder: Encoder::NvencH264,
            ..self
        }
    }

    /// The same canvas with `source` fitted on it.
    pub const fn with_source(self, source: (u32, u32)) -> Self {
        Self { source, ..self }
    }
}

/// The first recording scenario, kept as it was measured: 8 distinct
/// frames at the canvas size.
pub const RECORD_720P30: RecordSpec = RecordSpec {
    source_frames: 8,
    ..RecordSpec::new((1280, 720), 30, 2500)
};

/// The smallest recording: rav1e takes in enough frames in a few seconds
/// for its look-ahead and its reference pictures to be full, so a run of
/// minutes shows whether anything goes on growing.
pub const RECORD_360P30: RecordSpec = RecordSpec::new((640, 360), 30, 800);

fn canvas_of(spec: RecordSpec) -> CanvasFormat {
    CanvasFormat {
        width: spec.canvas.0,
        height: spec.canvas.1,
        pixel_format: pixel_format_of(spec),
        color_space: ColorSpace::BT709_SDR,
    }
}

fn pixel_format_of(spec: RecordSpec) -> PixelFormat {
    match spec.encoder {
        Encoder::Rav1e => PixelFormat::I420,
        Encoder::NvencH264 => PixelFormat::Nv12,
    }
}

fn source_of(spec: RecordSpec, clock: Arc<dyn MediaClock>, count: Option<u32>) -> Spec {
    Spec {
        size: spec.source,
        rate: spec.rate,
        frames: bars_frames(spec.source.0, spec.source.1, spec.source_frames),
        clock,
        count,
        kind: VideoSourceKind::SyntheticTest,
    }
}

fn encoder_settings(spec: RecordSpec) -> String {
    match spec.encoder {
        Encoder::Rav1e => format!(
            "rav1e speed 10, VBR {} kb/s, low latency, 2 s GOP",
            spec.kbps
        ),
        Encoder::NvencH264 => format!(
            "NVENC H.264 preset P4, low latency, CBR {} kb/s with a 1 s buffer, 2 s GOP, no B-frames",
            spec.kbps
        ),
    }
}

#[cfg(windows)]
const NVENC_ID: &str = openrecord_nvenc::NVENC_BACKEND_ID;
#[cfg(not(windows))]
const NVENC_ID: &str = "nvenc";

fn plan(
    spec: RecordSpec,
    source: VideoCaptureSourceDescriptor,
    repeat_after: Option<Duration>,
) -> RecordingPlan {
    RecordingPlan {
        id: RecordingSessionId::from_raw(1),
        title: "bench".into(),
        source,
        capture: VideoCaptureConfig {
            frame_rate: spec.rate,
            frame_queue_capacity: 4,
            ..VideoCaptureConfig::default()
        },
        encoder_backend: BackendId::new(match spec.encoder {
            Encoder::Rav1e => RAV1E_BACKEND_ID,
            Encoder::NvencH264 => NVENC_ID,
        }),
        encoder: VideoEncoderConfig {
            codec: match spec.encoder {
                Encoder::Rav1e => VideoCodec::Av1,
                Encoder::NvencH264 => VideoCodec::H264,
            },
            input_pixel_format: pixel_format_of(spec),
            width: spec.canvas.0,
            height: spec.canvas.1,
            frame_rate: spec.rate,
            color_space: ColorSpace::BT709_SDR,
            rate_control: match spec.encoder {
                Encoder::Rav1e => RateControlMode::VariableBitrate {
                    average_kbps: spec.kbps,
                    max_kbps: spec.kbps,
                },
                Encoder::NvencH264 => RateControlMode::ConstantBitrate {
                    bitrate_kbps: spec.kbps,
                    buffer_ms: 1_000,
                },
            },
            gop: GopConfig {
                keyframe_interval_frames: spec.fps * 2,
                max_b_frames: 0,
                scene_cut_detection: false,
            },
            preset: match spec.encoder {
                Encoder::Rav1e => QualityPreset::UltraFast,
                Encoder::NvencH264 => QualityPreset::Balanced,
            },
            latency: LatencyMode::LowLatency,
        },
        repeat_after,
        sync_policy: SyncPolicy::Never,
        container: Container::FMp4,
        packet_queue_capacity: 16,
        drain_timeout: Duration::from_secs(60),
    }
}

/// A temporary folder of this process, removed on drop.
struct TempFolder(std::path::PathBuf);

impl TempFolder {
    fn new() -> Result<Self, String> {
        let path = std::env::temp_dir().join(format!("openrecord-bench-{}", std::process::id()));
        std::fs::create_dir_all(&path).map_err(|error| format!("temporary folder: {error}"))?;
        Ok(Self(path))
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The canvas converter, timing each frame it draws: on the CPU path the
/// canvas's frame time is the scale and colour conversion; on the GPU it
/// is the upload and the commands' submission, not the GPU's own work.
#[derive(Debug)]
struct TimedConverter {
    inner: Box<dyn FrameConverter>,
    times: Arc<Mutex<FrameTimes>>,
}

impl FrameConverter for TimedConverter {
    fn canvas(&self) -> CanvasFormat {
        self.inner.canvas()
    }

    fn convert(&mut self, frame: &VideoFrame) -> Result<VideoFrame, CompositorError> {
        let at = Instant::now();
        let converted = self.inner.convert(frame);
        self.times
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .record(at, at.elapsed());
        converted
    }

    fn output_storage(&self) -> FrameStorage {
        self.inner.output_storage()
    }
}

/// What the canvases of a run share: on the GPU, one device, as in the
/// app.
#[derive(Clone)]
struct Machine {
    #[cfg(windows)]
    device: Option<Arc<D3d11Device>>,
}

impl Machine {
    /// Opens the NVIDIA GPU when `encoder` needs it, and nothing
    /// otherwise.
    fn for_encoder(encoder: Encoder) -> Result<Self, String> {
        #[cfg(windows)]
        {
            let device = match encoder {
                Encoder::Rav1e => None,
                Encoder::NvencH264 => Some(
                    D3d11Device::create(AdapterPreference::Vendor(NVIDIA_VENDOR_ID))
                        .map_err(|error| format!("no NVIDIA GPU: {error}"))?,
                ),
            };
            Ok(Self { device })
        }
        #[cfg(not(windows))]
        match encoder {
            Encoder::Rav1e => Ok(Self {}),
            Encoder::NvencH264 => Err("NVENC needs Windows".into()),
        }
    }

    #[cfg_attr(not(windows), allow(clippy::unused_self))] // it holds nothing there
    fn converter(&self, spec: RecordSpec) -> Result<Box<dyn FrameConverter>, String> {
        #[cfg(windows)]
        if let Some(device) = &self.device {
            return openrecord_compositor::D3d11Compositor::new(
                Arc::clone(device),
                canvas_of(spec),
            )
            .map(|compositor| Box::new(compositor) as _)
            .map_err(|error| error.to_string());
        }
        CpuConverter::new(canvas_of(spec))
            .map(|converter| Box::new(converter) as _)
            .map_err(|error| error.to_string())
    }

    #[cfg_attr(not(windows), allow(clippy::unused_self))] // it holds nothing there
    fn encoding(&self) -> Box<dyn EncodingPort> {
        #[cfg(windows)]
        if let Some(device) = &self.device {
            return Box::new(openrecord_nvenc::NvencBackend::new(Arc::clone(device)));
        }
        Box::new(Rav1eBackend)
    }
}

/// One running recording, its canvas's frame times and its encoder's.
struct Recorded {
    spec: RecordSpec,
    recording: Recording,
    times: Arc<Mutex<FrameTimes>>,
    encoding: TimedEncoding,
}

fn start_recording(
    spec: RecordSpec,
    machine: &Machine,
    capture: &dyn VideoCapturePort,
    descriptor: VideoCaptureSourceDescriptor,
    folder: &Path,
    file: &str,
    window: (Instant, Instant),
) -> Result<Recorded, String> {
    let sink = std::fs::File::create(folder.join(file))
        .map_err(|error| format!("cannot create the recording: {error}"))?;
    let times = Arc::new(Mutex::new(FrameTimes::new(window.0, window.1)));
    let converter = TimedConverter {
        inner: machine.converter(spec)?,
        times: Arc::clone(&times),
    };
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let encoding = TimedEncoding::new(machine.encoding(), window);
    let recording = block_on(Recording::start(
        plan(spec, descriptor, Some(DEFAULT_REPEAT_AFTER)),
        clock,
        capture,
        &encoding,
        Box::new(converter),
        &Muxer::default(),
        RecordingOutput {
            sink: Box::new(sink),
            journal: None,
        },
    ))
    .map_err(|error| format!("the recording did not start: {error}"))?;
    Ok(Recorded {
        spec,
        recording,
        times,
        encoding,
    })
}

impl Recorded {
    fn finish(self) -> Result<Value, String> {
        let report = self
            .recording
            .stop()
            .map_err(|error| format!("the recording did not stop: {error}"))?;
        let mut figures = recording_json(&report);
        let times = self
            .times
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        figures["canvas"] = json!([self.spec.canvas.0, self.spec.canvas.1]);
        figures["frame_rate"] = json!(self.spec.fps);
        figures["source"] = json!([self.spec.source.0, self.spec.source.1]);
        figures["encoder"] = json!(encoder_settings(self.spec));
        figures["canvas_convert"] = frame_times_json(&times);
        let encoder = self.encoding.times();
        figures["encode_feed"] = frame_times_json(&encoder.feed);
        figures["encode_latency_exact"] = frame_times_json(&encoder.latency);
        Ok(figures)
    }
}

/// A recording of one canvas.
pub struct RecordRun {
    recorded: Recorded,
    _folder: TempFolder,
}

impl RecordRun {
    pub fn start(spec: RecordSpec, window: (Instant, Instant)) -> Result<Self, String> {
        let folder = TempFolder::new()?;
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        let source = SyntheticCapture::new(source_of(spec, clock, None));
        let recorded = start_recording(
            spec,
            &Machine::for_encoder(spec.encoder)?,
            &source,
            source.descriptor(),
            &folder.0,
            "recording.mp4",
            window,
        )?;
        Ok(Self {
            recorded,
            _folder: folder,
        })
    }
}

impl Running for RecordRun {
    fn finish(self: Box<Self>, _measured: Duration) -> Result<Value, String> {
        self.recorded.finish()
    }
}

/// The PC canvas of the standard canvas set (1920×1080 at 60 fps).
pub const PC_1080P60: RecordSpec = RecordSpec::new((1920, 1080), 60, 6000);
/// The Mobile canvas of the standard canvas set (1080×1920 at 60 fps),
/// showing a 1920×1080 display fitted on it.
pub const MOBILE_1080X1920P60: RecordSpec =
    RecordSpec::new((1080, 1920), 60, 6000).with_source((1920, 1080));

/// The PC and the Mobile canvas recorded at once, each with its own
/// converter and encoder, reading one capture session through the port
/// every canvas opens its sources with.
pub struct DualCanvasRun {
    pc: Recorded,
    mobile: Recorded,
    capture: Arc<CaptureCounters>,
    _folder: TempFolder,
}

impl DualCanvasRun {
    pub fn start(encoder: Encoder, window: (Instant, Instant)) -> Result<Self, String> {
        let (pc_canvas, mobile_canvas) = match encoder {
            Encoder::Rav1e => (PC_1080P60, MOBILE_1080X1920P60),
            Encoder::NvencH264 => (
                PC_1080P60.on_nvenc(12_000),
                MOBILE_1080X1920P60.on_nvenc(12_000),
            ),
        };
        let machine = Machine::for_encoder(encoder)?;
        let folder = TempFolder::new()?;
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        let synthetic = SyntheticCapture::new(source_of(mobile_canvas, clock, None));
        let descriptor = synthetic.descriptor();
        let capture = synthetic.counters();
        let fastest = PC_1080P60.rate;
        let port = CanvasCapturePort::new(Arc::new(synthetic), Arc::new(move || Some(fastest)));
        let pc = start_recording(
            pc_canvas,
            &machine,
            &port,
            descriptor.clone(),
            &folder.0,
            "pc.mp4",
            window,
        )?;
        let mobile = start_recording(
            mobile_canvas,
            &machine,
            &port,
            descriptor,
            &folder.0,
            "mobile.mp4",
            window,
        )?;
        Ok(Self {
            pc,
            mobile,
            capture,
            _folder: folder,
        })
    }
}

impl Running for DualCanvasRun {
    fn finish(self: Box<Self>, _measured: Duration) -> Result<Value, String> {
        let pc = self.pc.finish()?;
        let mobile = self.mobile.finish()?;
        let capture = &self.capture;
        Ok(json!({
            "window": "the whole run, as each recording's own figures",
            "capture_sessions_opened": capture.opens.load(Ordering::SeqCst),
            "capture_frames_delivered": capture.delivered.load(Ordering::SeqCst),
            "capture_frames_dropped": capture.dropped.load(Ordering::SeqCst),
            "pc": pc,
            "mobile": mobile,
        }))
    }
}

fn recording_json(report: &RecordingReport) -> Value {
    let metrics = MediaMetrics::new();
    metrics.observe_recording(report);
    let snapshot = metrics.snapshot();
    // A stop that outlasts the plan's drain timeout cancels the muxer,
    // which still finishes the file as far as it can.
    let (exit, summary) = match &report.mux.exit {
        MuxLoopExit::Finished(summary) => ("finished", Some(summary)),
        MuxLoopExit::Cancelled(summary) => ("cancelled at the drain timeout", summary.as_ref()),
        MuxLoopExit::Failed(_) => ("failed", None),
    };
    let (bytes, samples) = (
        summary.map(|summary| summary.bytes_written),
        summary.map(|summary| summary.samples),
    );
    let seconds = report.recorded.as_secs_f64();
    let pacing = &report.canvas.pacing;
    json!({
        "window": "the whole recording, warm-up and drain on stop included",
        "recorded_seconds": seconds,
        "capture_frames_delivered": report.capture.frames_delivered,
        "capture_frames_dropped": report.capture.frames_dropped,
        "canvas_frames_presented": pacing.frames_presented,
        "canvas_repeats": pacing.repeats,
        "canvas_slots_skipped": pacing.slots_skipped,
        "frames_encoded": snapshot.frames_encoded,
        "frames_over_budget": snapshot.frames_over_budget,
        "frames_lost": snapshot.frames_lost,
        "encode_latency": latency_json(&snapshot.encode_latency),
        "mux_exit": exit,
        "mux_finished": u8::from(exit == "finished"),
        "samples_written": samples,
        "bytes_written": bytes,
        "average_kbps": bytes.and_then(|bytes| kbps(bytes, seconds)),
    })
}

/// Encode `frames` frames of the 720p30 recording scenario's source
/// offline, one to one (a manual clock, every frame waited for), into
/// `out`: `recording.mp4` and `reference.y4m`, the frames the encoder was
/// given.
pub fn encode_quality_source(out: &Path, frames: u32) -> Result<Value, String> {
    let spec = RECORD_720P30;
    let clock = Arc::new(ManualMediaClock::new());
    let source = SyntheticCapture::new(source_of(spec, clock.clone(), Some(frames)));
    let mut converter = CpuConverter::new(canvas_of(spec)).map_err(|error| error.to_string())?;
    let header = Y4mHeader {
        width: spec.canvas.0 as usize,
        height: spec.canvas.1 as usize,
        frame_rate: (spec.fps, 1),
    };
    let mut reference = std::io::BufWriter::new(
        std::fs::File::create(out.join("reference.y4m")).map_err(|error| error.to_string())?,
    );
    write_y4m_header(&mut reference, &header).map_err(|error| error.to_string())?;
    for index in 0..frames {
        let frame = source.frame(index as usize, spec.rate.pts(i64::from(index)));
        let VideoFrame::Cpu { data, .. } = converter
            .convert(&frame)
            .map_err(|error| error.to_string())?
        else {
            return Err("the CPU converter returned a GPU frame".into());
        };
        write_y4m_frame(&mut reference, &data[..header.frame_bytes()])
            .map_err(|error| error.to_string())?;
    }
    std::io::Write::flush(&mut reference).map_err(|error| error.to_string())?;

    let file =
        std::fs::File::create(out.join("recording.mp4")).map_err(|error| error.to_string())?;
    let recording = block_on(Recording::start(
        plan(spec, source.descriptor(), None),
        clock.clone(),
        &source,
        &Rav1eBackend,
        Box::new(CpuConverter::new(canvas_of(spec)).map_err(|error| error.to_string())?),
        &Muxer::default(),
        RecordingOutput {
            sink: Box::new(file),
            journal: None,
        },
    ))
    .map_err(|error| format!("the recording did not start: {error}"))?;
    let frame = spec
        .rate
        .frame_duration()
        .ok_or("the frame rate has no frame duration")?;
    clock.advance(frame * frames);
    let report = recording
        .stop()
        .map_err(|error| format!("the recording did not stop: {error}"))?;
    let figures = recording_json(&report);
    if figures["frames_encoded"] != json!(frames) {
        return Err(format!(
            "{frames} frames given, the encoder took {}",
            figures["frames_encoded"]
        ));
    }
    Ok(json!({
        "frames": frames,
        "size": [spec.canvas.0, spec.canvas.1],
        "encoder": encoder_settings(spec),
        "recording": figures,
        "files": ["reference.y4m", "recording.mp4"],
        "decode_with": "ffmpeg -i recording.mp4 -f yuv4mpegpipe -pix_fmt yuv420p decoded.y4m",
    }))
}
