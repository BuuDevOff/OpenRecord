//! The pure parts of the Windows launcher (ADR-0027, ADR-0072): the two
//! video paths and their settings for a recording or a stream, the
//! program plan, what a stopped recording reports, and the sentences shown
//! when something fails. No call here touches the system.

use std::io;
use std::path::PathBuf;
use std::time::Duration;

use openrecord_application::ports::capture::{VideoCaptureConfig, VideoCaptureSourceDescriptor};
use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_application::ports::encoding::{
    BackendId, GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec,
    VideoEncoderConfig,
};
use openrecord_application::ports::recorder::{LaunchError, RecordedFile};
use openrecord_application::ports::streaming::NalFraming;
use openrecord_application::services::mux_loop::MuxLoopExit;
use openrecord_application::services::program_output::{
    OutputError, ProgramPlan, ProgramRate, ProgramRecordingReport,
};
use openrecord_application::services::recording::{RecordingError, DEFAULT_REPEAT_AFTER};
use openrecord_domain::recording::RecordingState;
use openrecord_encoding::RAV1E_BACKEND_ID;
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat};
use openrecord_nvenc::NVENC_BACKEND_ID;

/// Frame rate of every recording's canvas.
pub const FRAME_RATE: FrameRate = FrameRate::FPS_30;
/// Frames between two keyframes: two seconds. Fragments end on keyframes,
/// so this is also about the most a crash can lose (ADR-0013).
pub const KEYFRAME_INTERVAL: u32 = 60;
/// Captured frames that may wait for the canvas.
const CAPTURE_QUEUE: usize = 8;
/// Encoded packets that may wait for the muxer.
const PACKET_QUEUE: usize = 64;
/// How long a stop waits for the pipeline to drain before cancelling it.
const DRAIN_TIMEOUT: Duration = Duration::from_secs(30);
/// NVENC constant quality (`targetQuality`), the encoder's middle ground.
const NVENC_QUALITY: u8 = 23;
/// rav1e constant quality, as in the live recording of `TASK.md` 8.1a.
const RAV1E_QUALITY: u8 = 40;
/// NVENC's video bitrate for a stream at 1920×1080 and 30 fps, when no
/// destination's platform documents a lower limit (ADR-0072).
const NVENC_STREAM_KBPS: u32 = 6_000;
/// rav1e's average bitrate for a stream at 640×360 and 30 fps.
const RAV1E_STREAM_KBPS: u32 = 1_000;
/// NVENC's rate-control buffer for a stream: one second of video.
const STREAM_BUFFER_MS: u32 = 1_000;

/// Why nothing can be recorded on this Windows build.
pub const CAPTURE_UNSUPPORTED: &str = "Display capture needs a newer Windows.";
/// Why a stop failed.
pub const STOP_FAILED: &str = "A recording thread failed.";

// Why a launch failed. The recorder shows each after "Could not start
// recording: ", so each stays within 31 characters (a unit test checks the
// whole sentence against the status line).

/// No display to record.
pub const NO_DISPLAY: &str = "No display to record.";
/// The canvas could not be prepared.
pub const NO_CANVAS: &str = "The canvas could not be made.";
/// The folder refused the file.
const WRITE_DENIED: &str = "The folder may not be written.";
/// The disk is full.
const DISK_FULL: &str = "The disk is full.";
/// Any other reason the file or journal could not be created.
const CREATE_FAILED: &str = "The file could not be created.";
/// Capture did not start.
const CAPTURE_FAILED: &str = "The display capture failed.";
/// The encoder did not open.
const ENCODER_FAILED: &str = "The encoder could not start.";
/// The muxer did not start.
const MUX_FAILED: &str = "The file could not be written.";
/// A pipeline thread did not start.
const THREAD_FAILED: &str = "The threads could not start.";
/// The plan was refused.
const PLAN_INVALID: &str = "The settings are not valid.";
/// A recording already runs on the shared pipeline.
const ALREADY_RECORDING: &str = "A recording already runs.";

