//! How a recording or a stream performed, for the project's benchmarks
//! (ADR-0368, ADR-0369), sent with a consent of its own only, apart from
//! that of the crash and error reports.
//!
//! A [`PerformanceReport`] holds the computer's parts, the video settings
//! and numbers. Nothing in it names the user, the computer, the run, a
//! file, a channel or what was recorded, and what nobody measured is
//! `None`, never zero. `docs/telemetry.md` says what each field means.

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use openrecord_domain::platform::PlatformCategory;
use openrecord_domain::stream::Protocol;
use openrecord_media_core::{FrameRate, PixelFormat};

use crate::errors::ApplicationError;
use crate::services::encoder_settings::encoder_choice::CardRefusal;

use super::encoding::{
    BackendId, LatencyMode, QualityPreset, RateControlMode, RateControlModeKind, VideoCodec,
    VideoEncoderConfig,
};
use super::fault_reports::NotReceived;
use super::usage_reports::UsageReport;

/// One video being encoded: with what, and how large.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodedVideo {
    /// The encoder.
    pub backend: BackendId,
    /// Its codec.
    pub codec: VideoCodec,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Frames per second asked for.
    pub frame_rate: FrameRate,
    /// The target bitrate; `None` for a constant quality.
    pub bitrate_kbps: Option<u32>,
    /// How the bitrate is held.
    pub rate_control: RateControlModeKind,
    /// Speed against quality.
    pub preset: QualityPreset,
    /// How long the encoder may look ahead.
    pub latency: LatencyMode,
    /// The most frames between two keyframes.
    pub keyframe_frames: u32,
    /// The most B-frames in a row.
    pub b_frames: u8,
    /// What the encoder is given.
    pub pixel_format: PixelFormat,
}

impl EncodedVideo {
    /// The video `encoder` makes on `backend`.
    #[must_use]
    pub fn of(backend: &BackendId, encoder: &VideoEncoderConfig) -> Self {
        Self {
            backend: backend.clone(),
            codec: encoder.codec,
            width: encoder.width,
            height: encoder.height,
            frame_rate: encoder.frame_rate,
            bitrate_kbps: match encoder.rate_control {
                RateControlMode::ConstantBitrate { bitrate_kbps, .. } => Some(bitrate_kbps),
                RateControlMode::VariableBitrate { average_kbps, .. } => Some(average_kbps),
                RateControlMode::ConstantQuality { .. }
                | RateControlMode::ConstantQuantization { .. } => None,
            },
            rate_control: encoder.rate_control.kind(),
            preset: encoder.preset,
            latency: encoder.latency,
            keyframe_frames: encoder.gop.keyframe_interval_frames,
            b_frames: encoder.gop.max_b_frames,
            pixel_format: encoder.input_pixel_format,
        }
    }
}

/// The parts of the computer that matter to a benchmark, and the state it
/// is in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Machine {
    /// The processor's name.
    pub cpu: Option<String>,
    /// Its physical cores.
    pub cores: Option<u32>,
    /// Its logical cores.
    pub threads: Option<u32>,
    /// Memory installed, in bytes.
    pub memory_bytes: Option<u64>,
    /// The name of the graphics card the system lists first.
    pub gpu: Option<String>,
    /// That card's own memory, in bytes.
    pub gpu_memory_bytes: Option<u64>,
    /// The version of that card's driver.
    pub driver: Option<String>,
    /// How many graphics cards there are: with more than one, the first
    /// may not be the one that encoded.
    pub gpus: Option<u32>,
    /// Whether it runs on the mains; otherwise on its battery.
    pub on_mains: Option<bool>,
    /// Whether the session is shown on another computer.
    pub remote: Option<bool>,
    /// How many displays there are.
    pub displays: Option<u32>,
    /// The highest refresh rate among them, in hertz.
    pub refresh_hz: Option<u32>,
}

/// Something measured, told by a [`Spread`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Figure {
    /// Open Record's part of all the processor's cores.
    Cpu,
    /// The whole computer's.
    SystemCpu,
    /// Memory Open Record committed.
    Memory,
    /// Physical memory Open Record holds.
    Resident,
    /// Physical memory in use on the computer.
    SystemMemory,
    /// The busiest engine of the graphics card, for Open Record.
    Gpu,
    /// The same for the whole computer.
    SystemGpu,
    /// Open Record's part of the 3D engine.
    GpuThreeD,
    /// Of the copy engine.
    GpuCopy,
    /// Of the video encoder.
    GpuEncode,
    /// Of the video decoder.
    GpuDecode,
    /// Video memory Open Record uses.
    VideoMemory,
    /// System objects held open.
    Handles,
    /// Pictures given to the first encoder each second.
    Fps,
    /// What the encoders put out together.
    VideoBitrate,
    /// What the stream destinations are sent together.
    Upload,
    /// The longest queue waiting for a destination.
    StreamQueue,
    /// Laying out and composing the picture.
    Compose,
    /// From the capture to the composed picture.
    CaptureToOutput,
    /// From the capture to the preview picture.
    CaptureToPreview,
    /// From the encoder's input to its packet.
    Encode,
    /// Between two pictures given to the encoder.
    FrameInterval,
    /// How far the computer's sound is from the picture it goes with,
    /// before the encoders.
    AudioSync,
}

