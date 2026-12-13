//! Audio/video synchronization and drift correction (ADR-0020).
//!
//! Every device runs on its own crystal. Its sample rate, measured on
//! the media clock (ADR-0007, the performance counter on Windows),
//! differs from the nominal rate by tens to hundreds of parts per
//! million, so a source read at its nominal rate slowly leaves the
//! timeline: 100 ppm is 360 ms after an hour. Video is never touched to
//! compensate (its timestamps come from the canvas grid, ADR-0012);
//! audio follows the media clock instead:
//!
//! - [`estimator::DriftEstimator`] fits media time against device
//!   position over a sliding window and gives the device's real rate and
//!   the device position captured at any media time;
//! - [`controller::PhaseController`] compares that position with the one
//!   the resampler is actually reading for the block being rendered, and
//!   steers the resampling ratio so the error goes to zero;
//! - [`align`] converts between video timestamps and the 48 kHz block
//!   grid, so both streams are cut at the same media time.
//!
//! The estimator and the controller are pure state machines: no clock,
//! no thread, no allocation after construction. They run on the mixer
//! thread inside [`SourceRuntime`](crate::rt::source::SourceRuntime) and
//! are tested over simulated hours in `tests/drift_sim.rs`.

pub mod align;
pub mod controller;
pub mod estimator;
