//! The opt-in adaptive resource policy (`TASK.md` 13, ADR-0220).
//!
//! Off by default. Once the user turns it on, [`AdaptivePolicy`] reads the
//! load about once a second and, when the machine stays loaded, lowers
//! one thing at a time, cheapest for the user first: the preview's detail,
//! then the stream's bitrate, down to the floor the user chose. The
//! stream's bitrate is lowered only while no recording shares the
//! stream's encoder (ADR-0090), unless the user allowed the policy to
//! lower the recording too: no step ever changes a recording otherwise.
//! When the load stays low for longer, the policy raises what it lowered,
//! the last step first. Turning the policy off puts everything back at
//! once.
//!
//! [`AdaptivePolicy`] only decides: it holds no thread and no clock, so a
//! test drives it with readings. [`AdaptiveRunner`] applies its decisions
//! through [`PreviewLoadControl`] and [`StreamRateControl`], logs each
//! step with numbers only and announces it through [`AdaptiveAnnouncer`].
//! A step that could not be applied is taken back, logged and not
//! announced.
//!
//! A reading where nothing was measured is no evidence: the policy holds.
//!
//! In the running app, [`AdaptiveService`] owns the policy: it reads the
//! load about once a second on a thread of its own, keeps the user's
//! settings and leaves the steps on an [`AdaptiveBoard`] for the
//! interface to draw and announce (ADR-0266).

mod session;
#[cfg(test)]
mod tests;

pub use session::{
    AdaptiveBoard, AdaptiveLoop, AdaptiveService, AdaptiveSettingsError, AdaptiveSources,
    MonitorFactory, RunningOutputs, READING_PERIOD,
};

use std::sync::Arc;

use tracing::{info, warn};

use crate::ports::preferences::AdaptivePolicyPreferences;
use crate::ports::resources::{OutputMeters, OutputSnapshot, ResourceMonitor, ResourceSnapshot};
use crate::ports::streaming::{DestinationStatus, LinkStatus};

/// How finely the preview is drawn under the policy, finest first. The
/// preview's own setting is the finest it is ever drawn at: the policy
/// only caps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum PreviewLevel {
    /// As the user chose.
    #[default]
    Full,
    /// Three quarters of the preview's size on each side at most.
    Reduced,
    /// Half of the preview's size on each side at most.
    Lowest,
}

impl PreviewLevel {
    /// The next coarser level, or `None` at the coarsest.
    #[must_use]
    pub const fn lower(self) -> Option<Self> {
        match self {
            Self::Full => Some(Self::Reduced),
            Self::Reduced => Some(Self::Lowest),
            Self::Lowest => None,
        }
    }

    /// The next finer level, or `None` at the finest.
    #[must_use]
    pub const fn higher(self) -> Option<Self> {
        match self {
            Self::Full => None,
            Self::Reduced => Some(Self::Full),
            Self::Lowest => Some(Self::Reduced),
        }
    }
}

/// One reading of the load, from the figures that exist (ADR-0015,
/// ADR-0162). Every figure is optional; the totals are running totals,
/// and the policy looks at what they grew by since the previous reading.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LoadReading {
    /// CPU use of the whole system, in percent of all logical cores.
    pub system_cpu_percent: Option<f32>,
    /// Busiest GPU engine of the whole system, in percent.
    pub system_gpu_percent: Option<f32>,
    /// Load of the video encoder the outputs use, in percent.
    pub encoder_load_percent: Option<f32>,
    /// Frames the program pipeline lost since the outputs started.
    pub frames_lost: Option<u64>,
    /// Video frames the stream destinations dropped under congestion, over
    /// every destination.
    pub stream_frames_dropped: Option<u64>,
    /// Whether a destination is dropping frames right now.
    pub stream_congested: bool,
}

