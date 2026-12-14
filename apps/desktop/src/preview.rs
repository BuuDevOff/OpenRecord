//! The program preview's renderer (ADR-0028, ADR-0030).
//!
//! - On Windows, the scene is drawn on Direct3D 11, on the default
//!   adapter. The device is created on the first frame, on the preview's
//!   thread, so that neither it nor the shaders delay start-up. When it
//!   cannot be created, or the GPU is lost, the CPU renderer draws instead,
//!   from then on.
//! - Elsewhere the CPU renderer draws.
//!
//! Either way the renders are timed on the capture's clock and summarised
//! in the debug log (`TimedPreviewRenderer`).

use std::sync::Arc;

use openrecord_application::ports::program::PreviewRenderer;
#[cfg(not(windows))]
use openrecord_compositor::CpuPreviewRenderer;
use openrecord_compositor::TimedPreviewRenderer;
use openrecord_media_core::MediaClock;

/// The renderer of the program preview, timed on `clock`.
pub(crate) fn renderer(clock: Arc<dyn MediaClock>) -> Arc<dyn PreviewRenderer> {
    Arc::new(TimedPreviewRenderer::new(drawing(), clock))
}

#[cfg(windows)]
fn drawing() -> Arc<dyn PreviewRenderer> {
    Arc::new(windows::GpuFirst::new())
}

#[cfg(not(windows))]
fn drawing() -> Arc<dyn PreviewRenderer> {
    Arc::new(CpuPreviewRenderer::new())
}

#[cfg(windows)]
mod windows {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::OnceLock;
    use std::time::Instant;

    use openrecord_application::ports::compositor::{CompositorError, Scene};
    use openrecord_application::ports::program::PreviewRenderer;
    use openrecord_compositor::{CpuPreviewRenderer, D3d11PreviewRenderer};
    use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device};
    use openrecord_media_core::VideoFrame;
    use tracing::{debug, info, warn};

    /// Direct3D 11 when the device is there, the CPU otherwise.
    pub(super) struct GpuFirst {
        gpu: OnceLock<Option<D3d11PreviewRenderer>>,
        lost: AtomicBool,
        cpu: CpuPreviewRenderer,
    }

    impl GpuFirst {
        pub(super) fn new() -> Self {
            Self {
                gpu: OnceLock::new(),
                lost: AtomicBool::new(false),
                cpu: CpuPreviewRenderer::new(),
            }
        }

        /// The Direct3D 11 renderer, created on first use; `None` when it
        /// could not be, or its GPU was lost.
        fn gpu(&self) -> Option<&D3d11PreviewRenderer> {
            if self.lost.load(Ordering::Relaxed) {
                return None;
            }
            self.gpu
                .get_or_init(|| {
                    let started = Instant::now();
                    let created = D3d11Device::create(AdapterPreference::Default)
                        .map_err(|error| error.to_string())
                        .and_then(|device| {
                            D3d11PreviewRenderer::new(device).map_err(|error| error.to_string())
                        });
                    match created {
                        Ok(renderer) => {
                            info!(
                                adapter = %renderer.device().adapter().description,
                                setup_ms = started.elapsed().as_millis(),
                                "the program preview draws on the GPU"
                            );
                            Some(renderer)
                        }
                        Err(error) => {
                            warn!(%error, "no Direct3D 11 device: the program preview draws on the CPU");
                            None
                        }
                    }
                })
                .as_ref()
        }
    }

    impl PreviewRenderer for GpuFirst {
        fn render(
            &self,
            scene: &Scene,
            sources: &[VideoFrame],
            width: u32,
            height: u32,
        ) -> Result<Vec<u8>, CompositorError> {
            let Some(gpu) = self.gpu() else {
                return self.cpu.render(scene, sources, width, height);
            };
            match gpu.render(scene, sources, width, height) {
                Ok(rows) => Ok(rows),
                Err(error) => {
                    if gpu.device().removed_reason().is_err() {
                        warn!(%error, "the GPU was lost: the program preview draws on the CPU from now on");
                        self.lost.store(true, Ordering::Relaxed);
                    } else {
                        debug!(%error, "this preview frame is drawn on the CPU");
                    }
                    self.cpu.render(scene, sources, width, height)
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use std::sync::Arc;

        use openrecord_application::ports::compositor::{Layer, Rect};
        use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp};

        use super::*;

        #[test]
        fn draws_what_the_cpu_renderer_draws() {
            // On the GPU when this machine has one, on the CPU otherwise:
            // either way the same pixels for a scene both draw exactly.
            let source = VideoFrame::Cpu {
                format: PixelFormat::Bgra8,
                width: 2,
                height: 2,
                stride: 8,
                data: Arc::from(&[0_u8, 0, 255, 255].repeat(4)[..]),
                color_space: ColorSpace::SRGB,
                pts: Timestamp::from_nanos(0),
            };
            let scene = Scene {
                background: [10, 20, 30],
                layers: vec![Layer::new(0, Rect::new(1.0, 1.0, 2.0, 2.0))],
            };
            let sources = [source];
            let drawn = GpuFirst::new().render(&scene, &sources, 5, 4).unwrap();
            let expected = CpuPreviewRenderer::new()
                .render(&scene, &sources, 5, 4)
                .unwrap();
            assert_eq!(drawn, expected);
        }
    }
}