/// Every sentence a launch can fail with.
#[cfg(test)]
pub const LAUNCH_FAILURES: [&str; 11] = [
    NO_DISPLAY,
    NO_CANVAS,
    WRITE_DENIED,
    DISK_FULL,
    CREATE_FAILED,
    CAPTURE_FAILED,
    ENCODER_FAILED,
    MUX_FAILED,
    THREAD_FAILED,
    PLAN_INVALID,
    ALREADY_RECORDING,
];

/// How a recording goes from the screen to the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoPath {
    /// Capture textures, the Direct3D 11 compositor (NV12) and NVENC H.264
    /// on one NVIDIA device: no frame leaves the GPU (ADR-0017, ADR-0018).
    NvencH264,
    /// Capture copied to the CPU, the CPU converter (I420) and rav1e AV1
    /// (ADR-0009, ADR-0011).
    SoftwareAv1,
}

impl VideoPath {
    /// NVENC H.264 when the GPU offers it, the software encoder otherwise.
    #[must_use]
    pub const fn choose(nvenc_h264: bool) -> Self {
        if nvenc_h264 {
            Self::NvencH264
        } else {
            Self::SoftwareAv1
        }
    }

    /// Width and height of the canvas. rav1e cannot keep 1080p in real
    /// time (`docs/benchmarks.md`), so the software path records smaller.
    #[must_use]
    pub const fn size(self) -> (u32, u32) {
        match self {
            Self::NvencH264 => (1920, 1080),
            Self::SoftwareAv1 => (640, 360),
        }
    }

    /// What a recording will capture, in one sentence for the user.
    #[must_use]
    pub const fn setup(self) -> &'static str {
        match self {
            Self::NvencH264 => "Primary display, 1920×1080 at 30 fps, H.264 (NVENC).",
            Self::SoftwareAv1 => "Primary display, 640×360 at 30 fps, AV1 (software).",
        }
    }

    /// Short name, for logs.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::NvencH264 => "nvenc-h264",
            Self::SoftwareAv1 => "rav1e-av1",
        }
    }

    /// The canvas the converter draws on and the encoder reads.
    #[must_use]
    pub const fn canvas(self) -> CanvasFormat {
        let (width, height) = self.size();
        CanvasFormat {
            width,
            height,
            pixel_format: self.pixel_format(),
            color_space: ColorSpace::BT709_SDR,
        }
    }

    const fn pixel_format(self) -> PixelFormat {
        match self {
            Self::NvencH264 => PixelFormat::Nv12,
            Self::SoftwareAv1 => PixelFormat::I420,
        }
    }

    /// How the encoder's rate is controlled for the output that starts
    /// the pipeline: constant quality for a recording, as recordings always
    /// had; for a stream, NVENC's constant bitrate or rav1e's average
    /// bitrate (it has no constant-bitrate mode), at most `max_kbps`.
    #[must_use]
    pub fn rate_control(self, rate: ProgramRate) -> RateControlMode {
        match (self, rate) {
            (Self::NvencH264, ProgramRate::Recording) => RateControlMode::ConstantQuality {
                quality: NVENC_QUALITY,
            },
            (Self::SoftwareAv1, ProgramRate::Recording) => RateControlMode::ConstantQuality {
                quality: RAV1E_QUALITY,
            },
            (Self::NvencH264, ProgramRate::Stream { max_kbps }) => {
                RateControlMode::ConstantBitrate {
                    bitrate_kbps: max_kbps
                        .map_or(NVENC_STREAM_KBPS, |max| max.min(NVENC_STREAM_KBPS)),
                    buffer_ms: STREAM_BUFFER_MS,
                }
            }
            (Self::SoftwareAv1, ProgramRate::Stream { max_kbps }) => {
                let kbps = max_kbps.map_or(RAV1E_STREAM_KBPS, |max| max.min(RAV1E_STREAM_KBPS));
                RateControlMode::VariableBitrate {
                    average_kbps: kbps,
                    max_kbps: kbps,
                }
            }
        }
    }

    /// The encoder backend and its settings for `rate`.
    #[must_use]
    pub fn encoder(self, rate: ProgramRate) -> (BackendId, VideoEncoderConfig) {
        let rate_control = self.rate_control(rate);
        let (backend, codec, preset) = match self {
            Self::NvencH264 => (NVENC_BACKEND_ID, VideoCodec::H264, QualityPreset::Balanced),
            Self::SoftwareAv1 => (RAV1E_BACKEND_ID, VideoCodec::Av1, QualityPreset::UltraFast),
        };
        let canvas = self.canvas();
        let config = VideoEncoderConfig {
            codec,
            input_pixel_format: canvas.pixel_format,
            width: canvas.width,
            height: canvas.height,
            frame_rate: FRAME_RATE,
            color_space: canvas.color_space,
            rate_control,
            gop: GopConfig {
                keyframe_interval_frames: KEYFRAME_INTERVAL,
                max_b_frames: 0,
                scene_cut_detection: false,
            },
            preset,
            latency: LatencyMode::LowLatency,
        };
        (BackendId::new(backend), config)
    }
}