impl LoadReading {
    /// The reading made of a resource sample, an output sample and the
    /// stream destinations' statuses (empty while no stream runs).
    #[must_use]
    pub fn from_samples(
        resources: &ResourceSnapshot,
        outputs: &OutputSnapshot,
        streams: &[DestinationStatus],
    ) -> Self {
        let stream_frames_dropped = (!streams.is_empty()).then(|| {
            streams.iter().fold(0_u64, |sum, status| {
                sum.saturating_add(status.counters.dropped_frames())
            })
        });
        Self {
            system_cpu_percent: resources.system_cpu_percent,
            system_gpu_percent: resources.system_gpu_percent,
            encoder_load_percent: outputs
                .encoder_load_percent
                .or(resources.video_encode_percent),
            frames_lost: outputs.dropped.map(|dropped| dropped.lost),
            stream_frames_dropped,
            stream_congested: streams.iter().any(|status| {
                matches!(
                    status.status,
                    LinkStatus::Live {
                        congested: true,
                        ..
                    }
                )
            }),
        }
    }
}

/// Which outputs run at the time of a reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OutputsNow {
    /// The preview is being drawn.
    pub previewing: bool,
    /// A stream runs.
    pub streaming: bool,
    /// A recording runs on the stream's encoder.
    pub recording: bool,
}

/// The limits the policy reads the load against, and how long it waits.
/// These are the policy's own choices, not measured limits of a machine.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AdaptiveThresholds {
    /// System CPU at or above which the machine is loaded, in percent.
    pub loaded_cpu_percent: f32,
    /// Busiest GPU engine at or above which the machine is loaded.
    pub loaded_gpu_percent: f32,
    /// Encoder load at or above which the machine is loaded.
    pub loaded_encoder_percent: f32,
    /// System CPU below which the load has eased, in percent.
    pub eased_cpu_percent: f32,
    /// Busiest GPU engine below which the load has eased.
    pub eased_gpu_percent: f32,
    /// Encoder load below which the load has eased.
    pub eased_encoder_percent: f32,
    /// Loaded readings in a row before a step down, and between two.
    pub readings_to_lower: u32,
    /// Eased readings in a row before a step up, and between two.
    pub readings_to_raise: u32,
    /// How much of the stream's configured bitrate one step takes away or
    /// gives back, in percent.
    pub stream_step_percent: u8,
}

impl AdaptiveThresholds {
    /// Loaded from 90 % CPU or 95 % GPU or encoder, eased below 70 % CPU
    /// and 75 % GPU and encoder; three loaded readings to step down, ten
    /// eased ones to step up, so the policy lowers sooner than it raises;
    /// 15 % of the stream's bitrate a step.
    pub const DEFAULT: Self = Self {
        loaded_cpu_percent: 90.0,
        loaded_gpu_percent: 95.0,
        loaded_encoder_percent: 95.0,
        eased_cpu_percent: 70.0,
        eased_gpu_percent: 75.0,
        eased_encoder_percent: 75.0,
        readings_to_lower: 3,
        readings_to_raise: 10,
        stream_step_percent: 15,
    };
}

impl Default for AdaptiveThresholds {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Why the policy took a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StepReason {
    /// The machine stayed loaded.
    Loaded,
    /// The load stayed low.
    Eased,
    /// The user turned the policy off, or lowered how far it may go.
    PolicyChanged,
    /// A recording joined the stream's encoder, which the policy may not
    /// lower.
    RecordingJoined,
}

impl StepReason {
    /// A stable tag for the logs.
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Loaded => "loaded",
            Self::Eased => "eased",
            Self::PolicyChanged => "policy_changed",
            Self::RecordingJoined => "recording_joined",
        }
    }
}

/// One step the policy took.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AdaptiveChange {
    /// The preview's detail changed.
    Preview {
        /// The level before.
        from: PreviewLevel,
        /// The level now.
        to: PreviewLevel,
        /// Why.
        reason: StepReason,
    },
    /// The stream's bitrate changed, as a share of its configured bitrate.
    StreamBitrate {
        /// The share before, in percent.
        from_percent: u8,
        /// The share now, in percent.
        to_percent: u8,
        /// Why.
        reason: StepReason,
        /// Whether a recording shares the encoder, so its bitrate changes
        /// too. Only ever set when the user allowed it, or when the step
        /// gives the recording its bitrate back.
        recording_shares: bool,
    },
}

impl AdaptiveChange {
    /// Why the step was taken.
    #[must_use]
    pub const fn reason(&self) -> StepReason {
        match self {
            Self::Preview { reason, .. } | Self::StreamBitrate { reason, .. } => *reason,
        }
    }

