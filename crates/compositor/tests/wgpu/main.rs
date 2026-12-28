//! The Vulkan and Metal compositor and preview against the CPU reference
//! (ADR-0393), the counterpart of the `d3d11_*` tests.
//!
//! Every case runs on the software adapter (lavapipe on Linux) and on the
//! default graphics card, whichever the computer has. Without either the
//! tests say so and check nothing, unless `OPENRECORD_GPU_REQUIRED` is set.
//!
//! Tolerance, stated before measuring, that of ADR-0017:
//!
//! - Fit conversion against `CpuConverter`: bit-exact.
//! - Scenes against `CpuSceneCompositor`: max |Δ| ≤ 1 on every sample
//!   outside the edge band (samples whose pixel center lies within 1 px of
//!   the boundary of a layer rotated by other than a quarter turn; a chroma
//!   sample is in the band when one of its four luma pixels is). In the
//!   band |Δ| ≤ 8, samples with |Δ| > 1 at most 0.5 % of all, and mean |Δ|
//!   ≤ 0.25.
//!
//! ```text
//! cargo test --release -p openrecord-compositor --test wgpu -- --nocapture
//! ```

#![cfg(not(windows))]

mod common;
mod effects;
mod fit;
mod measure;
mod preview;
mod recovery;
mod scale_filter;
mod scenes;
mod transitions;
mod uploads;
