//! Audio engine port (ADR-0019).
//!
//! The engine mixes device sources on a real-time mixer thread at a fixed
//! internal format: 48 kHz, `f32`, blocks of 480 frames (10 ms). Its
//! output blocks are stamped on the media clock (ADR-0007), so audio and
//! video share one timeline. Application services drive it with a
//! [`MixPlan`] and read its output through taps, which deliver
//! [`CapturedAudioFrame`](crate::ports::capture::CapturedAudioFrame)s on
//! a bounded channel, the input type of the existing audio encode loop.
//!
//! The plan is deliberately small today: a set of sources mixed into the
//! master bus, which feeds track 1. The routing graph (buses, tracks,
//! pre- and post-fader sends, destination mixes) extends it later
//! without renaming what is here.

use std::collections::HashSet;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use openrecord_domain::ids::AudioTrackId;
use openrecord_media_core::ChannelLayout;
use thiserror::Error;

use crate::ports::audio::{
    AudioDeviceError, AudioEndpointId, AudioEndpointInfo, AudioFlow, AudioStreamMetrics,
    EndpointSelector, StreamFormat, StreamMode,
};
use crate::ports::capture::AudioFrameReceiver;

/// Sample rate of every block the engine produces.
pub const ENGINE_SAMPLE_RATE: u32 = 48_000;

/// Frames per engine block (10 ms at 48 kHz).
pub const ENGINE_BLOCK_FRAMES: u32 = 480;

/// Most channels a meter reports.
pub const MAX_METER_CHANNELS: usize = 8;

/// Key of a source, stable across plans: a source whose key stays the
/// same keeps its stream open when a new plan is applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SourceKey(pub u64);

/// One device source of a [`MixPlan`].
#[derive(Debug, Clone, PartialEq)]
pub struct SourcePlan {
    /// Stable key.
    pub key: SourceKey,
    /// User-visible label ("Desktop Audio").
    pub label: String,
    /// Endpoint to read.
    pub endpoint: EndpointSelector,
    /// Loopback of a render endpoint or capture of an input endpoint.
    pub mode: StreamMode,
    /// Linear gain into the master bus (1.0 = unity).
    pub gain: f32,
    /// Whether the source is muted.
    pub muted: bool,
}

/// What the engine should mix.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MixPlan {
    /// Sources mixed into the master bus.
    pub sources: Vec<SourcePlan>,
}

impl MixPlan {
    /// Most sources a plan may hold.
    pub const MAX_SOURCES: usize = 64;

    /// Highest gain a source may have (+24 dB).
    pub const MAX_GAIN: f32 = 15.848_932;

    /// The default plan: desktop audio from the default render endpoint,
    /// in loopback. It opens no microphone.
    #[must_use]
    pub fn desktop_audio() -> Self {
        Self {
            sources: vec![SourcePlan {
                key: SourceKey(1),
                label: "Desktop Audio".into(),
                endpoint: EndpointSelector::Default(AudioFlow::Render),
                mode: StreamMode::Loopback,
                gain: 1.0,
                muted: false,
            }],
        }
    }

    /// Check the plan before it reaches the engine: unique keys, at most
    /// [`Self::MAX_SOURCES`], finite gains in `0..=MAX_GAIN`, and an
    /// endpoint flow that matches the mode.
    pub fn validate(&self) -> Result<(), AudioEngineError> {
        if self.sources.len() > Self::MAX_SOURCES {
            return Err(AudioEngineError::InvalidPlan(format!(
                "{} sources, at most {} are allowed",
                self.sources.len(),
                Self::MAX_SOURCES
            )));
        }
        let mut keys = HashSet::with_capacity(self.sources.len());
        for source in &self.sources {
            if !keys.insert(source.key) {
                return Err(AudioEngineError::InvalidPlan(format!(
                    "duplicate source key {}",
                    source.key.0
                )));
            }
            if !(0.0..=Self::MAX_GAIN).contains(&source.gain) {
                return Err(AudioEngineError::InvalidPlan(format!(
                    "source {} gain {} is outside 0..={}",
                    source.key.0,
                    source.gain,
                    Self::MAX_GAIN
                )));
            }
            let flow = match &source.endpoint {
                EndpointSelector::Default(flow) => *flow,
                EndpointSelector::Device(device) => device.flow,
            };
            if flow != source.mode.flow() {
                return Err(AudioEngineError::InvalidPlan(format!(
                    "source {} reads a {flow:?} endpoint in {:?} mode",
                    source.key.0, source.mode
                )));
            }
        }
        Ok(())
    }
}

/// A point of the mix that can be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TapId {
    /// The master bus.
    Master,
    /// An output track. Today only track 1 exists, fed by the master bus.
    Track(AudioTrackId),
}

impl fmt::Display for TapId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Master => f.write_str("master"),
            Self::Track(id) => write!(f, "track-{}", id.get()),
        }
    }
}

