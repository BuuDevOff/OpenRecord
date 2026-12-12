//! Open Record — compositor.
//!
//! Implements the port of [`openrecord_application::ports::compositor`].
//! Today it ships the CPU frame converter (ADR-0011), the bounded fallback
//! that scales and converts one captured frame onto a canvas. The GPU
//! scene compositor (wgpu with D3D11/12, DMA-BUF and IOSurface/Metal
//! interop; transforms, crop, masks, chroma key, color correction) is a
//! later decision (`TASK.md` section 4).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod cpu;

pub use cpu::CpuConverter;
