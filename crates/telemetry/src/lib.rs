//! Open Record — telemetry primitives.
//!
//! Structured tracing with [`tracing`]; bounded, lock-free metrics of the
//! media pipeline ([`metrics`], [`media`]); opt-in crash reporting
//! (Sentry, off by default) to be wired in later. All telemetry is
//! opt-in; redaction of credentials, tokens and personal identifiers is
//! enforced before any event is emitted, and metrics hold numbers only.
//!
//! See `TASK.md` section 13.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod media;
pub mod metrics;

pub use media::{MediaMetrics, MediaMetricsSnapshot};
pub use metrics::{Counter, Histogram, LatencySummary, RollingRate, TotalDelta};

/// Placeholder marker for the telemetry module.
#[derive(Debug, Default)]
pub struct Telemetry;