/// How the encoder delimits NAL units: NVENC writes 4-byte lengths and
/// an `avcC` that says so. AV1 has no NAL units: its OBUs carry their own
/// sizes and the value is not read.
const NAL_FRAMING: NalFraming = NalFraming::LengthPrefixed;

/// The program plan of `source` along `path`, its encoder suited to
/// `rate`: a constant 30 fps canvas whose packets go to the recording's
/// fragmented MP4 and to the stream.
#[must_use]
pub fn plan(
    path: VideoPath,
    rate: ProgramRate,
    source: VideoCaptureSourceDescriptor,
) -> ProgramPlan {
    let (encoder_backend, encoder) = path.encoder(rate);
    ProgramPlan {
        source,
        capture: VideoCaptureConfig {
            frame_rate: FRAME_RATE,
            frame_queue_capacity: CAPTURE_QUEUE,
            ..VideoCaptureConfig::default()
        },
        encoder_backend,
        encoder,
        repeat_after: Some(DEFAULT_REPEAT_AFTER),
        nal_framing: NAL_FRAMING,
        packet_queue_capacity: PACKET_QUEUE,
        drain_timeout: DRAIN_TIMEOUT,
    }
}

/// Frames lost on the way while the recording ran: dropped at the capture
/// queue, and, when the pipeline stopped with the recording, frames that
/// arrived after their canvas slot, were skipped by a busy encoder, or
/// canvas slots left empty because the encoder was behind (the file holds
/// the previous picture longer there, below the canvas rate). Frames
/// superseded by a newer one in the same slot, or arriving after an
/// earlier frame of their slot was presented on arrival, are not lost: the
/// screen changed faster than the canvas rate. A recording that stopped
/// while a stream kept the pipeline running counts the capture's drops
/// only: the canvas and encoder count for the whole pipeline when it ends.
#[must_use]
pub fn lost_frames(report: &ProgramRecordingReport) -> u64 {
    let pipeline = report.pipeline.as_ref().map_or(0, |pipeline| {
        let pacing = &pipeline.canvas.pacing;
        pacing
            .frames_late
            .saturating_sub(pacing.frames_late_same_slot)
            .saturating_add(pacing.slots_skipped)
            .saturating_add(pipeline.encode.frames_skipped_busy)
    });
    report.capture_dropped.saturating_add(pipeline)
}

/// What the stopped recording `report` left in `path`, `on_disk` bytes
/// long when the muxer could not say.
#[must_use]
pub fn recorded_file(
    path: PathBuf,
    report: &ProgramRecordingReport,
    on_disk: Option<u64>,
) -> RecordedFile {
    let summary = match &report.mux.exit {
        MuxLoopExit::Finished(summary) => Some(*summary),
        MuxLoopExit::Cancelled(summary) => *summary,
        MuxLoopExit::Failed(_) => None,
    };
    RecordedFile {
        path,
        recorded: report.recorded,
        bytes: summary.map_or(on_disk.unwrap_or(0), |summary| summary.bytes_written),
        frames: summary.map_or(report.mux.packets_written, |summary| summary.samples),
        dropped: lost_frames(report),
        complete: report.state == RecordingState::Stopped,
    }
}

