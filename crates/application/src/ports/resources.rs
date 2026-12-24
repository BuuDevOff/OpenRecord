//! Resource monitoring port (TASK.md section 13: instrument process CPU,
//! RAM, GPU engine utilization and VRAM).
//!
//! The UI samples a [`ResourceMonitor`] about once a second and shows the
//! values in the transport bar. Every value is optional: an adapter
//! reports only what it actually measured, and the UI shows a dash for the
//! rest. Nothing may be estimated or made up. [`OutputMeters`] reports
//! the same way for the outputs while they run (ADR-0162), and
//! [`MediaMeters`] for the media figures of the Stats panel: render and
//! encode latency, frames lost by stage, audio underruns and upload
//! (ADR-0240), recorded through [`RenderMetrics`].

mod media;
mod outputs;

pub use media::{
    FrameDrops, LatencyFigures, MediaMeters, MediaSnapshot, NoMediaMeters, NoRenderMetrics,
    RenderMetrics,
};
pub use outputs::{DroppedFrames, FreeSpace, NoOutputMeters, OutputMeters, OutputSnapshot};

/// One measurement of the machine and of this process.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ResourceSnapshot {
    /// CPU time used by this process since the previous sample, as a
    /// percentage of all logical cores (0 to 100).
    pub process_cpu_percent: Option<f32>,
    /// CPU time used by the whole system since the previous sample, as a
    /// percentage of all logical cores (0 to 100).
    pub system_cpu_percent: Option<f32>,
    /// Private memory committed by this process, in bytes.
    pub process_memory_bytes: Option<u64>,
    /// Physical memory this process holds now, in bytes: pages it shares
    /// with others included, committed ones it never touched left out.
    pub process_resident_bytes: Option<u64>,
    /// Physical memory in use on the machine, in bytes.
    pub system_memory_used_bytes: Option<u64>,
    /// Physical memory installed, in bytes.
    pub system_memory_total_bytes: Option<u64>,
    /// Busiest GPU engine used by this process since the previous sample,
    /// as a percentage (0 to 100).
    pub process_gpu_percent: Option<f32>,
    /// Which engine that is, while it works at all.
    pub process_gpu_engine: Option<GpuEngine>,
    /// Busiest GPU engine on the whole system since the previous sample,
    /// as a percentage (0 to 100).
    pub system_gpu_percent: Option<f32>,
    /// Dedicated video memory used by this process, in bytes.
    pub process_gpu_memory_bytes: Option<u64>,
    /// Load, by every process, of the busiest video encode engine this
    /// process gave work to since the previous sample, as a percentage (0
    /// to 100). `None` while this process encodes nothing on one (a
    /// software encoder uses none), and where the system does not tell
    /// the engines apart.
    pub video_encode_percent: Option<f32>,
}

/// An engine of a graphics card: they work side by side, each with a load
/// of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuEngine {
    /// Draws, scales and computes.
    ThreeD,
    /// Moves pictures to and from the card.
    Copy,
    /// Encodes video.
    VideoEncode,
    /// Decodes video.
    VideoDecode,
}

/// Measures CPU, memory and GPU use.
pub trait ResourceMonitor: Send + Sync {
    /// Take a measurement. Percentages cover the time since the previous
    /// call; the first call may return `None` for them.
    fn sample(&self) -> ResourceSnapshot;
}
