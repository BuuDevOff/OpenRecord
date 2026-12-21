//! The program preview's renderer (ADR-0028, ADR-0030, ADR-0106).
//!
//! - On Windows, the scene is drawn on Direct3D 11, on the default
//!   adapter. The device is created on the first frame, on the preview's
//!   thread, so that neither it nor the shaders delay start-up. When it
//!   cannot be created, or the GPU is lost, the CPU renderer draws instead
//!   until a new device is made, after a retry delay; after a few failed
//!   attempts the CPU draws from then on (`RecoveringPreviewRenderer`).
//! - Elsewhere the CPU renderer draws.
//!
//! Either way the renders are timed on the capture's clock and summarised
//! in the debug log (`TimedPreviewRenderer`), and the preview draws less
//! often while drawing it takes most of its frame interval
//! (`ThrottledPreviewRenderer`). The throttle sits outside the timing, so
//! the summary counts only frames actually drawn.

use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::program::PreviewRenderer;
use openrecord_application::services::program_preview::PreviewConfig;
use openrecord_compositor::{
    PreviewPressureSignal, ThrottleConfig, ThrottledPreviewRenderer, TimedPreviewRenderer,
};
use openrecord_media_core::MediaClock;

/// The renderer of the program preview, timed and throttled on `clock`.
/// The preview runs at [`PreviewConfig::DEFAULT`]'s frame rate.
pub(crate) fn renderer(clock: Arc<dyn MediaClock>) -> Arc<dyn PreviewRenderer> {
    around(drawing(Arc::clone(&clock)), clock)
}

/// `drawing`, timed and throttled on `clock`.
fn around(
    drawing: Arc<dyn PreviewRenderer>,
    clock: Arc<dyn MediaClock>,
) -> Arc<dyn PreviewRenderer> {
    let timed = Arc::new(TimedPreviewRenderer::new(drawing, Arc::clone(&clock)));
    let interval = PreviewConfig::DEFAULT
        .frame_rate
        .frame_duration()
        .unwrap_or(Duration::from_millis(33));
    // Nothing sets the pressure yet: the throttle follows the preview's
    // own render times.
    Arc::new(ThrottledPreviewRenderer::new(
        timed,
        ThrottleConfig::for_interval(interval),
        clock,
        PreviewPressureSignal::new(),
    ))
}

#[cfg(windows)]
fn drawing(clock: Arc<dyn MediaClock>) -> Arc<dyn PreviewRenderer> {
    drawing_on(openrecord_gpu::d3d11::AdapterPreference::Default, clock)
}

/// Direct3D 11 on the adapter `preference` picks, recovered after a loss,
/// with the CPU renderer as fallback.
#[cfg(windows)]
fn drawing_on(
    preference: openrecord_gpu::d3d11::AdapterPreference,
    clock: Arc<dyn MediaClock>,
) -> Arc<dyn PreviewRenderer> {
    use openrecord_compositor::{
        CpuPreviewRenderer, D3d11PreviewFactory, RecoveringPreviewRenderer,
    };
    use openrecord_gpu::RecoveryPolicy;

    Arc::new(RecoveringPreviewRenderer::new(
        D3d11PreviewFactory { preference },
        RecoveryPolicy::DEFAULT,
        Box::new(CpuPreviewRenderer::new()),
        clock,
    ))
}

#[cfg(not(windows))]
fn drawing(_clock: Arc<dyn MediaClock>) -> Arc<dyn PreviewRenderer> {
    Arc::new(openrecord_compositor::CpuPreviewRenderer::new())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use openrecord_application::ports::compositor::{Layer, Rect, Scene};
    use openrecord_compositor::CpuPreviewRenderer;
    use openrecord_media_core::{ColorSpace, PixelFormat, SystemMediaClock, Timestamp, VideoFrame};

    use super::*;

    #[test]
    fn draws_what_the_cpu_renderer_draws() {
        // On WARP on Windows (never on the hardware adapter in tests), on
        // the CPU elsewhere: either way the same pixels for a scene both
        // draw exactly.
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
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        #[cfg(windows)]
        let drawing = drawing_on(
            openrecord_gpu::d3d11::AdapterPreference::Warp,
            Arc::clone(&clock),
        );
        #[cfg(not(windows))]
        let drawing = super::drawing(Arc::clone(&clock));
        let drawn = around(drawing, clock)
            .render(&scene, &sources, 5, 4)
            .unwrap();
        let expected = CpuPreviewRenderer::new()
            .render(&scene, &sources, 5, 4)
            .unwrap();
        assert_eq!(drawn, expected);
    }
}