/// Options of a tap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TapConfig {
    /// Capacity of the frame channel, in engine blocks. The tap never
    /// drops a frame because this channel is full; it holds back and its
    /// lock-free ring absorbs the delay, then overflows (counted).
    pub queue_blocks: usize,
}

impl Default for TapConfig {
    fn default() -> Self {
        Self { queue_blocks: 50 }
    }
}

/// An open tap. Dropping `frames` closes it.
#[derive(Debug)]
pub struct AudioTapStream {
    /// The tapped point.
    pub tap: TapId,
    /// Sample rate of the frames ([`ENGINE_SAMPLE_RATE`]).
    pub sample_rate: u32,
    /// Channel layout of the frames.
    pub layout: ChannelLayout,
    /// One frame per engine block, interleaved `f32`, stamped in the
    /// 1/48000 time base on the media clock. Blocks lost to a tap
    /// overflow are replaced by silence so the timeline has no holes.
    pub frames: AudioFrameReceiver,
}

/// What a meter measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MeterTarget {
    /// One source, after its gain.
    Source(SourceKey),
    /// The master bus.
    Master,
}

/// Levels of one meter since the previous read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeterReading {
    /// What is measured.
    pub target: MeterTarget,
    /// Channels in use in the arrays below.
    pub channels: u8,
    /// Highest absolute sample per channel, in dBFS (negative infinity
    /// for digital silence).
    pub peak_dbfs: [f32; MAX_METER_CHANNELS],
    /// RMS level per channel, in dBFS.
    pub rms_dbfs: [f32; MAX_METER_CHANNELS],
    /// Samples at or above full scale since the previous read. The
    /// engine never clips; this only reports where an encoder would.
    pub clipped_samples: u64,
    /// Blocks measured since the previous read.
    pub blocks: u64,
}

/// Lock-free reader of the engine meters. The engine writes them on the
/// mixer thread; reading never blocks it.
pub trait AudioMeterSource: Send + Sync + fmt::Debug {
    /// Replace the content of `out` with one reading per meter. Reuse
    /// `out` between calls to avoid allocating.
    fn read(&self, out: &mut Vec<MeterReading>);
}

/// State of a source as the control thread sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceStatus {
    /// Not opened yet.
    Starting,
    /// Streaming.
    Running,
    /// Lost; a reopen is scheduled.
    Reconnecting,
}

/// Counters of one source.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceMetrics {
    /// The source.
    pub key: SourceKey,
    /// Current state.
    pub status: SourceStatus,
    /// Endpoint being read.
    pub endpoint: Option<AudioEndpointId>,
    /// Whether the endpoint was found by friendly name.
    pub matched_by_name: bool,
    /// Format of the current stream.
    pub format: Option<StreamFormat>,
    /// Backend counters of the current stream.
    pub device: AudioStreamMetrics,
    /// Packets that reached the engine, over every stream of the source.
    pub packets: u64,
    /// Frames that reached the engine.
    pub frames: u64,
    /// Frames dropped at the device thread because the ring was full.
    pub overrun_frames: u64,
    /// Blocks where a capture source had too little data (filled with
    /// silence).
    pub underrun_blocks: u64,
    /// Blocks of silence while a loopback source rendered nothing.
    pub idle_blocks: u64,
    /// Times a source re-anchored after being idle.
    pub idle_resumes: u64,
    /// Frames of silence inserted for device position jumps.
    pub gap_frames: u64,
    /// Packets flagged as a discontinuity.
    pub discontinuities: u64,
    /// Packets with an invalid timestamp.
    pub timestamp_errors: u64,
    /// Hard re-alignments (input skipped or silence inserted).
    pub resyncs: u64,
    /// Streams opened again after a loss, a default change or a format
    /// change.
    pub reopens: u64,
    /// Open attempts that failed.
    pub open_failures: u64,
    /// Drift correction of the current stream (ADR-0020).
    pub sync: SourceSyncMetrics,
}

/// How a source is kept on the media clock (ADR-0020).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SourceSyncMetrics {
    /// Whether the read rate of the current stream follows the media
    /// clock. When it does not (drift correction off and a 48 kHz
    /// device), the source is read at its nominal rate.
    pub corrected: bool,
    /// Estimated drift of the device clock against the media clock, in
    /// parts per million (positive: the device runs fast). `None` until
    /// about one second of timestamps has been seen.
    pub drift_ppm: Option<f64>,
    /// Read rate applied at the last block, relative to the nominal rate,
    /// in parts per million.
    pub correction_ppm: f64,
    /// Phase error at the last block, in microseconds: how far the audio
    /// rendered lags the capture time its pts claims (negative: ahead).
    pub phase_error_us: f64,
    /// RMS distance of the averaged device timestamps from the fitted
    /// clock line, in microseconds.
    pub fit_residual_us: Option<f64>,
    /// Blocks rendered with the read rate at its ±0.5 % limit.
    pub clamped_blocks: u64,
    /// Device timestamps left out as outliers.
    pub timing_outliers: u64,
    /// Restarts of the clock estimation window (device timeline moved).
    pub estimator_restarts: u64,
}

