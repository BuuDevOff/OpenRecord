//! How a recording or a stream performed, for the project's benchmarks
//! (ADR-0368), sent with a consent of its own only, apart from that of the
//! crash and error reports.
//!
//! A [`PerformanceReport`] holds the computer's parts, the video settings
//! and numbers. Nothing in it names the user, the computer, the run, a
//! file, a channel or what was recorded, and a figure nobody measured is
//! absent.

use std::time::Duration;

use openrecord_media_core::FrameRate;

use super::encoding::{BackendId, RateControlMode, VideoCodec, VideoEncoderConfig};
use super::fault_reports::NotReceived;
use super::resources::FrameDrops;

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
        }
    }
}

/// The parts of the computer that matter to a benchmark.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Machine {
    /// The processor's name.
    pub cpu: Option<String>,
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
}

/// Something read at each sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Gauge {
    /// Open Record's part of all the processor's cores, in percent.
    Cpu,
    /// The whole computer's, in percent.
    SystemCpu,
    /// Memory Open Record committed, in MiB.
    Memory,
    /// Memory Open Record holds in the computer's own, in MiB.
    Resident,
    /// The busiest engine of the graphics card, for Open Record, in percent.
    Gpu,
    /// The same for the whole computer, in percent.
    SystemGpu,
    /// Open Record's part of the 3D engine, in percent.
    GpuThreeD,
    /// Of the copy engine, in percent.
    GpuCopy,
    /// Of the video encoder, in percent.
    GpuEncode,
    /// Of the video decoder, in percent.
    GpuDecode,
    /// Video memory Open Record uses, in MiB.
    VideoMemory,
    /// What the stream destinations are sent together, in kbit/s.
    Upload,
}

/// The average, 95th percentile and peak of a [`Gauge`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Spread {
    /// The mean of the samples.
    pub average: f64,
    /// The 95th percentile.
    pub p95: f64,
    /// The largest sample.
    pub peak: f64,
}

/// Something timed for each frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Timing {
    /// Laying out and composing the picture.
    Compose,
    /// From the capture to the composed picture.
    CaptureToOutput,
    /// From the encoder's input to its packet.
    Encode,
}

/// The percentiles of a [`Timing`], each an upper bound of its bucket;
/// `None` when slower than every bound.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Percentiles {
    /// The median.
    pub p50: Option<Duration>,
    /// The 95th percentile.
    pub p95: Option<Duration>,
    /// The 99th percentile.
    pub p99: Option<Duration>,
}

/// One recording or stream, or the part of it that kept the same settings.
#[derive(Debug, Clone, PartialEq)]
pub struct PerformanceReport {
    /// The computer.
    pub machine: Machine,
    /// The first video encoded, the program's when it is.
    pub video: EncodedVideo,
    /// How many videos were encoded at once, that one included.
    pub encodes: usize,
    /// Whether it was recorded.
    pub recording: bool,
    /// Whether it was streamed.
    pub streaming: bool,
    /// How many destinations it was streamed to.
    pub destinations: usize,
    /// The time measured.
    pub lasted: Duration,
    /// How many samples the gauges come from.
    pub samples: usize,
    /// What was read, measured gauges only.
    pub gauges: Vec<(Gauge, Spread)>,
    /// What was timed, measured timings only.
    pub timings: Vec<(Timing, Percentiles)>,
    /// Frames the encoders took; `None` when none was timed.
    pub frames: Option<u64>,
    /// Frames lost, by stage.
    pub drops: FrameDrops,
    /// Blocks of sound a source did not deliver in time.
    pub audio_gaps: u64,
}

/// Sends performance reports.
pub trait PerformanceReports: Send + Sync {
    /// Send `report`. Blocks: call it off the UI thread.
    ///
    /// # Errors
    ///
    /// See [`NotReceived`].
    fn send(&self, report: &PerformanceReport) -> Result<(), NotReceived>;
}
