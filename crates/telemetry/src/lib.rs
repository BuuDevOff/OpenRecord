//! Open Record — telemetry primitives.
//!
//! Structured tracing with [`tracing`]; bounded, lock-free metrics of the
//! media pipeline ([`metrics`], [`media`]); crash logs written by a panic
//! hook into a bounded folder, redacted of secrets, paths and personal
//! values ([`crash_log`], [`redact`]), and the same rules under every log
//! line ([`log_lines`]); and the files behind safe mode's
//! start history and the telemetry consent ([`state_files`]). Nothing here
//! sends anything: Open Record has no telemetry endpoint, and the consent
//! is off unless the user turns it on (ADR-0219). Metrics hold numbers
//! only.
//!
//! See `TASK.md` section 13.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod crash_log;
pub mod log_lines;
pub mod media;
pub mod metrics;
mod own_files;
pub mod redact;
pub mod state_files;

pub use crash_log::{install_panic_hook, CrashLogFolder, CrashReport};
pub use log_lines::RedactedLog;
pub use media::{MediaMeterReader, MediaMetrics, MediaMetricsSnapshot};
pub use metrics::{Counter, Histogram, LatencySummary, RollingRate, TotalDelta};
pub use redact::Redactor;
pub use state_files::{FileStartHistory, FileTelemetryConsent};

/// Placeholder marker for the telemetry module.
#[derive(Debug, Default)]
pub struct Telemetry;