    /// Whether the step lowers what the user gets.
    #[must_use]
    pub fn lowers(&self) -> bool {
        match *self {
            Self::Preview { from, to, .. } => to > from,
            Self::StreamBitrate {
                from_percent,
                to_percent,
                ..
            } => to_percent < from_percent,
        }
    }

    /// The sentence that tells the user, in English. The interface may
    /// say it in the user's language from the same fields instead.
    #[must_use]
    pub fn sentence(&self) -> String {
        match *self {
            Self::Preview { to, .. } => match to {
                PreviewLevel::Full => {
                    "Adaptive policy: the preview is drawn as you chose again.".to_owned()
                }
                PreviewLevel::Reduced => {
                    "Adaptive policy: the preview is drawn at three quarters of its size \
                     while the machine is loaded."
                        .to_owned()
                }
                PreviewLevel::Lowest => {
                    "Adaptive policy: the preview is drawn at half its size while the \
                     machine is loaded."
                        .to_owned()
                }
            },
            Self::StreamBitrate {
                to_percent,
                recording_shares,
                ..
            } => {
                let recording = if recording_shares {
                    " The recording shares the stream's encoder and follows it."
                } else {
                    ""
                };
                if to_percent >= 100 {
                    format!("Adaptive policy: the stream is back at its full bitrate.{recording}")
                } else {
                    format!(
                        "Adaptive policy: the stream is sent at {to_percent} % of its bitrate \
                         while the machine is loaded.{recording}"
                    )
                }
            }
        }
    }
}

/// How the load reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pressure {
    /// At least one figure is at or above its loaded limit, or frames
    /// were lost.
    Loaded,
    /// Every figure measured is below its eased limit, and nothing was
    /// lost.
    Eased,
    /// In between.
    Steady,
    /// Nothing was measured.
    Unknown,
}

/// The policy's decisions, from readings. Holds what it lowered.
#[derive(Debug, Clone)]
pub struct AdaptivePolicy {
    preferences: AdaptivePolicyPreferences,
    thresholds: AdaptiveThresholds,
    preview: PreviewLevel,
    stream_percent: u8,
    frames_lost: Option<u64>,
    stream_dropped: Option<u64>,
    loaded_run: u32,
    eased_run: u32,
    /// Set when the running stream refused to be lowered: it is not asked
    /// again until a new stream starts.
    stream_held: bool,
}

impl AdaptivePolicy {
    /// A policy under `preferences`, with nothing lowered. Preferences that
    /// are not [valid](AdaptivePolicyPreferences::is_valid) read as the
    /// defaults: off.
    #[must_use]
    pub fn new(preferences: AdaptivePolicyPreferences, thresholds: AdaptiveThresholds) -> Self {
        Self {
            preferences: valid_or_default(preferences),
            thresholds,
            preview: PreviewLevel::Full,
            stream_percent: 100,
            frames_lost: None,
            stream_dropped: None,
            loaded_run: 0,
            eased_run: 0,
            stream_held: false,
        }
    }

    /// The preferences in force.
    #[must_use]
    pub const fn preferences(&self) -> AdaptivePolicyPreferences {
        self.preferences
    }

    /// The preview's level now.
    #[must_use]
    pub const fn preview_level(&self) -> PreviewLevel {
        self.preview
    }

    /// The stream's share of its configured bitrate now, in percent.
    #[must_use]
    pub const fn stream_percent(&self) -> u8 {
        self.stream_percent
    }

    /// Put `preferences` in force, given what runs now. Turned off, the
    /// policy raises everything it lowered at once; with a higher floor,
    /// it raises the stream to it; no longer allowed to lower the
    /// recording, it gives the stream its bitrate back while one shares
    /// the encoder.
    pub fn set_preferences(
        &mut self,
        preferences: AdaptivePolicyPreferences,
        now: OutputsNow,
    ) -> Vec<AdaptiveChange> {
        self.preferences = valid_or_default(preferences);
        self.loaded_run = 0;
        self.eased_run = 0;
        let mut changes = Vec::new();
        if !self.preferences.enabled {
            self.restore_all(StepReason::PolicyChanged, now, &mut changes);
            return changes;
        }
        let floor = self.preferences.stream_floor_percent;
        if self.stream_percent < 100 {
            if now.recording && !self.preferences.may_lower_recording {
                self.set_stream(100, StepReason::PolicyChanged, now, &mut changes);
            } else if self.stream_percent < floor {
                self.set_stream(floor, StepReason::PolicyChanged, now, &mut changes);
            }
        }
        changes
    }

