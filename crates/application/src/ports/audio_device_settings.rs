//! What Settings > Audio shows about the audio devices (TASK.md 6.10b):
//! each input's device state, the buffer sizes it may be given, the
//! latency of its path to the monitor, and what the feedback guard
//! refused to monitor (ADR-0113).
//!
//! The report is built from what already exists: the engine's source
//! status (the hotplug state machine of ADR-0019) and the endpoint list
//! give the state ([`input_device_state`]); the range an endpoint
//! reports gives the buffer choice ([`buffer_choice`]); the latency
//! planner gives [`PathLatency`] and the feedback guard
//! [`MutedMonitorFeed`]. Nothing here opens a device.
//!
//! A buffer size chosen here is a setting: applying it to a running
//! stream is the adapter's business.

use std::time::Duration;

use thiserror::Error;

pub mod buffer_sizes;

use crate::ports::audio::{
    AudioDeviceError, BufferSize, BufferSizeError, BufferSizeRange, EndpointState,
};
use crate::ports::audio_engine::{SourceKey, SourceStatus};
use crate::services::audio_plan::monitoring::{
    validate_buffer_size, BufferRole, MonitorError, MutedMonitorFeed, PathLatency,
};

/// The most buffer sizes offered for one device. A device that accepts
/// more (a step of a few frames over a long range) is offered evenly
/// spaced sizes, its shortest and longest, its default and the current
/// one.
pub const MAX_OFFERED_BUFFER_SIZES: usize = 8;

/// Where an input's device stands, as the user sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputDeviceState {
    /// The stream is being opened for the first time.
    Opening,
    /// The device is there and streams.
    Present,
    /// The stream was lost but the device is listed and enabled: a
    /// reopen is scheduled.
    Reconnecting,
    /// The device is no longer there (unplugged, disabled or removed):
    /// the engine waits for it to come back.
    Gone,
}

/// The state of an input from the engine's `status` of its source and
/// the `endpoint` state its device is listed with (`None` when the
/// device is not listed at all).
///
/// The engine says only that a source is reconnecting; whether its
/// device is still there decides between [`InputDeviceState::Reconnecting`]
/// and [`InputDeviceState::Gone`].
#[must_use]
pub fn input_device_state(
    status: SourceStatus,
    endpoint: Option<EndpointState>,
) -> InputDeviceState {
    match status {
        SourceStatus::Starting => InputDeviceState::Opening,
        SourceStatus::Running => InputDeviceState::Present,
        SourceStatus::Reconnecting if endpoint == Some(EndpointState::Active) => {
            InputDeviceState::Reconnecting
        }
        SourceStatus::Reconnecting => InputDeviceState::Gone,
    }
}

/// The buffer sizes a device may be given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BufferChoice {
    /// The device reports the sizes it accepts.
    Offered {
        /// The sizes offered, shortest first; at most
        /// [`MAX_OFFERED_BUFFER_SIZES`] plus the default and the current
        /// size.
        sizes: Vec<BufferSize>,
        /// The size in use, one of `sizes`.
        current: BufferSize,
        /// The device's own default, when it may be used.
        default: Option<BufferSize>,
    },
    /// No size can be chosen, for this reason.
    Refused(BufferSizeError),
}

impl BufferChoice {
    /// The index of the current size in the offered ones.
    #[must_use]
    pub fn current_index(&self) -> Option<usize> {
        match self {
            Self::Offered { sizes, current, .. } => sizes.iter().position(|size| size == current),
            Self::Refused(_) => None,
        }
    }
}