impl Figure {
    /// Those whose drift over a session is told.
    pub const TRENDS: [Self; 4] = [
        Self::Memory,
        Self::Resident,
        Self::VideoMemory,
        Self::Handles,
    ];

    /// Every figure, in the order they are told.
    pub const ALL: [Self; 23] = [
        Self::Cpu,
        Self::SystemCpu,
        Self::Memory,
        Self::Resident,
        Self::SystemMemory,
        Self::Gpu,
        Self::SystemGpu,
        Self::GpuThreeD,
        Self::GpuCopy,
        Self::GpuEncode,
        Self::GpuDecode,
        Self::VideoMemory,
        Self::Handles,
        Self::Fps,
        Self::VideoBitrate,
        Self::Upload,
        Self::StreamQueue,
        Self::Compose,
        Self::CaptureToOutput,
        Self::CaptureToPreview,
        Self::Encode,
        Self::FrameInterval,
        Self::AudioSync,
    ];

    /// Its name in a report.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::SystemCpu => "system_cpu",
            Self::Memory => "memory",
            Self::Resident => "resident",
            Self::SystemMemory => "system_memory",
            Self::Gpu => "gpu",
            Self::SystemGpu => "system_gpu",
            Self::GpuThreeD => "gpu_3d",
            Self::GpuCopy => "gpu_copy",
            Self::GpuEncode => "gpu_encode",
            Self::GpuDecode => "gpu_decode",
            Self::VideoMemory => "video_memory",
            Self::Handles => "handles",
            Self::Fps => "fps",
            Self::VideoBitrate => "video_bitrate",
            Self::Upload => "upload",
            Self::StreamQueue => "stream_queue",
            Self::Compose => "compose",
            Self::CaptureToOutput => "capture_to_output",
            Self::CaptureToPreview => "capture_to_preview",
            Self::Encode => "encode",
            Self::FrameInterval => "frame_interval",
            Self::AudioSync => "audio_sync",
        }
    }

    /// The unit of its values.
    #[must_use]
    pub const fn unit(self) -> &'static str {
        match self {
            Self::Cpu | Self::SystemCpu => "percent_total",
            Self::Memory | Self::Resident | Self::VideoMemory => "mib",
            Self::SystemMemory
            | Self::Gpu
            | Self::SystemGpu
            | Self::GpuThreeD
            | Self::GpuCopy
            | Self::GpuEncode
            | Self::GpuDecode => "percent",
            Self::Handles => "count",
            Self::Fps => "fps",
            Self::VideoBitrate | Self::Upload => "kbps",
            Self::StreamQueue
            | Self::Compose
            | Self::CaptureToOutput
            | Self::CaptureToPreview
            | Self::Encode
            | Self::FrameInterval
            | Self::AudioSync => "ms",
        }
    }
}

/// What the samples of a [`Figure`] come down to. A statistic the samples
/// are too few for, or that the figure's way of counting cannot give, is
/// `None`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Spread {
    /// How many samples.
    pub samples: u64,
    /// The smallest.
    pub min: Option<f64>,
    /// The mean.
    pub average: Option<f64>,
    /// The median.
    pub p50: Option<f64>,
    /// The 90th percentile.
    pub p90: Option<f64>,
    /// The 95th percentile.
    pub p95: Option<f64>,
    /// The 99th percentile.
    pub p99: Option<f64>,
    /// The 99.9th percentile.
    pub p999: Option<f64>,
    /// The largest.
    pub max: Option<f64>,
    /// The standard deviation.
    pub deviation: Option<f64>,
}

/// How a [`Figure`] moved during a session.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Trend {
    /// The first sample.
    pub first: f64,
    /// The last one.
    pub last: f64,
    /// The slope of the line through the samples, by hour; `None` for a
    /// session too short to tell.
    pub per_hour: Option<f64>,
}