    /// Read `reading`, taken while `now` runs, and decide: at most one
    /// step for the load, and the steps the outputs force.
    pub fn observe(&mut self, reading: &LoadReading, now: OutputsNow) -> Vec<AdaptiveChange> {
        let pressure = self.pressure(reading);
        let mut changes = Vec::new();
        if !now.streaming {
            if self.stream_percent < 100 {
                // The stream ended: the next one starts at its full bitrate.
                info!(
                    from_percent = self.stream_percent,
                    "adaptive policy: the stream ended, its share is forgotten"
                );
                self.stream_percent = 100;
            }
            self.stream_held = false;
        }
        if !self.preferences.enabled {
            self.restore_all(StepReason::PolicyChanged, now, &mut changes);
            return changes;
        }
        if now.recording && self.stream_percent < 100 && !self.preferences.may_lower_recording {
            self.set_stream(100, StepReason::RecordingJoined, now, &mut changes);
        }
        match pressure {
            Pressure::Loaded => {
                self.eased_run = 0;
                self.loaded_run = self.loaded_run.saturating_add(1);
                if self.loaded_run >= self.thresholds.readings_to_lower {
                    self.loaded_run = 0;
                    self.step_down(now, &mut changes);
                }
            }
            Pressure::Eased => {
                self.loaded_run = 0;
                self.eased_run = self.eased_run.saturating_add(1);
                if self.eased_run >= self.thresholds.readings_to_raise {
                    self.eased_run = 0;
                    self.step_up(now, &mut changes);
                }
            }
            Pressure::Steady => {
                self.loaded_run = 0;
                self.eased_run = 0;
            }
            Pressure::Unknown => {}
        }
        changes
    }

    /// Take back `change`, which could not be applied: the policy holds
    /// what was in force before it. A stream that refused to be lowered is
    /// not asked again until a new stream starts.
    pub fn undo(&mut self, change: &AdaptiveChange) {
        match *change {
            AdaptiveChange::Preview { from, .. } => self.preview = from,
            AdaptiveChange::StreamBitrate {
                from_percent,
                to_percent,
                ..
            } => {
                self.stream_percent = from_percent;
                if to_percent < from_percent {
                    self.stream_held = true;
                }
            }
        }
    }

    fn pressure(&mut self, reading: &LoadReading) -> Pressure {
        let lost = grew(&mut self.frames_lost, reading.frames_lost);
        let dropped = grew(&mut self.stream_dropped, reading.stream_frames_dropped);
        let limits = self.thresholds;
        let figures = [
            (
                reading.system_cpu_percent,
                limits.loaded_cpu_percent,
                limits.eased_cpu_percent,
            ),
            (
                reading.system_gpu_percent,
                limits.loaded_gpu_percent,
                limits.eased_gpu_percent,
            ),
            (
                reading.encoder_load_percent,
                limits.loaded_encoder_percent,
                limits.eased_encoder_percent,
            ),
        ];
        let measured: Vec<(f32, f32, f32)> = figures
            .iter()
            .filter_map(|&(value, loaded, eased)| {
                value
                    .filter(|value| value.is_finite())
                    .map(|value| (value, loaded, eased))
            })
            .collect();
        let losing = lost == Some(true) || dropped == Some(true) || reading.stream_congested;
        if losing || measured.iter().any(|&(value, loaded, _)| value >= loaded) {
            return Pressure::Loaded;
        }
        let counted = lost.is_some() || dropped.is_some();
        if measured.is_empty() && !counted {
            return Pressure::Unknown;
        }
        if measured.iter().all(|&(value, _, eased)| value < eased) {
            Pressure::Eased
        } else {
            Pressure::Steady
        }
    }

    fn may_lower_stream(&self, now: OutputsNow) -> bool {
        now.streaming
            && !self.stream_held
            && (!now.recording || self.preferences.may_lower_recording)
    }

