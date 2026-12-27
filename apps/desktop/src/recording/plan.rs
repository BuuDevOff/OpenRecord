//! The pure parts of the Windows launchers (ADR-0027, ADR-0072): the
//! video paths and their settings for a recording or a stream, the
//! recording plan and the program plan Go Live streams from, what a
//! stopped recording reports, and the sentences shown when something
//! fails. No call here touches the system.

use std::io;
use std::path::PathBuf;
use std::time::Duration;

use openrecord_application::ports::capture::{VideoCaptureConfig, VideoCaptureSourceDescriptor};
use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_application::ports::encoding::{
    AudioCodec, BackendId, GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec,
    VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{Codec, Container, Incompatibility};
use openrecord_application::ports::recorder::{LaunchError, RecordedFile, RecordingContainer};
use openrecord_application::ports::streaming::NalFraming;
use openrecord_application::services::mux_loop::{MuxLoopExit, SyncPolicy};
use openrecord_application::services::program_output::{ProgramPlan, ProgramRate};
use openrecord_application::services::recording::{
    RecordingError, RecordingPlan, RecordingReport, DEFAULT_REPEAT_AFTER,
};
use openrecord_domain::ids::RecordingSessionId;
use openrecord_domain::recording::RecordingState;
use openrecord_encoding::{MF_HARDWARE_BACKEND_ID, MF_SOFTWARE_BACKEND_ID, RAV1E_BACKEND_ID};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat};
use openrecord_nvenc::NVENC_BACKEND_ID;
use tracing::warn;

/// Frame rate of every recording's canvas.
pub const FRAME_RATE: FrameRate = FrameRate::FPS_30;
/// Frames between two keyframes: two seconds. Fragments end on keyframes,
/// so this is also about the most a crash can lose (ADR-0013).
pub const KEYFRAME_INTERVAL: u32 = 60;
/// Captured frames that may wait for the canvas, which takes them as they
/// come. Each one is a whole picture of the source on the graphics card,
/// so no more than a short hold-up needs.
const CAPTURE_QUEUE: usize = 4;
/// Encoded packets that may wait for the muxer.
const PACKET_QUEUE: usize = 64;
/// How long a stop waits for the pipeline to drain before cancelling it.
const DRAIN_TIMEOUT: Duration = Duration::from_secs(30);
/// H.264 constant quality (NVENC's `targetQuality`), the encoders' middle
/// ground.
const H264_QUALITY: u8 = 23;
/// rav1e constant quality, as in the live recording of `TASK.md` 8.1a.
const RAV1E_QUALITY: u8 = 40;
/// The H.264 bitrate for a stream at 1920×1080 and 30 fps, when no
/// destination's platform documents a lower limit (ADR-0072).
const H264_STREAM_KBPS: u32 = 6_000;
/// rav1e's average bitrate for a stream at 640×360 and 30 fps.
const RAV1E_STREAM_KBPS: u32 = 1_000;
/// The H.264 rate-control buffer for a stream: one second of video.
const STREAM_BUFFER_MS: u32 = 1_000;

/// Why nothing can be recorded on this Windows build.
pub const CAPTURE_UNSUPPORTED: &str = "Display capture needs a newer Windows.";
/// Why a stop failed.
pub const STOP_FAILED: &str = "A recording thread failed.";
/// Why a pause failed: before the first frame was written.
pub const PAUSE_FAILED: &str = "The recording has not started yet; try again in a moment.";
/// Why a resume failed.
pub const RESUME_FAILED: &str = "The recording could not resume.";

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
const ENCODER_FAILED: &str = openrecord_application::ports::recorder::ENCODER_NOT_STARTED;
/// The muxer did not start.
const MUX_FAILED: &str = "The file could not be written.";
/// A pipeline thread did not start.
const THREAD_FAILED: &str = "The threads could not start.";
/// The plan was refused.
const PLAN_INVALID: &str = "The settings are not valid.";
/// The file's extension is not the one of the container asked for.
pub const WRONG_EXTENSION: &str = "The name has another file type.";

