//! Open Record — GPU scene compositor.
//!
//! Planned backend: wgpu, with native interop through D3D11/12, DMA-BUF,
//! IOSurface/Metal as applicable. Supports transforms, crop, scale,
//! rotation, opacity, blend, masks, chroma key, color correction and
//! filtering. See `TASK.md` section 4.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Placeholder for the compositor engine.
#[derive(Debug, Default)]
pub struct Compositor;
