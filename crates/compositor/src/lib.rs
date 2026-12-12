//! Open Record — compositor.
//!
//! Implements the port of [`openrecord_application::ports::compositor`]:
//!
//! - [`CpuConverter`] (ADR-0011): the bounded CPU fallback that scales and
//!   converts one captured frame onto a canvas.
//! - [`Scene`] and [`CpuSceneCompositor`]: layers with transform, crop,
//!   scale, rotation, opacity and Normal blending, rendered on the CPU. It
//!   is the reference the GPU compositor is tested against.
//!
//! GPU compositing, masks, chroma key and color
//! correction are later work (`TASK.md` section 4).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod cpu;
mod cpu_scene;
mod scene;

pub use cpu::CpuConverter;
pub use cpu_scene::CpuSceneCompositor;
pub use scene::{BlendMode, Crop, Layer, Rect, Scene};
