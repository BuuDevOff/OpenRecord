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
//!
//! On the running pipeline (ADR-0276):
//!
//! - [`CanvasPipelines`] gives every enabled canvas a program pipeline of
//!   its own, made when an output first asks for it, beside the primary
//!   program that composes the first enabled canvas;
//! - [`CanvasStreams`] streams each destination from the canvas its
//!   profile takes (TASK.md 9.4b), one encoder per canvas and one more
//!   for each different [`StreamEncode`] its destinations ask for
//!   (ADR-0321), and [`CanvasStatuses`] reads their statuses together;
//! - [`CanvasCapturePort`] opens a source once for every canvas that
//!   shows it, at the rate of the fastest one, so a camera both canvases
//!   show is opened once, and [`CanvasRegionPort`] a region of a display.

pub mod canvas_capture;
mod captures;
mod encode;
mod pipelines;
mod plan;
mod streams;

#[cfg(test)]
mod pipelines_tests;
#[cfg(test)]
mod streams_tests;
#[cfg(test)]
mod tests;

pub use canvas_capture::{CanvasCapturePort, CanvasRegionPort};
pub use captures::{
    CaptureChanges, CaptureKey, CaptureKind, FailedCapture, Retimed, SharedCaptures,
};
pub use encode::StreamEncode;
pub use pipelines::{
    CanvasOutputs, CanvasPipeline, CanvasPipelines, CanvasRefusal, LauncherFactory,
    RecordingLaunchers, StreamLauncherFactory,
};
pub use plan::{
    captures_in, plan, CanvasDemand, CanvasPlan, CanvasRun, CaptureNeed, EncoderSession, OutputId,
    OutputRoute, RefusalReason, RefusedOutput,
};
pub use streams::{
    CanvasSplit, CanvasStatuses, CanvasStreams, CANVAS_STREAM_FAILED, MAX_STREAMS_BESIDE,
};