/// Something counted over a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Count {
    /// Pictures the encoders took.
    FramesEncoded,
    /// Pictures given twice: nothing new came.
    FramesRepeated,
    /// Pictures replaced by a newer one of the same instant.
    FramesSuperseded,
    /// Pictures that came after their instant.
    FramesLate,
    /// Instants left without a picture.
    SlotsSkipped,
    /// Pictures the canvas could not compose or hand over.
    CompositionsFailed,
    /// Pictures a busy encoder did not take.
    EncoderSkipped,
    /// Pictures that took longer to encode than they last.
    EncoderOverBudget,
    /// Gaps of over one and a half pictures.
    Stutters,
    /// Gaps of over four pictures.
    LongStutters,
    /// Keyframes put out.
    Keyframes,
    /// Their bytes.
    KeyframeBytes,
    /// Bytes of every video packet.
    VideoBytes,
    /// Blocks of sound a source did not deliver.
    AudioGapBlocks,
    /// Audio frames dropped at a full buffer.
    AudioOverrunFrames,
    /// Blocks mixed after their deadline.
    AudioLateBlocks,
    /// Frames the destinations dropped.
    StreamFramesDropped,
    /// Bytes sent to the destinations.
    StreamBytes,
    /// Memory pages brought in.
    PageFaults,
}

impl Count {
    /// Every count, in the order they are told.
    pub const ALL: [Self; 19] = [
        Self::FramesEncoded,
        Self::FramesRepeated,
        Self::FramesSuperseded,
        Self::FramesLate,
        Self::SlotsSkipped,
        Self::CompositionsFailed,
        Self::EncoderSkipped,
        Self::EncoderOverBudget,
        Self::Stutters,
        Self::LongStutters,
        Self::Keyframes,
        Self::KeyframeBytes,
        Self::VideoBytes,
        Self::AudioGapBlocks,
        Self::AudioOverrunFrames,
        Self::AudioLateBlocks,
        Self::StreamFramesDropped,
        Self::StreamBytes,
        Self::PageFaults,
    ];

    /// Its name in a report.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::FramesEncoded => "frames_encoded",
            Self::FramesRepeated => "frames_repeated",
            Self::FramesSuperseded => "frames_superseded",
            Self::FramesLate => "frames_late",
            Self::SlotsSkipped => "slots_skipped",
            Self::CompositionsFailed => "compositions_failed",
            Self::EncoderSkipped => "encoder_skipped",
            Self::EncoderOverBudget => "encoder_over_budget",
            Self::Stutters => "stutters",
            Self::LongStutters => "long_stutters",
            Self::Keyframes => "keyframes",
            Self::KeyframeBytes => "keyframe_bytes",
            Self::VideoBytes => "video_bytes",
            Self::AudioGapBlocks => "audio_gap_blocks",
            Self::AudioOverrunFrames => "audio_overrun_frames",
            Self::AudioLateBlocks => "audio_late_blocks",
            Self::StreamFramesDropped => "stream_frames_dropped",
            Self::StreamBytes => "stream_bytes",
            Self::PageFaults => "page_faults",
        }
    }
}

/// How much the user agreed to have measured.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum StatisticsLevel {
    /// One summary for each session.
    #[default]
    Standard,
    /// The summary, with the averages of each minute.
    Advanced,
    /// Read every second, with the averages of each ten seconds; for a day.
    Diagnostic,
}

impl StatisticsLevel {
    /// Every level, the least first.
    pub const ALL: [Self; 3] = [Self::Standard, Self::Advanced, Self::Diagnostic];

    /// How often the figures are read.
    #[must_use]
    pub const fn sample_period(self) -> Duration {
        Duration::from_secs(match self {
            Self::Standard | Self::Advanced => 5,
            Self::Diagnostic => 1,
        })
    }

    /// The time one point of the timeline stands for, before any two are
    /// put together; `None` without a timeline.
    #[must_use]
    pub const fn timeline_period(self) -> Option<Duration> {
        match self {
            Self::Standard => None,
            Self::Advanced => Some(Duration::from_secs(60)),
            Self::Diagnostic => Some(Duration::from_secs(10)),
        }
    }
}

/// Why a session ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ended {
    /// Nothing is recorded or streamed any more.
    Stopped,
    /// It goes on with other encoder settings.
    Changed,
    /// It goes on: it was long enough for a report.
    Split,
    /// Open Record was closed.
    Closed,
}

/// What the scenes hold. Counts only: no name, no text, no path.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SceneCounts {
    /// Scenes of the collection.
    pub scenes: u32,
    /// Items of the scene on air, groups included.
    pub items: u32,
    /// Of those, the hidden ones.
    pub hidden: u32,
    /// Filters on those items.
    pub filters: u32,
    /// Sources of the collection, by the name of their kind in a report.
    pub sources: Vec<(&'static str, u32)>,
}

impl SceneCounts {
    /// The kinds of sources told apart, by their name in a report.
    pub const KINDS: [&'static str; 9] = [
        "display", "window", "camera", "image", "video", "browser", "text", "color", "other",
    ];
}