/// Every sentence a launch can fail with.
#[cfg(test)]
pub const LAUNCH_FAILURES: [&str; 12] = [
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
    openrecord_application::ports::recorder::ONLY_FRAGMENTED_MP4,
    WRONG_EXTENSION,
];

/// How a recording goes from the screen to the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoPath {
    /// Capture textures, the Direct3D 11 compositor (NV12) and NVENC H.264
    /// on one NVIDIA device: no frame leaves the GPU (ADR-0017, ADR-0018).
    NvencH264,
    /// Capture textures, the Direct3D 11 compositor (NV12) and H.264
    /// through a Media Foundation encoder (ADR-0237, ADR-0324): when
    /// `hardware`, the GPU's own (AMD AMF, Intel Quick Sync and any other
    /// vendor's), which reads the textures on its card (ADR-0330);
    /// Microsoft's software one otherwise, each frame read back to the CPU.
    MediaFoundationH264 {
        /// Whether the GPU's encoder runs.
        hardware: bool,
    },
    /// Capture copied to the CPU, the CPU converter (I420) and rav1e AV1
    /// (ADR-0009, ADR-0011).
    SoftwareAv1,
}

impl VideoPath {
    /// Every path, for the tests that hold for each.
    #[cfg(test)]
    pub const ALL: [Self; 4] = [
        Self::NvencH264,
        Self::MediaFoundationH264 { hardware: true },
        Self::MediaFoundationH264 { hardware: false },
        Self::SoftwareAv1,
    ];

    /// Whether the encoder switches its rate while it runs, so Record and
    /// Go Live share it (ADR-0090): NVENC in place, Media Foundation in
    /// place or through a second session (ADR-0324), rav1e not.
    #[must_use]
    pub const fn switches_rate(self) -> bool {
        matches!(self, Self::NvencH264 | Self::MediaFoundationH264 { .. })
    }

    /// Whether the encoder takes a canvas smaller and slower than it is
    /// composed (ADR-0321): rav1e alone.
    #[must_use]
    pub const fn encodes_small(self) -> bool {
        matches!(self, Self::SoftwareAv1)
    }

    /// How the encoder delimits NAL units: NVENC writes 4-byte lengths and
    /// an `avcC` that says so, Media Foundation start codes. AV1 has no
    /// NAL units: its OBUs carry their own sizes and the value is not read.
    const fn nal_framing(self) -> NalFraming {
        match self {
            Self::MediaFoundationH264 { .. } => NalFraming::AnnexB,
            Self::NvencH264 | Self::SoftwareAv1 => NalFraming::LengthPrefixed,
        }
    }

    /// Width and height of the canvas. rav1e cannot keep 1080p in real
    /// time (`docs/benchmarks.md`), so the software AV1 path records
    /// smaller, and the software H.264 one records 720p.
    #[must_use]
    pub const fn size(self) -> (u32, u32) {
        match self {
            Self::NvencH264 | Self::MediaFoundationH264 { hardware: true } => (1920, 1080),
            Self::MediaFoundationH264 { hardware: false } => (1280, 720),
            Self::SoftwareAv1 => (640, 360),
        }
    }

