//! Open Record — telemetry primitives.
//!
//! Structured tracing with [`tracing`]; bounded, lock-free metrics of the
//! media pipeline ([`metrics`], [`media`]); crash logs written by a panic
//! hook into a bounded folder, redacted of secrets, paths and personal
//! values ([`crash_log`], [`redact`]), and the same rules under every log
//! line ([`log_lines`]); and the files behind safe mode's
//! start history and the telemetry consent ([`state_files`]); and the last
//! lines of the log in memory ([`recent_log`]). Nothing here sends
//! anything: the app does, with the user's consents only (ADR-0367,
//! ADR-0368).
//! Metrics hold numbers only.
//!
//! See `TASK.md` section 13.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod crash_log;
pub mod distribution;
pub mod log_lines;
pub mod media;
pub mod metrics;
pub mod outbox;
mod own_files;
pub mod recent_log;
pub mod redact;
pub mod state_files;
pub mod usage;

pub use crash_log::{install_panic_hook, CrashLogFolder, CrashReport, KeptCrash};
pub use distribution::Distribution;
pub use log_lines::RedactedLog;
pub use media::{MediaMeterReader, MediaMetrics, MediaMetricsSnapshot, RunCounts, RunningNow};
pub use metrics::{Counter, Histogram, LatencyCounts, LatencySummary, RollingRate, TotalDelta};
pub use outbox::{Outbox, Told};
pub use recent_log::RecentLog;
pub use redact::Redactor;
pub use state_files::{FileStartHistory, FileStatisticsLevel, FileTelemetryConsent};
pub use usage::UsageLog;

/// Placeholder marker for the telemetry module.
#[derive(Debug, Default)]
pub struct Telemetry;