/// What else was on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Features {
    /// The clip buffer.
    pub clips: Option<bool>,
    /// The Instant Delay asked for; zero for none.
    pub delay: Option<Duration>,
    /// Plugins installed.
    pub plugins: Option<u32>,
}

/// One destination of a stream: how it is reached and how it went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamedTo {
    /// The protocol.
    pub protocol: Protocol,
    /// The category of the platform; `None` when it has none.
    pub platform: Option<PlatformCategory>,
    /// Bytes sent.
    pub bytes: u64,
    /// Video frames sent.
    pub frames: u64,
    /// Video frames dropped.
    pub frames_dropped: u64,
    /// Times it could not keep up.
    pub congestions: u64,
    /// Connections made again.
    pub reconnects: u64,
    /// Whether it gave up.
    pub failed: bool,
}

/// The averages of a few figures over equal periods.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Timeline {
    /// What one point stands for.
    pub every: Duration,
    /// The points of each figure, `None` where nothing was read.
    pub points: Vec<(Figure, Vec<Option<f64>>)>,
}

/// What measuring cost.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cost {
    /// Processor time of the measuring thread.
    pub cpu: Option<Duration>,
    /// Readings that came more than a period late.
    pub samples_missed: u64,
}

/// One recording or stream, or the part of it that kept the same settings.
#[derive(Debug, Clone, PartialEq)]
pub struct PerformanceReport {
    /// Drawn at random for this report alone, so that one sent twice is
    /// counted once.
    pub id: u128,
    /// What the user agreed to.
    pub level: StatisticsLevel,
    /// From the start of the program until it is ready to open its window.
    pub startup: Option<Duration>,
    /// The computer.
    pub machine: Machine,
    /// The first video encoded, the program's when it is.
    pub video: EncodedVideo,
    /// Why no graphics card encodes it, when one was looked for.
    pub card_refused: Option<CardRefusal>,
    /// How many videos were encoded at once, that one included.
    pub encodes: usize,
    /// Whether it was recorded.
    pub recording: bool,
    /// Whether it was streamed.
    pub streaming: bool,
    /// How many destinations were live at once, at most.
    pub destinations: usize,
    /// Why it ended.
    pub ended: Ended,
    /// The time measured.
    pub lasted: Duration,
    /// How many samples the figures come from.
    pub samples: usize,
    /// What the scenes hold.
    pub scene: Option<SceneCounts>,
    /// What else was on.
    pub features: Features,
    /// What was measured.
    pub figures: Vec<(Figure, Spread)>,
    /// How the memory figures moved.
    pub trends: Vec<(Figure, Trend)>,
    /// What was counted.
    pub counts: Vec<(Count, u64)>,
    /// The destinations.
    pub streams: Vec<StreamedTo>,
    /// The averages over time, when the level asks for them.
    pub timeline: Option<Timeline>,
    /// What measuring cost.
    pub cost: Cost,
}

/// Writes performance reports down and sends them.
pub trait PerformanceReports: Send + Sync {
    /// The text sent for `report`: what is shown to the user, kept until
    /// it can be sent, and sent, to the letter.
    fn written(&self, report: &PerformanceReport) -> String;

    /// The same for the usage statistics.
    fn usage_written(&self, report: &UsageReport) -> String;

    /// Send a text one of these two made. Blocks: call it off the UI
    /// thread, and never while something is recorded or streamed.
    ///
    /// # Errors
    ///
    /// See [`NotReceived`].
    fn send(&self, written: &str) -> Result<(), NotReceived>;
}

/// What the Privacy page shows and changes of the statistics, beside the
/// two consents.
pub trait StatisticsChoices: Send + Sync {
    /// The level now: the diagnostic one ends by itself.
    fn level(&self) -> StatisticsLevel;

    /// Keep `level`, from the next session on.
    ///
    /// # Errors
    ///
    /// When it cannot be kept.
    fn save_level(&self, level: StatisticsLevel) -> Result<(), ApplicationError>;

    /// The last performance summary written, to the letter, sent or still
    /// waiting; `None` when there is none.
    fn last_summary(&self) -> Option<String>;
}

/// [`StatisticsChoices`] of a build that measures nothing: the standard
/// level, in memory, and no summary.
#[derive(Debug, Default)]
pub struct InMemoryStatisticsChoices(Mutex<StatisticsLevel>);

impl StatisticsChoices for InMemoryStatisticsChoices {
    fn level(&self) -> StatisticsLevel {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn save_level(&self, level: StatisticsLevel) -> Result<(), ApplicationError> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = level;
        Ok(())
    }

    fn last_summary(&self) -> Option<String> {
        None
    }
}