    /// What a recording will capture, in one sentence for the user.
    #[must_use]
    pub const fn setup(self) -> &'static str {
        match self {
            Self::NvencH264 => "Primary display, 1920×1080 at 30 fps, H.264 (NVENC).",
            Self::MediaFoundationH264 { hardware: true } => {
                "Primary display, 1920×1080 at 30 fps, H.264 (GPU)."
            }
            Self::MediaFoundationH264 { hardware: false } => {
                "Primary display, 1280×720 at 30 fps, H.264 (software)."
            }
            Self::SoftwareAv1 => "Primary display, 640×360 at 30 fps, AV1 (software).",
        }
    }

    /// How the encoder is named to the user.
    #[must_use]
    pub const fn encoder_name(self) -> &'static str {
        match self {
            Self::NvencH264 => "H.264 (NVENC)",
            Self::MediaFoundationH264 { hardware: true } => "H.264 (GPU)",
            Self::MediaFoundationH264 { hardware: false } => "H.264 (software)",
            Self::SoftwareAv1 => "AV1 (software)",
        }
    }

    /// Short name, for logs.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::NvencH264 => "nvenc-h264",
            Self::MediaFoundationH264 { hardware: true } => "media-foundation-h264-hardware",
            Self::MediaFoundationH264 { hardware: false } => "media-foundation-h264-software",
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
            Self::NvencH264 | Self::MediaFoundationH264 { .. } => PixelFormat::Nv12,
            Self::SoftwareAv1 => PixelFormat::I420,
        }
    }

    /// The size a scene canvas of `width` × `height` is encoded at: its
    /// own in H.264; with rav1e, which keeps real time at about
    /// 640×360, the canvas's shape within as many pixels (a 9:16 canvas is
    /// encoded at 360×640), its sides even (ADR-0321).
    #[must_use]
    pub fn encoded_size(self, (width, height): (u32, u32)) -> (u32, u32) {
        if self.encodes_small() {
            within_pixels((width, height), self.size())
        } else {
            (width, height)
        }
    }

    /// The rate a scene canvas of `rate` is composed and encoded at: its
    /// own in H.264; with rav1e, one frame of every few so that at most
    /// [`FRAME_RATE`] are encoded.
    #[must_use]
    pub fn encoded_rate(self, rate: FrameRate) -> FrameRate {
        if !self.encodes_small() || !rate.is_valid() || !rate.exceeds(FRAME_RATE) {
            return rate;
        }
        let most = u64::from(FRAME_RATE.num) * u64::from(rate.den);
        let every = (u64::from(rate.num) * u64::from(FRAME_RATE.den)).div_ceil(most);
        let den = u32::try_from(u64::from(rate.den) * every).unwrap_or(u32::MAX);
        let (mut common, mut rest) = (rate.num, den);
        while rest != 0 {
            (common, rest) = (rest, common % rest);
        }
        FrameRate {
            num: rate.num / common,
            den: den / common,
        }
    }

    /// How the encoder's rate is controlled for the output that starts
    /// the pipeline: constant quality for a recording, as recordings always
    /// had; for a stream, H.264's constant bitrate or, by default, rav1e's
    /// capped average (it takes a constant bitrate too, ADR-0245), at most
    /// `max_kbps`.
    #[must_use]
    pub fn rate_control(self, rate: ProgramRate) -> RateControlMode {
        match (self, rate) {
            (Self::NvencH264 | Self::MediaFoundationH264 { .. }, ProgramRate::Recording) => {
                RateControlMode::ConstantQuality {
                    quality: H264_QUALITY,
                }
            }
            (Self::SoftwareAv1, ProgramRate::Recording) => RateControlMode::ConstantQuality {
                quality: RAV1E_QUALITY,
            },
            (
                Self::NvencH264 | Self::MediaFoundationH264 { .. },
                ProgramRate::Stream { max_kbps },
            ) => RateControlMode::ConstantBitrate {
                bitrate_kbps: max_kbps.map_or(H264_STREAM_KBPS, |max| max.min(H264_STREAM_KBPS)),
                buffer_ms: STREAM_BUFFER_MS,
            },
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
            Self::MediaFoundationH264 { hardware } => (
                if hardware {
                    MF_HARDWARE_BACKEND_ID
                } else {
                    MF_SOFTWARE_BACKEND_ID
                },
                VideoCodec::H264,
                QualityPreset::Balanced,
            ),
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

/// `width` × `height` when it has no more pixels than `most`, else its
/// shape within as many pixels, its sides even.
#[must_use]
pub fn within_pixels((width, height): (u32, u32), most: (u32, u32)) -> (u32, u32) {
    let budget = f64::from(most.0) * f64::from(most.1);
    let pixels = f64::from(width) * f64::from(height);
    if pixels <= budget {
        return (width, height);
    }
    let scale = (budget / pixels).sqrt();
    // Rounded sides of at most the canvas's: no value is cut.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let even = |side: u32| ((f64::from(side) * scale / 2.0).round().max(8.0) as u32) * 2;
    (even(width), even(height))
}

/// The plan of recording `id` of `source` along `path`: a constant 30 fps
/// canvas, fragmented MP4, every fragment synced and journaled.
#[must_use]
pub fn plan(path: VideoPath, id: u64, source: VideoCaptureSourceDescriptor) -> RecordingPlan {
    let (encoder_backend, encoder) = path.encoder(ProgramRate::Recording);
    RecordingPlan {
        id: RecordingSessionId::from_raw(id),
        // Logged by the pipeline: a fixed word, never the file name.
        title: "recording".into(),
        source,
        capture: VideoCaptureConfig {
            frame_rate: FRAME_RATE,
            frame_queue_capacity: CAPTURE_QUEUE,
            ..VideoCaptureConfig::default()
        },
        encoder_backend,
        encoder,
        repeat_after: Some(DEFAULT_REPEAT_AFTER),
        sync_policy: SyncPolicy::EveryCheckpoint,
        container: Container::FMp4,
        packet_queue_capacity: PACKET_QUEUE,
        drain_timeout: DRAIN_TIMEOUT,
    }
}

/// The program plan of `source` along `path`, its encoder suited to
/// `rate`: a constant 30 fps canvas whose packets go to the stream.
#[must_use]
pub fn program_plan(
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
        nal_framing: path.nal_framing(),
        packet_queue_capacity: PACKET_QUEUE,
        drain_timeout: DRAIN_TIMEOUT,
    }
}

/// Frames lost on the way: dropped at the capture queue, arrived after
/// their canvas slot, skipped by a busy encoder, or canvas slots left
/// empty because the encoder was behind (the file holds the previous
/// picture longer there, below the canvas rate). Frames superseded by a
/// newer one in the same slot, or arriving after an earlier frame of their
/// slot was presented on arrival, are not lost: the screen changed faster
/// than the canvas rate.
#[must_use]
pub fn lost_frames(report: &RecordingReport) -> u64 {
    let pacing = &report.canvas.pacing;
    report
        .capture
        .frames_dropped
        .saturating_add(
            pacing
                .frames_late
                .saturating_sub(pacing.frames_late_same_slot),
        )
        .saturating_add(pacing.slots_skipped)
        .saturating_add(report.encode.frames_skipped_busy)
}

/// What the stopped recording `report` left in `path`, `on_disk` bytes
/// long when the muxer could not say.
///
/// The muxer counts the samples of every track, audio packets included
/// (ADR-0074); the video frames are at most what the encoder forwarded,
/// all of them when the muxer finished.
#[must_use]
pub fn recorded_file(
    path: PathBuf,
    report: &RecordingReport,
    on_disk: Option<u64>,
) -> RecordedFile {
    let summary = match &report.mux.exit {
        MuxLoopExit::Finished(summary) => Some(*summary),
        MuxLoopExit::Cancelled(summary) => *summary,
        MuxLoopExit::Failed(_) => None,
    };
    let written = summary.map_or(report.mux.packets_written, |summary| summary.samples);
    RecordedFile {
        path,
        recorded: report.recorded,
        bytes: summary.map_or(on_disk.unwrap_or(0), |summary| summary.bytes_written),
        frames: written.min(report.encode.packets_forwarded),
        dropped: lost_frames(report),
        complete: report.state == RecordingState::Stopped,
    }
}

/// The sentence for a recording container that does not take a codec of
/// the recording (ADR-0123), such as `WebM cannot hold AAC sound.`: the
/// container and the codec by name, within the 31 characters a launch
/// failure has. The full reason, with what to use instead, is logged.
#[must_use]
pub fn container_refusal(refused: &Incompatibility) -> String {
    let container = RecordingContainer::ending_in(refused.container)
        .map_or(refused.container.name(), RecordingContainer::short_name);
    let what = match refused.codec {
        Codec::Video(_) => "video",
        Codec::Audio(_) => "sound",
    };
    format!("{container} cannot hold {} {what}.", refused.codec)
}

/// Check, before anything starts, that `container` takes a recording
/// whose picture is in `video` and whose sound tracks are in `audio`, one
/// codec per track (ADR-0123). The first codec it refuses, the picture
/// first, gives the sentence of [`container_refusal`], which names the
/// container and the codec; the full reason, with what to use instead,
/// is logged. A sound track is never dropped to make a recording fit.
///
/// # Errors
///
/// The sentence for the first codec `container` refuses.
pub fn refuse_by_name(
    container: RecordingContainer,
    video: VideoCodec,
    audio: &[AudioCodec],
) -> Result<(), String> {
    container.check(video, audio).map_err(|refused| {
        warn!(%refused, "the recording container does not take the codecs");
        container_refusal(&refused)
    })
}

/// [`refuse_by_name`] as the launch error a launcher returns.
///
/// # Errors
///
/// [`LaunchError::Failed`] with the sentence for the first codec
/// `container` refuses.
pub fn check_codecs(
    container: RecordingContainer,
    video: VideoCodec,
    audio: &[AudioCodec],
) -> Result<(), LaunchError> {
    refuse_by_name(container, video, audio).map_err(LaunchError::Failed)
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
        | RecordingError::Audio(_)
        | RecordingError::Pause(_) => PLAN_INVALID,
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
        RecordingError::Pause(_) => "pause",
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::capture::{
        CaptureError, CaptureSourceId, VideoCaptureMetricsSnapshot, VideoSourceKind,
    };
    use openrecord_application::ports::encoding::AudioCodec;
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

    fn report(state: RecordingState, exit: MuxLoopExit) -> RecordingReport {
        RecordingReport {
            state,
            recorded: Duration::from_secs(5),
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
                frames_paused: 0,
                packets_forwarded: 150,
                feed_to_packet: LatencyHistogram::default(),
                frames_over_budget: 2,
                output: openrecord_application::services::encode_loop::EncodeOutput::default(),
                exit: EncodeLoopExit::InputClosed,
            },
            mux: MuxLoopReport {
                packets_written: 150,
                durability: DurabilityStats::default(),
                exit,
            },
            audio: None,
            pauses: Vec::new(),
        }
    }

    const SUMMARY: MuxSummary = MuxSummary {
        bytes_written: 123_456,
        fragments: 3,
        samples: 150,
        duration: Duration::from_secs(5),
    };

    #[test]
    fn every_h264_path_keeps_the_canvas_and_shares_its_encoder() {
        for path in VideoPath::ALL {
            let h264 = path.encoder(ProgramRate::Recording).1.codec == VideoCodec::H264;
            assert_eq!(path.switches_rate(), h264, "{path:?}");
            assert_eq!(path.encodes_small(), !h264, "{path:?}");
            let encoded = path.encoded_size((1920, 1080));
            assert_eq!(encoded == (1920, 1080), h264, "{path:?}");
            assert!(path.setup().contains(path.encoder_name()), "{path:?}");
        }
    }

    #[test]
    fn each_path_reads_the_canvas_its_converter_draws() {
        for path in VideoPath::ALL {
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
        for (hardware, id) in [
            (true, MF_HARDWARE_BACKEND_ID),
            (false, MF_SOFTWARE_BACKEND_ID),
        ] {
            let path = VideoPath::MediaFoundationH264 { hardware };
            let (backend, encoder) = path.encoder(ProgramRate::Recording);
            assert_eq!(backend.as_str(), id);
            assert_eq!(encoder.codec, VideoCodec::H264);
            assert_eq!(encoder.input_pixel_format, PixelFormat::Nv12);
            let plan = program_plan(path, ProgramRate::Recording, display());
            assert_eq!(plan.nal_framing, NalFraming::AnnexB);
        }
        let (backend, rav1e) = VideoPath::SoftwareAv1.encoder(ProgramRate::Recording);
        assert_eq!(backend.as_str(), RAV1E_BACKEND_ID);
        assert_eq!(rav1e.codec, VideoCodec::Av1);
        assert_eq!(rav1e.input_pixel_format, PixelFormat::I420);
    }

    #[test]
    fn the_software_path_encodes_a_canvas_small_and_slow_enough_in_its_own_shape() {
        let software = VideoPath::SoftwareAv1;
        for (canvas, encoded) in [
            ((1920, 1080), (640, 360)),
            ((1080, 1920), (360, 640)),
            ((3840, 2160), (640, 360)),
            ((1080, 1080), (480, 480)),
            ((320, 180), (320, 180)),
        ] {
            assert_eq!(software.encoded_size(canvas), encoded, "{canvas:?}");
            assert_eq!(VideoPath::NvencH264.encoded_size(canvas), canvas);
        }
        let rate = |num, den| FrameRate { num, den };
        for (canvas, encoded) in [
            (rate(60, 1), rate(30, 1)),
            (rate(60_000, 1_001), rate(30_000, 1_001)),
            (rate(144, 1), rate(144, 5)),
            (rate(30, 1), rate(30, 1)),
            (rate(24, 1), rate(24, 1)),
        ] {
            assert_eq!(software.encoded_rate(canvas), encoded, "{canvas:?}");
            assert_eq!(VideoPath::NvencH264.encoded_rate(canvas), canvas);
        }
    }

    #[test]
    fn the_plan_paces_the_canvas_and_frames_nal_units_as_nvenc_does() {
        let plan = program_plan(VideoPath::NvencH264, ProgramRate::Recording, display());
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
        // rav1e streams at a capped average unless Settings say otherwise.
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
    fn the_plan_journals_every_fragment_and_keeps_the_title_neutral() {
        let plan = plan(VideoPath::NvencH264, 7, display());
        assert_eq!(plan.id, RecordingSessionId::from_raw(7));
        assert_eq!(plan.title, "recording");
        assert_eq!(plan.sync_policy, SyncPolicy::EveryCheckpoint);
        assert_eq!(plan.container, Container::FMp4);
        assert_eq!(plan.repeat_after, Some(DEFAULT_REPEAT_AFTER));
        assert_eq!(plan.capture.frame_rate, FRAME_RATE);
        assert_eq!(plan.source.id.as_str(), "windows.display:test");
    }

    #[test]
    fn setup_sentences_name_the_encoder_and_fit_the_status_line() {
        assert!(VideoPath::NvencH264.setup().contains("H.264 (NVENC)"));
        assert!(VideoPath::SoftwareAv1.setup().contains("AV1 (software)"));
        // Shown as they are: the setup, or why nothing can be recorded.
        for text in VideoPath::ALL
            .map(VideoPath::setup)
            .into_iter()
            .chain([CAPTURE_UNSUPPORTED])
        {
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
        Empty,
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
                bytes: u64::from(matches!(self.0, Outcome::Incomplete)),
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
        shown.push(problem(Outcome::Empty, folder()));
        assert_eq!(
            shown.len(),
            LAUNCH_FAILURES.len() + folder_problems.len() + 4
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
    fn audio_packets_are_not_counted_as_frames() {
        // 150 frames and 2 tracks of 235 AAC packets in the file.
        let with_audio = MuxSummary {
            samples: 150 + 2 * 235,
            ..SUMMARY
        };
        let mut finished = report(RecordingState::Stopped, MuxLoopExit::Finished(with_audio));
        finished.mux.packets_written = with_audio.samples;
        let file = recorded_file(PathBuf::from("clip.mp4"), &finished, None);
        assert_eq!(file.frames, 150);
        assert_eq!(file.bytes, 123_456);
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
    fn every_container_refusal_names_both_and_fits_the_status_line() {
        let mut refusals = 0;
        for container in RecordingContainer::ALL {
            for codec in Codec::ALL {
                let checked = match codec {
                    Codec::Video(video) => container.check(video, &[]),
                    Codec::Audio(audio) => container.check(VideoCodec::Av1, &[audio]),
                };
                let Err(refused) = checked else { continue };
                let sentence = container_refusal(&refused);
                println!("{container} + {codec}: {sentence}");
                assert!(sentence.starts_with(container.short_name()), "{sentence}");
                assert!(sentence.contains(codec.name()), "{sentence}");
                let shown = problem(Outcome::Refused(leak(sentence)), Ok("Open Record".into()));
                assert!(
                    shown.chars().count() <= STATUS_BUDGET,
                    "{shown:?} is longer than {STATUS_BUDGET} characters"
                );
                refusals += 1;
            }
        }
        // fMP4, classic MP4 and MOV: VP8, VP9, FLAC, PCM, and MOV: Opus;
        // MKV: none; WebM: H.264, HEVC, AAC, FLAC, PCM.
        assert_eq!(refusals, 18);
        let refused = RecordingContainer::WebM
            .check(VideoCodec::Av1, &[AudioCodec::Aac])
            .unwrap_err();
        assert_eq!(container_refusal(&refused), "WebM cannot hold AAC sound.");
        let refused = RecordingContainer::WebM
            .check(VideoCodec::H264, &[])
            .unwrap_err();
        assert_eq!(container_refusal(&refused), "WebM cannot hold H.264 video.");
    }

    #[test]
    fn sound_tracks_are_checked_with_the_picture_and_refused_by_name() {
        const VIDEO: [VideoCodec; 5] = [
            VideoCodec::Av1,
            VideoCodec::H264,
            VideoCodec::Hevc,
            VideoCodec::Vp8,
            VideoCodec::Vp9,
        ];
        const AUDIO: [AudioCodec; 4] = [
            AudioCodec::Aac,
            AudioCodec::Opus,
            AudioCodec::Flac,
            AudioCodec::Pcm,
        ];
        let mut sound_refused = 0;
        for container in RecordingContainer::ALL {
            for video in VIDEO {
                let picture = container.check(video, &[]);
                for first in AUDIO {
                    for second in AUDIO {
                        let tracks = [first, second];
                        let checked = check_codecs(container, video, &tracks);
                        let refused = match (picture, container.check(video, &[first])) {
                            (Err(refused), _) | (Ok(()), Err(refused)) => Some(refused),
                            (Ok(()), Ok(())) => container.check(video, &[second]).err(),
                        };
                        let Some(refused) = refused else {
                            assert_eq!(checked, Ok(()), "{container} {video:?} {tracks:?}");
                            continue;
                        };
                        let sentence = container_refusal(&refused);
                        assert_eq!(
                            checked,
                            Err(LaunchError::Failed(sentence.clone())),
                            "{container} {video:?} {tracks:?}"
                        );
                        assert!(sentence.chars().count() <= 31, "{sentence}");
                        if picture.is_ok() {
                            assert!(sentence.ends_with("sound."), "{sentence}");
                            sound_refused += 1;
                        }
                    }
                }
            }
        }
        assert!(sound_refused > 0);
        // The track the container refuses is named, wherever it comes.
        assert_eq!(
            refuse_by_name(
                RecordingContainer::WebM,
                VideoCodec::Av1,
                &[AudioCodec::Opus, AudioCodec::Aac]
            ),
            Err("WebM cannot hold AAC sound.".to_owned())
        );
        assert_eq!(
            refuse_by_name(
                RecordingContainer::FragmentedMp4,
                VideoCodec::H264,
                &[AudioCodec::Aac, AudioCodec::Flac]
            ),
            Err("MP4 cannot hold FLAC sound.".to_owned())
        );
        // The picture comes first.
        assert_eq!(
            refuse_by_name(
                RecordingContainer::WebM,
                VideoCodec::H264,
                &[AudioCodec::Aac]
            ),
            Err("WebM cannot hold H.264 video.".to_owned())
        );
        assert_eq!(
            refuse_by_name(
                RecordingContainer::Matroska,
                VideoCodec::H264,
                &[
                    AudioCodec::Aac,
                    AudioCodec::Opus,
                    AudioCodec::Flac,
                    AudioCodec::Pcm
                ]
            ),
            Ok(())
        );
    }

    /// A sentence the fake launcher can hold.
    fn leak(sentence: String) -> &'static str {
        Box::leak(sentence.into_boxed_str())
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