/// The buffer sizes a device with `range` may be given in `role`, with
/// `chosen` (`None` for the device's default) as the current one.
///
/// Every size [`validate_buffer_size`] accepts is offered, thinned to
/// [`MAX_OFFERED_BUFFER_SIZES`] evenly spaced ones when there are more.
/// A `chosen` size that is no longer accepted (the device changed) gives
/// way to the default, or to the shortest accepted size when the default
/// is refused too.
///
/// Refused with the reason when the device reports no range
/// ([`BufferSizeError::RangeUnknown`]), a range that cannot be used, or
/// no size that fits: an input whose shortest period is longer than
/// `engine_latency`.
#[must_use]
pub fn buffer_choice(
    range: Option<&BufferSizeRange>,
    role: BufferRole,
    chosen: Option<u32>,
    engine_latency: Duration,
) -> BufferChoice {
    let Some(range) = range else {
        return BufferChoice::Refused(BufferSizeError::RangeUnknown);
    };
    if !range.is_well_formed() {
        return BufferChoice::Refused(BufferSizeError::InvalidRange);
    }
    let fits = |frames: u32| {
        validate_buffer_size(Some(range), role, Some(frames), engine_latency)
            .ok()
            .flatten()
    };
    let step = range.step_frames;
    let count = (range.max_frames - range.min_frames) / step + 1;
    // Sizes grow with `k`, so the accepted ones are a prefix: find its
    // end by halving, without walking a range of many small steps.
    let (mut accepted, mut refused) = (0_u32, count);
    while accepted < refused {
        let middle = accepted + (refused - accepted) / 2;
        if fits(range.min_frames + middle * step).is_some() {
            accepted = middle + 1;
        } else {
            refused = middle;
        }
    }
    if accepted == 0 {
        let reason =
            validate_buffer_size(Some(range), role, Some(range.min_frames), engine_latency)
                .err()
                .unwrap_or(BufferSizeError::InvalidRange);
        return BufferChoice::Refused(reason);
    }
    let last = accepted - 1;
    let size = |k: u32| BufferSize {
        frames: range.min_frames + k * step,
        sample_rate: range.sample_rate,
    };
    let mut sizes: Vec<BufferSize> =
        if usize::try_from(accepted).is_ok_and(|n| n <= MAX_OFFERED_BUFFER_SIZES) {
            (0..=last).map(size).collect()
        } else {
            let spans = u64::try_from(MAX_OFFERED_BUFFER_SIZES - 1).unwrap_or(1);
            (0..=spans)
                .map(|i| u32::try_from(i * u64::from(last) / spans).unwrap_or(last))
                .map(size)
                .collect()
        };
    let default = fits(range.default_frames);
    let current = chosen.and_then(fits).or(default).unwrap_or_else(|| size(0));
    sizes.extend(default);
    sizes.push(current);
    sizes.sort_unstable_by_key(|size| size.frames);
    sizes.dedup();
    BufferChoice::Offered {
        sizes,
        current,
        default,
    }
}

/// A device open for two inputs at two buffer sizes: it keeps one short
/// period at a time, so the second input runs at another size than the
/// one chosen for it (ADR-0296).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SharedBuffer {
    /// The size the input's stream was given.
    pub runs_at: BufferSize,
    /// The size the other input has the device open at.
    pub other: BufferSize,
}

/// One input of the routing as Settings > Audio shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputDevice {
    /// The source.
    pub source: SourceKey,
    /// Its label.
    pub label: String,
    /// Where its device stands.
    pub state: InputDeviceState,
    /// The buffer sizes its device may be given.
    pub buffer: BufferChoice,
    /// The size its stream runs at instead, when another input has the
    /// same device open at another one (ADR-0296).
    pub shared: Option<SharedBuffer>,
    /// The latency of its path to the monitor, from the latency planner;
    /// `None` when it does not reach the Monitor bus.
    pub monitor_latency: Option<PathLatency>,
}

/// Where the monitor plays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MonitorReport {
    /// The routing monitors nothing: no Monitor bus, or no device for it.
    Off,
    /// The Monitor bus plays on a device.
    On {
        /// The device's buffer; `None` when it reports no range.
        output: Option<BufferSize>,
        /// The connections into the Monitor bus the feedback guard muted,
        /// each with the sources that caused it.
        refused: Vec<MutedMonitorFeed>,
    },
    /// The monitor device cannot be used, for this reason.
    Unusable(MonitorError),
}

