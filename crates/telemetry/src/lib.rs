//! Open Record — telemetry primitives.
//!
//! Structured tracing with [`tracing`]; metrics and opt-in crash reporting
//! (Sentry, off by default) to be wired in later. All telemetry is
//! opt-in; redaction of credentials, tokens and personal identifiers is
//! enforced before any event is emitted.
//!
//! See `TASK.md` section 13.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Placeholder marker for the telemetry module.
#[derive(Debug, Default)]
pub struct Telemetry;