    fn step_down(&mut self, now: OutputsNow, changes: &mut Vec<AdaptiveChange>) {
        if now.previewing {
            if let Some(lower) = self.preview.lower() {
                self.set_preview(lower, StepReason::Loaded, changes);
                return;
            }
        }
        let floor = self.preferences.stream_floor_percent;
        if self.may_lower_stream(now) && self.stream_percent > floor {
            let lower = self
                .stream_percent
                .saturating_sub(self.thresholds.stream_step_percent)
                .max(floor);
            self.set_stream(lower, StepReason::Loaded, now, changes);
        }
    }

    fn step_up(&mut self, now: OutputsNow, changes: &mut Vec<AdaptiveChange>) {
        if now.streaming && self.stream_percent < 100 {
            let higher = self
                .stream_percent
                .saturating_add(self.thresholds.stream_step_percent)
                .min(100);
            self.set_stream(higher, StepReason::Eased, now, changes);
        } else if let Some(higher) = self.preview.higher() {
            self.set_preview(higher, StepReason::Eased, changes);
        }
    }

    fn restore_all(
        &mut self,
        reason: StepReason,
        now: OutputsNow,
        changes: &mut Vec<AdaptiveChange>,
    ) {
        if now.streaming && self.stream_percent < 100 {
            self.set_stream(100, reason, now, changes);
        }
        if self.preview != PreviewLevel::Full {
            self.set_preview(PreviewLevel::Full, reason, changes);
        }
    }

    fn set_preview(
        &mut self,
        to: PreviewLevel,
        reason: StepReason,
        changes: &mut Vec<AdaptiveChange>,
    ) {
        let from = self.preview;
        self.preview = to;
        changes.push(AdaptiveChange::Preview { from, to, reason });
    }

    fn set_stream(
        &mut self,
        to_percent: u8,
        reason: StepReason,
        now: OutputsNow,
        changes: &mut Vec<AdaptiveChange>,
    ) {
        let from_percent = self.stream_percent;
        self.stream_percent = to_percent;
        changes.push(AdaptiveChange::StreamBitrate {
            from_percent,
            to_percent,
            reason,
            recording_shares: now.recording,
        });
    }
}

fn valid_or_default(preferences: AdaptivePolicyPreferences) -> AdaptivePolicyPreferences {
    if preferences.is_valid() {
        preferences
    } else {
        AdaptivePolicyPreferences::DEFAULT
    }
}

/// Whether the running total `now` grew since `last`, which it then
/// replaces. `None` when it is not counted; a total that went down (a new
/// output started its count again) is a new baseline, not growth.
fn grew(last: &mut Option<u64>, now: Option<u64>) -> Option<bool> {
    let previous = std::mem::replace(last, now);
    let now = now?;
    Some(previous.is_some_and(|previous| now > previous))
}

/// Draws the preview at a level.
pub trait PreviewLoadControl: Send + Sync {
    /// Cap the preview's detail at `level`; [`PreviewLevel::Full`] lifts
    /// the cap. Never changes the user's own choice.
    fn set_preview_level(&self, level: PreviewLevel);
}

/// Sends the stream at a share of its configured bitrate.
pub trait StreamRateControl: Send + Sync {
    /// Send the running stream at `percent` of its configured bitrate,
    /// never above it. With `recording_allowed` unset, refuses while a
    /// recording shares the stream's encoder, unless `percent` is 100.
    ///
    /// # Errors
    ///
    /// Why the bitrate did not change, in one sentence; it stays as it
    /// was.
    fn set_stream_percent(&self, percent: u8, recording_allowed: bool) -> Result<(), String>;
}

/// Tells the user about each step.
pub trait AdaptiveAnnouncer: Send + Sync {
    /// Tell the user about `change`, which is in force.
    fn announce(&self, change: &AdaptiveChange);
}

/// Applies the policy's decisions, logs them and announces them.
pub struct AdaptiveRunner {
    policy: AdaptivePolicy,
    preview: Arc<dyn PreviewLoadControl>,
    stream: Arc<dyn StreamRateControl>,
    announcer: Arc<dyn AdaptiveAnnouncer>,
}

impl std::fmt::Debug for AdaptiveRunner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdaptiveRunner")
            .field("policy", &self.policy)
            .finish_non_exhaustive()
    }
}