/// The launch error for a file or journal that could not be created. A
/// name that is taken moves the recorder to the next one.
#[must_use]
pub fn create_failure(error: &io::Error) -> LaunchError {
    let sentence = match error.kind() {
        io::ErrorKind::AlreadyExists => return LaunchError::FileExists,
        io::ErrorKind::PermissionDenied => WRITE_DENIED,
        io::ErrorKind::StorageFull => DISK_FULL,
        _ => CREATE_FAILED,
    };
    LaunchError::Failed(sentence.into())
}

/// The sentence for a pipeline that did not start. The error itself may
/// carry device and source names, so it is not shown.
#[must_use]
pub fn start_failure(error: &RecordingError) -> &'static str {
    match error {
        RecordingError::Capture(_) => CAPTURE_FAILED,
        RecordingError::Encoder(_) => ENCODER_FAILED,
        RecordingError::Mux(_) => MUX_FAILED,
        RecordingError::Thread(_) => THREAD_FAILED,
        RecordingError::InvalidPlan(_)
        | RecordingError::Lifecycle(_)
        | RecordingError::Audio(_) => PLAN_INVALID,
    }
}

/// The sentence for a recording that did not start on the program
/// pipeline.
#[must_use]
pub fn output_failure(error: &OutputError) -> String {
    match error {
        OutputError::Unavailable(reason) | OutputError::Launch(reason) => reason.clone(),
        OutputError::Recording(error) => start_failure(error).to_owned(),
        OutputError::AlreadyRecording => ALREADY_RECORDING.to_owned(),
        OutputError::PipelineEnded => THREAD_FAILED.to_owned(),
        OutputError::NotRecording
        | OutputError::AlreadyStreaming
        | OutputError::NotStreaming
        | OutputError::Streaming(_)
        | OutputError::Retry(_) => PLAN_INVALID.to_owned(),
    }
}