/// What Settings > Audio shows about the devices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDeviceReport {
    /// Every input of the routing, in its order.
    pub inputs: Vec<InputDevice>,
    /// Where the monitor plays.
    pub monitor: MonitorReport,
}

impl AudioDeviceReport {
    /// The label of `source`, when it is one of the inputs.
    #[must_use]
    pub fn label(&self, source: SourceKey) -> Option<&str> {
        self.inputs
            .iter()
            .find(|input| input.source == source)
            .map(|input| input.label.as_str())
    }
}

/// Why a buffer size was not set.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BufferChangeError {
    /// The device does not accept the size.
    #[error(transparent)]
    Refused(#[from] BufferSizeError),
    /// The input is no longer in the routing.
    #[error("this input is no longer in the audio routing")]
    UnknownInput,
    /// The devices cannot be read.
    #[error(transparent)]
    Device(#[from] AudioDeviceError),
}

/// The audio devices as Settings > Audio sees and sets them.
///
/// Both methods may list devices: call them off the UI thread.
pub trait AudioDeviceSettings: Send + Sync {
    /// The devices now.
    ///
    /// # Errors
    ///
    /// The backend's error when its devices cannot be listed.
    fn report(&self) -> Result<AudioDeviceReport, AudioDeviceError>;

    /// Whether every input streams, without listing a device: what may be
    /// asked every few seconds for as long as the mixer is open, the
    /// [`report`](Self::report) being read only when the answer is no
    /// (ADR-0427). A port that cannot tell says no.
    fn all_streaming(&self) -> bool {
        false
    }

    /// Give the device of `source` buffers of `frames` (`None` for its
    /// default), checked as [`buffer_choice`] offers them.
    ///
    /// # Errors
    ///
    /// Why the size was not set; the setting is then unchanged.
    fn set_buffer_size(
        &self,
        source: SourceKey,
        frames: Option<u32>,
    ) -> Result<Option<BufferSize>, BufferChangeError>;
}

/// No audio devices: a build or a test without an engine.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoAudioDeviceSettings;

impl NoAudioDeviceSettings {
    fn unavailable() -> AudioDeviceError {
        AudioDeviceError::Unsupported("this build reads no audio devices".into())
    }
}

impl AudioDeviceSettings for NoAudioDeviceSettings {
    fn report(&self) -> Result<AudioDeviceReport, AudioDeviceError> {
        Err(Self::unavailable())
    }

    /// There is no input to lose.
    fn all_streaming(&self) -> bool {
        true
    }

    fn set_buffer_size(
        &self,
        _: SourceKey,
        _: Option<u32>,
    ) -> Result<Option<BufferSize>, BufferChangeError> {
        Err(Self::unavailable().into())
    }
}

/// A playback device the Monitor bus may play on (ADR-0254).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaybackDevice {
    /// The endpoint's identifier, as the routing remembers it.
    pub endpoint_id: String,
    /// Its name, as the system shows it.
    pub name: String,
    /// Whether it is the default playback device now.
    pub is_default: bool,
}

/// The playback devices Settings > Audio offers the monitor. Lists the
/// active render endpoints and opens none: call it off the UI thread.
pub trait PlaybackDevices: Send + Sync {
    /// The active playback devices, in the system's order.
    ///
    /// # Errors
    ///
    /// The backend's error when its devices cannot be listed.
    fn playback_devices(&self) -> Result<Vec<PlaybackDevice>, AudioDeviceError>;
}

/// No playback devices: a build or a test without an audio backend.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoPlaybackDevices;

impl PlaybackDevices for NoPlaybackDevices {
    fn playback_devices(&self) -> Result<Vec<PlaybackDevice>, AudioDeviceError> {
        Err(NoAudioDeviceSettings::unavailable())
    }
}

#[cfg(test)]
#[path = "audio_device_settings_tests.rs"]
mod tests;