impl AdaptiveRunner {
    /// A runner of `policy` over the controls.
    #[must_use]
    pub fn new(
        policy: AdaptivePolicy,
        preview: Arc<dyn PreviewLoadControl>,
        stream: Arc<dyn StreamRateControl>,
        announcer: Arc<dyn AdaptiveAnnouncer>,
    ) -> Self {
        Self {
            policy,
            preview,
            stream,
            announcer,
        }
    }

    /// The policy and what it lowered.
    #[must_use]
    pub const fn policy(&self) -> &AdaptivePolicy {
        &self.policy
    }

    /// Read `reading` and apply what the policy decides. Returns the
    /// steps in force, each logged and announced. May block while the
    /// encoder switches its rate: call it off the UI thread.
    pub fn observe(&mut self, reading: &LoadReading, now: OutputsNow) -> Vec<AdaptiveChange> {
        let changes = self.policy.observe(reading, now);
        self.apply(changes)
    }

    /// Put `preferences` in force and apply what that changes. As
    /// [`Self::observe`].
    pub fn set_preferences(
        &mut self,
        preferences: AdaptivePolicyPreferences,
        now: OutputsNow,
    ) -> Vec<AdaptiveChange> {
        let enabled = valid_or_default(preferences).enabled;
        info!(
            enabled,
            may_lower_recording = preferences.may_lower_recording,
            stream_floor_percent = preferences.stream_floor_percent,
            "adaptive policy: preferences changed"
        );
        let changes = self.policy.set_preferences(preferences, now);
        let applied = self.apply(changes);
        let percent = self.policy.stream_percent;
        if now.streaming && percent < 100 {
            // The stream stays lowered: tell it the leave in force, which a
            // recording that joins later is held to. Nothing changes, so
            // nothing is announced.
            let allowed = self.policy.preferences.may_lower_recording;
            if let Err(reason) = self.stream.set_stream_percent(percent, allowed) {
                warn!(%reason, "adaptive policy: the stream did not take the new leave");
            }
        }
        applied
    }

    /// Take one reading of `monitor`, `meters` and the stream
    /// destinations' `streams` (empty while no stream runs), and apply
    /// what the policy decides, as [`Self::observe`]. `monitor` must be
    /// the policy's own: its percentages cover the time since its
    /// previous sample, so sharing it with another sampler halves both
    /// readings' spans.
    pub fn sample(
        &mut self,
        monitor: &dyn ResourceMonitor,
        meters: &dyn OutputMeters,
        streams: &[DestinationStatus],
        now: OutputsNow,
    ) -> Vec<AdaptiveChange> {
        let reading = LoadReading::from_samples(&monitor.sample(), &meters.sample(), streams);
        self.observe(&reading, now)
    }

    fn apply(&mut self, changes: Vec<AdaptiveChange>) -> Vec<AdaptiveChange> {
        let mut applied = Vec::with_capacity(changes.len());
        for change in changes {
            let outcome = match change {
                AdaptiveChange::Preview { to, .. } => {
                    self.preview.set_preview_level(to);
                    Ok(())
                }
                AdaptiveChange::StreamBitrate { to_percent, .. } => self
                    .stream
                    .set_stream_percent(to_percent, self.policy.preferences.may_lower_recording),
            };
            match outcome {
                Ok(()) => {
                    log_change(change);
                    self.announcer.announce(&change);
                    applied.push(change);
                }
                Err(reason) => {
                    warn!(
                        step = ?change,
                        %reason,
                        "adaptive policy: a step could not be applied; it is taken back"
                    );
                    self.policy.undo(&change);
                }
            }
        }
        applied
    }
}

fn log_change(change: AdaptiveChange) {
    match change {
        AdaptiveChange::Preview { from, to, reason } => info!(
            from = ?from,
            to = ?to,
            reason = reason.tag(),
            "adaptive policy: preview level changed"
        ),
        AdaptiveChange::StreamBitrate {
            from_percent,
            to_percent,
            reason,
            recording_shares,
        } => info!(
            from_percent,
            to_percent,
            reason = reason.tag(),
            recording_shares,
            "adaptive policy: stream bitrate changed"
        ),
    }
}