/// Which stage `error` comes from, for logs.
#[must_use]
pub fn failed_stage(error: &RecordingError) -> &'static str {
    match error {
        RecordingError::Capture(_) => "capture",
        RecordingError::Encoder(_) => "encoder",
        RecordingError::Mux(_) => "muxer",
        RecordingError::Thread(_) => "thread",
        RecordingError::InvalidPlan(_) => "plan",
        RecordingError::Lifecycle(_) => "lifecycle",
        RecordingError::Audio(_) => "audio",
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::capture::{
        CaptureError, CaptureSourceId, VideoCaptureMetricsSnapshot, VideoSourceKind,
    };
    use openrecord_application::ports::muxing::{MuxError, MuxSummary};
    use openrecord_application::services::canvas_loop::{
        CanvasLoopExit, CanvasLoopReport, PacingStats,
    };
    use openrecord_application::services::encode_loop::{
        EncodeLoopExit, EncodeLoopReport, LatencyHistogram,
    };
    use std::path::Path;
    use std::sync::Arc;

    use openrecord_application::ports::recorder::{
        LaunchedRecording, LocalTime, Recorder, RecorderStatus, RecordingFolder, RecordingLauncher,
    };
    use openrecord_application::ports::recordings_folder::FolderProblem;
    use openrecord_application::services::mux_loop::{DurabilityStats, MuxLoopReport};
    use openrecord_application::services::program_output::{FanOutReport, PipelineReport};
    use openrecord_application::services::recorder::RecorderService;

    use super::*;

    /// The status line's budget for fixed texts (see the UI's
    /// `controls.rs`).
    const STATUS_BUDGET: usize = 58;

    fn display() -> VideoCaptureSourceDescriptor {
        VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new("windows.display:test"),
            kind: VideoSourceKind::Display,
            display_name: "Test display".into(),
            native_resolution: Some((3440, 1440)),
            max_frame_rate: None,
            supports_hdr: false,
            has_audio: false,
        }
    }

    fn pipeline() -> PipelineReport {
        PipelineReport {
            capture_stopped: true,
            capture: VideoCaptureMetricsSnapshot {
                frames_delivered: 140,
                frames_dropped: 2,
                ..VideoCaptureMetricsSnapshot::default()
            },
            events: Vec::new(),
            canvas: CanvasLoopReport {
                pacing: PacingStats {
                    frames_in: 140,
                    frames_presented: 120,
                    frames_superseded: 15,
                    frames_late: 5,
                    frames_late_same_slot: 2,
                    repeats: 30,
                    slots_skipped: 4,
                },
                exit: CanvasLoopExit::InputClosed,
            },
            encode: EncodeLoopReport {
                frames_encoded: 150,
                frames_skipped_busy: 1,
                packets_forwarded: 150,
                feed_to_packet: LatencyHistogram::default(),
                frames_over_budget: 2,
                exit: EncodeLoopExit::InputClosed,
            },
            fanout: FanOutReport {
                packets: 150,
                streamed: 0,
                recorded: 150,
                cancelled: false,
            },
            keyframe_requests: 1,
        }
    }

    fn report(state: RecordingState, exit: MuxLoopExit) -> ProgramRecordingReport {
        ProgramRecordingReport {
            state,
            recorded: Duration::from_secs(5),
            mux: MuxLoopReport {
                packets_written: 150,
                durability: DurabilityStats::default(),
                exit,
            },
            joined_after: 0,
            sent: 150,
            capture_dropped: 2,
            pipeline: Some(pipeline()),
        }
    }

    const SUMMARY: MuxSummary = MuxSummary {
        bytes_written: 123_456,
        fragments: 3,
        samples: 150,
        duration: Duration::from_secs(5),
    };

    #[test]
    fn nvenc_is_chosen_when_it_offers_h264() {
        assert_eq!(VideoPath::choose(true), VideoPath::NvencH264);
        assert_eq!(VideoPath::choose(false), VideoPath::SoftwareAv1);
    }

    #[test]
    fn each_path_reads_the_canvas_its_converter_draws() {
        for path in [VideoPath::NvencH264, VideoPath::SoftwareAv1] {
            let canvas = path.canvas();
            let (_, encoder) = path.encoder(ProgramRate::Recording);
            assert_eq!((encoder.width, encoder.height), path.size());
            assert_eq!(encoder.input_pixel_format, canvas.pixel_format);
            assert_eq!(encoder.color_space, canvas.color_space);
            assert_eq!(encoder.frame_rate, FRAME_RATE);
            assert_eq!(encoder.gop.max_b_frames, 0);
        }
        let (backend, nvenc) = VideoPath::NvencH264.encoder(ProgramRate::Recording);
        assert_eq!(backend.as_str(), NVENC_BACKEND_ID);
        assert_eq!(nvenc.codec, VideoCodec::H264);
        assert_eq!((nvenc.width, nvenc.height), (1920, 1080));
        assert_eq!(nvenc.input_pixel_format, PixelFormat::Nv12);
        let (backend, rav1e) = VideoPath::SoftwareAv1.encoder(ProgramRate::Recording);
        assert_eq!(backend.as_str(), RAV1E_BACKEND_ID);
        assert_eq!(rav1e.codec, VideoCodec::Av1);
        assert_eq!(rav1e.input_pixel_format, PixelFormat::I420);
    }

    #[test]
    fn the_plan_paces_the_canvas_and_frames_nal_units_as_nvenc_does() {
        let plan = plan(VideoPath::NvencH264, ProgramRate::Recording, display());
        assert_eq!(plan.repeat_after, Some(DEFAULT_REPEAT_AFTER));
        assert_eq!(plan.capture.frame_rate, FRAME_RATE);
        assert_eq!(plan.source.id.as_str(), "windows.display:test");
        assert_eq!(plan.nal_framing, NalFraming::LengthPrefixed);
        assert_eq!(plan.packet_queue_capacity, PACKET_QUEUE);
        assert_eq!(plan.drain_timeout, DRAIN_TIMEOUT);
    }

    #[test]
    fn a_recording_keeps_constant_quality_and_a_stream_gets_a_bounded_bitrate() {
        let quality = |path: VideoPath| path.encoder(ProgramRate::Recording).1.rate_control;
        assert_eq!(
            quality(VideoPath::NvencH264),
            RateControlMode::ConstantQuality { quality: 23 }
        );
        assert_eq!(
            quality(VideoPath::SoftwareAv1),
            RateControlMode::ConstantQuality { quality: 40 }
        );
        let stream = |path: VideoPath, max_kbps| {
            path.encoder(ProgramRate::Stream { max_kbps })
                .1
                .rate_control
        };
        assert_eq!(
            stream(VideoPath::NvencH264, None),
            RateControlMode::ConstantBitrate {
                bitrate_kbps: 6_000,
                buffer_ms: 1_000
            }
        );
        // A platform documenting less lowers it; more does not raise it.
        assert_eq!(
            stream(VideoPath::NvencH264, Some(4_500)),
            RateControlMode::ConstantBitrate {
                bitrate_kbps: 4_500,
                buffer_ms: 1_000
            }
        );
        assert_eq!(
            stream(VideoPath::NvencH264, Some(50_000)),
            RateControlMode::ConstantBitrate {
                bitrate_kbps: 6_000,
                buffer_ms: 1_000
            }
        );
        // rav1e refuses constant bitrate: a capped average instead.
        assert_eq!(
            stream(VideoPath::SoftwareAv1, Some(800)),
            RateControlMode::VariableBitrate {
                average_kbps: 800,
                max_kbps: 800
            }
        );
        assert_eq!(
            stream(VideoPath::SoftwareAv1, None),
            RateControlMode::VariableBitrate {
                average_kbps: 1_000,
                max_kbps: 1_000
            }
        );
    }

    /// The software path's stream settings are the ones Go Live opens
    /// rav1e with when no NVIDIA GPU is found: it must take them, encode
    /// with them, and give the stream its `av1C` record.
    #[test]
    fn rav1e_takes_and_encodes_with_the_stream_settings() {
        use openrecord_application::ports::encoding::VideoEncoder;
        use openrecord_encoding::Rav1eVideoEncoder;
        use openrecord_media_core::VideoFrame;

        let (backend, config) = VideoPath::SoftwareAv1.encoder(ProgramRate::Stream {
            max_kbps: Some(800),
        });
        assert_eq!(backend.as_str(), RAV1E_BACKEND_ID);
        let mut encoder =
            Rav1eVideoEncoder::new(config.clone()).expect("rav1e takes the stream's settings");
        assert!(encoder
            .codec_config()
            .is_some_and(|record| !record.is_empty()));
        let (width, height) = VideoPath::SoftwareAv1.size();
        let (w, h) = (width as usize, height as usize);
        let mut packets = Vec::new();
        for index in 0..3_i64 {
            let shift = usize::try_from(index).unwrap() * 5;
            let mut data: Vec<u8> = (0..w * h)
                .map(|at| u8::try_from((at % w + at / w + shift) % 200 + 16).unwrap())
                .collect();
            data.resize(w * h * 3 / 2, 128);
            let frame = VideoFrame::Cpu {
                format: PixelFormat::I420,
                width,
                height,
                stride: width,
                data: Arc::from(data.into_boxed_slice()),
                color_space: config.color_space,
                pts: FRAME_RATE.pts(index),
            };
            encoder.feed(&frame).expect("a frame is encoded");
            encoder.drain(&mut packets).expect("packets are drained");
        }
        encoder.flush(&mut packets).expect("the encoder flushes");
        assert_eq!(packets.len(), 3, "one packet per frame");
        assert!(packets[0].is_keyframe, "the stream starts on a keyframe");
        assert!(packets.iter().all(|packet| !packet.data.is_empty()));
    }

    #[test]
    fn setup_sentences_name_the_encoder_and_fit_the_status_line() {
        assert!(VideoPath::NvencH264.setup().contains("H.264 (NVENC)"));
        assert!(VideoPath::SoftwareAv1.setup().contains("AV1 (software)"));
        // Shown as they are: the setup, or why nothing can be recorded.
        for text in [
            VideoPath::NvencH264.setup(),
            VideoPath::SoftwareAv1.setup(),
            CAPTURE_UNSUPPORTED,
        ] {
            assert!(text.chars().count() <= STATUS_BUDGET, "{text:?}");
        }
    }

    /// How a fake launch ends.
    #[derive(Debug, Clone, Copy)]
    enum Outcome {
        Refused(&'static str),
        NameTaken,
        StopFails,
        Incomplete,
    }

    struct FakeLauncher(Outcome);

    impl RecordingLauncher for FakeLauncher {
        fn setup(&self) -> Result<String, String> {
            Ok(VideoPath::NvencH264.setup().to_owned())
        }

        fn launch(&self, _path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
            match self.0 {
                Outcome::Refused(sentence) => Err(LaunchError::Failed(sentence.to_owned())),
                Outcome::NameTaken => Err(LaunchError::FileExists),
                outcome => Ok(Box::new(FakeRun(outcome))),
            }
        }
    }

    struct FakeRun(Outcome);

    impl LaunchedRecording for FakeRun {
        fn recorded(&self) -> Duration {
            Duration::ZERO
        }

        fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
            if matches!(self.0, Outcome::StopFails) {
                return Err(STOP_FAILED.to_owned());
            }
            Ok(RecordedFile {
                path: PathBuf::from("clip.mp4"),
                recorded: Duration::ZERO,
                bytes: 0,
                frames: 0,
                dropped: 0,
                complete: false,
            })
        }
    }

    struct FakeFolder(Result<PathBuf, String>);

    impl RecordingFolder for FakeFolder {
        fn directory(&self) -> Result<PathBuf, String> {
            self.0.clone()
        }

        fn local_time(&self) -> LocalTime {
            LocalTime {
                year: 2026,
                month: 12,
                day: 13,
                hour: 14,
                minute: 5,
                second: 9,
            }
        }
    }

    /// What the status line says after a start, and a stop if one runs.
    fn problem(outcome: Outcome, folder: Result<PathBuf, String>) -> String {
        let recorder = RecorderService::new(
            Arc::new(FakeLauncher(outcome)),
            Arc::new(FakeFolder(folder)),
        );
        if recorder.start().is_ok() {
            let _ = recorder.stop();
        }
        let RecorderStatus::Ready {
            problem: Some(problem),
            ..
        } = recorder.status()
        else {
            panic!("no problem shown for {outcome:?}");
        };
        problem
    }

    #[test]
    fn every_failure_fits_the_status_line_as_the_recorder_shows_it() {
        let folder = || Ok(PathBuf::from("Open Record"));
        let mut shown: Vec<String> = LAUNCH_FAILURES
            .iter()
            .map(|sentence| problem(Outcome::Refused(sentence), folder()))
            .collect();
        let folder_problems = [
            FolderProblem::NoFolder,
            FolderProblem::SettingUnreadable,
            FolderProblem::Unavailable,
            FolderProblem::NotAFolder,
            FolderProblem::Denied,
            FolderProblem::ReadOnly,
            FolderProblem::Full,
            FolderProblem::NotMade,
            FolderProblem::NotWritable,
        ];
        for folder_problem in folder_problems {
            shown.push(problem(Outcome::NameTaken, Err(folder_problem.to_string())));
        }
        shown.push(problem(Outcome::NameTaken, folder()));
        shown.push(problem(Outcome::StopFails, folder()));
        shown.push(problem(Outcome::Incomplete, folder()));
        assert_eq!(
            shown.len(),
            LAUNCH_FAILURES.len() + folder_problems.len() + 3
        );
        for text in &shown {
            assert!(
                text.chars().count() <= STATUS_BUDGET,
                "{text:?} is longer than {STATUS_BUDGET} characters"
            );
        }
        // The launch sentences are shown after the recorder's prefix.
        assert!(shown[0].ends_with(NO_DISPLAY), "{}", shown[0]);
    }

    #[test]
    fn a_clean_stop_reports_the_muxers_counts_and_the_lost_frames() {
        let file = recorded_file(
            PathBuf::from("clip.mp4"),
            &report(RecordingState::Stopped, MuxLoopExit::Finished(SUMMARY)),
            Some(1),
        );
        assert_eq!(file.path, PathBuf::from("clip.mp4"));
        assert_eq!(file.recorded, Duration::from_secs(5));
        assert_eq!(file.bytes, 123_456);
        assert_eq!(file.frames, 150);
        // 2 at the queue, 3 late, 4 empty canvas slots, 1 skipped by the
        // encoder; the 17 superseded frames are not lost.
        assert_eq!(file.dropped, 10);
        assert!(file.complete);
    }

    #[test]
    fn a_recording_stopped_while_streaming_counts_the_capture_drops_only() {
        let mut detached = report(RecordingState::Stopped, MuxLoopExit::Finished(SUMMARY));
        detached.pipeline = None;
        let file = recorded_file(PathBuf::from("clip.mp4"), &detached, None);
        assert_eq!(file.dropped, 2);
        assert!(file.complete);
    }

    #[test]
    fn output_failures_are_launch_sentences() {
        assert_eq!(
            output_failure(&OutputError::Launch(NO_DISPLAY.into())),
            NO_DISPLAY
        );
        assert_eq!(
            output_failure(&OutputError::Unavailable(CAPTURE_UNSUPPORTED.into())),
            CAPTURE_UNSUPPORTED
        );
        assert_eq!(
            output_failure(&OutputError::AlreadyRecording),
            ALREADY_RECORDING
        );
        let refused =
            OutputError::Recording(RecordingError::Mux(MuxError::InvalidPacket("test".into())));
        assert_eq!(output_failure(&refused), MUX_FAILED);
        assert_eq!(output_failure(&OutputError::PipelineEnded), THREAD_FAILED);
    }

    #[test]
    fn a_failed_muxer_falls_back_to_the_file_on_disk() {
        let failed = report(
            RecordingState::Failed,
            MuxLoopExit::Failed(MuxError::InvalidPacket("test".into())),
        );
        let file = recorded_file(PathBuf::from("clip.mp4"), &failed, Some(4_096));
        assert_eq!(file.bytes, 4_096);
        assert_eq!(file.frames, 150);
        assert!(!file.complete);

        let cancelled = report(RecordingState::Failed, MuxLoopExit::Cancelled(None));
        let file = recorded_file(PathBuf::from("clip.mp4"), &cancelled, None);
        assert_eq!(file.bytes, 0);
        assert!(!file.complete);
    }

    #[test]
    fn a_taken_name_is_not_a_failure() {
        let taken = io::Error::from(io::ErrorKind::AlreadyExists);
        assert_eq!(create_failure(&taken), LaunchError::FileExists);
        let denied = io::Error::from(io::ErrorKind::PermissionDenied);
        assert!(matches!(create_failure(&denied), LaunchError::Failed(_)));
        let full = io::Error::from(io::ErrorKind::StorageFull);
        assert_eq!(create_failure(&full), LaunchError::Failed(DISK_FULL.into()));
    }

    #[test]
    fn start_failures_name_the_stage_without_the_error_text() {
        let error = RecordingError::Capture(CaptureError::InitializationFailed(
            r"\\.\DISPLAY1 (primary)".into(),
        ));
        assert_eq!(start_failure(&error), CAPTURE_FAILED);
        assert!(!start_failure(&error).contains("DISPLAY"));
        assert_eq!(failed_stage(&error), "capture");
        let error = RecordingError::Thread("spawn".into());
        assert_eq!(failed_stage(&error), "thread");
        assert_eq!(start_failure(&error), THREAD_FAILED);
    }
}