/// Counters of the mixer thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MixerMetrics {
    /// Blocks produced.
    pub blocks: u64,
    /// Blocks produced after their deadline (caught up back to back).
    pub late_blocks: u64,
    /// Worst lateness seen, in microseconds.
    pub max_late_us: u64,
    /// Whether the mixer thread got real-time priority.
    pub realtime: bool,
    /// Commands applied at block boundaries.
    pub commands: u64,
    /// Retired objects kept back because the return ring was full.
    pub garbage_deferred: u64,
    /// Retired objects leaked rather than freed on the mixer thread
    /// (should stay 0).
    pub garbage_leaked: u64,
}

/// Counters of one tap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TapMetrics {
    /// The tap.
    pub tap: TapId,
    /// Frames delivered on the channel.
    pub frames_delivered: u64,
    /// Blocks the mixer could not write because the tap ring was full.
    pub overflow_blocks: u64,
    /// Blocks of silence the tap inserted to cover overflows.
    pub filled_blocks: u64,
}

/// Snapshot of every engine counter.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AudioEngineMetrics {
    /// Mixer thread.
    pub mixer: MixerMetrics,
    /// One entry per source of the current plan.
    pub sources: Vec<SourceMetrics>,
    /// One entry per open tap.
    pub taps: Vec<TapMetrics>,
    /// Device events received.
    pub device_events: u64,
    /// Times device events were lost and a rescan ran instead.
    pub device_rescans: u64,
    /// Fixed latency between capture time and block time.
    pub latency: Duration,
}

/// The real-time audio engine, as application services see it.
pub trait AudioEnginePort: Send + Sync {
    /// Replace the plan. The plan is validated first; an invalid plan
    /// never reaches the mixer and the previous one keeps running.
    fn apply(&self, plan: MixPlan) -> Result<(), AudioEngineError>;

    /// Start reading a point of the mix.
    fn open_tap(&self, tap: TapId, config: TapConfig) -> Result<AudioTapStream, AudioEngineError>;

    /// Meter reader.
    fn meters(&self) -> Arc<dyn AudioMeterSource>;

    /// Counter snapshot.
    fn metrics(&self) -> AudioEngineMetrics;

    /// Endpoints of the device backend.
    fn endpoints(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError>;
}

/// Errors of the audio engine.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum AudioEngineError {
    /// The plan was rejected; the previous plan keeps running.
    #[error("invalid mix plan: {0}")]
    InvalidPlan(String),
    /// The tap does not exist in the current mix.
    #[error("unknown tap {0}")]
    UnknownTap(TapId),
    /// Too many taps are open.
    #[error("too many audio taps (at most {0})")]
    TooManyTaps(usize),
    /// The engine has stopped.
    #[error("audio engine stopped")]
    Stopped,
    /// A device error.
    #[error(transparent)]
    Device(#[from] AudioDeviceError),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::audio::{AudioEndpointId, DeviceRef};

    #[test]
    fn the_default_plan_is_desktop_audio_only() {
        let plan = MixPlan::desktop_audio();
        plan.validate().unwrap();
        assert_eq!(plan.sources.len(), 1);
        assert_eq!(plan.sources[0].mode, StreamMode::Loopback);
        assert_eq!(
            plan.sources[0].endpoint,
            EndpointSelector::Default(AudioFlow::Render)
        );
    }

    #[test]
    fn validation_rejects_bad_plans() {
        let mut plan = MixPlan::desktop_audio();
        plan.sources.push(plan.sources[0].clone());
        assert!(matches!(
            plan.validate(),
            Err(AudioEngineError::InvalidPlan(_))
        ));

        let mut plan = MixPlan::desktop_audio();
        plan.sources[0].gain = f32::NAN;
        assert!(plan.validate().is_err());
        plan.sources[0].gain = 100.0;
        assert!(plan.validate().is_err());

        let mut plan = MixPlan::desktop_audio();
        plan.sources[0].endpoint = EndpointSelector::Device(DeviceRef {
            flow: AudioFlow::Capture,
            id: AudioEndpointId::new("mic"),
            name_hint: None,
        });
        assert!(plan.validate().is_err());

        let mut plan = MixPlan::default();
        for key in 0..=MixPlan::MAX_SOURCES as u64 {
            let mut source = MixPlan::desktop_audio().sources.remove(0);
            source.key = SourceKey(key);
            plan.sources.push(source);
        }
        assert!(plan.validate().is_err());
        plan.sources.pop();
        plan.validate().unwrap();
    }

    #[test]
    fn taps_print_their_name() {
        assert_eq!(TapId::Master.to_string(), "master");
        assert_eq!(
            TapId::Track(AudioTrackId::from_raw(1)).to_string(),
            "track-1"
        );
    }
}
