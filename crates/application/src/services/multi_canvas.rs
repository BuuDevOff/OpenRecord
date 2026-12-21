//! Several canvases on one machine: what runs, what encodes and what is
//! captured (ADR-0130, after ADR-0061).
//!
//! - [`plan()`] reads the canvas set, the outputs routed to canvases and
//!   the shown previews, and decides which canvases run, which encoder
//!   sessions each one feeds (one per distinct profile) and which
//!   captures they need. A disabled canvas never runs; an enabled canvas
//!   with no output and no shown preview does not run either; a canvas
//!   that only previews encodes nothing. An output routed to a disabled or
//!   unknown canvas is refused, never moved to another canvas.
//! - [`SharedCaptures`] keeps one capture session per [`CaptureKey`],
//!   whatever number of canvases read it: the first canvas that needs a
//!   source opens it, the last one that lets go closes it, and the
//!   session runs at the rate of its fastest canvas.
//!
//! Both are pure state machines: opening a capture is a closure the
//! caller passes in, and closing one is dropping its handle, so the
//! tests run on fakes and the adapters stay where they are.

mod captures;
mod plan;

#[cfg(test)]
mod tests;

pub use captures::{
    CaptureChanges, CaptureKey, CaptureKind, FailedCapture, Retimed, SharedCaptures,
};
pub use plan::{
    captures_in, plan, CanvasDemand, CanvasPlan, CanvasRun, CaptureNeed, EncoderSession, OutputId,
    OutputRoute, RefusalReason, RefusedOutput,
};
