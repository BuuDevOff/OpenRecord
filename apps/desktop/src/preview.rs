//! The program preview's renderer (ADR-0028, ADR-0030, ADR-0106).
//!
//! - On Windows, the scene is drawn on Direct3D 11, on the default
//!   adapter. The device is created on the first frame, on the preview's
//!   thread, so that neither it nor the shaders delay start-up. When it
//!   cannot be created, or the GPU is lost, the CPU renderer draws instead
//!   until a new device is made, after a retry delay; after a few failed
//!   attempts the CPU draws from then on (`RecoveringPreviewRenderer`).
//! - Every preview, its filters, its fades and the captures it shows are on
//!   one device, [`CARD`]'s, which the process shares: the picture of a
//!   display stays on the graphics card from the capture to the preview,
//!   and only the small finished picture is copied to memory (ADR-0355).
//! - Elsewhere the CPU renderer draws.
//!
//! Either way the renders are timed on the capture's clock and summarised
//! in the debug log (`TimedPreviewRenderer`), and the preview draws less
//! often while drawing it takes most of its frame interval, or while the
//! program pipeline loses frames ([`pressure`]; `ThrottledPreviewRenderer`).
//! The throttle sits outside the timing, so the summary counts only frames
//! actually drawn.

use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::compositor::{PreviewTransitionRenderer, SceneFilterer};
use openrecord_application::ports::program::PreviewRenderer;
use openrecord_application::services::program_preview::PreviewConfig;
use openrecord_compositor::{ThrottleConfig, ThrottledPreviewRenderer, TimedPreviewRenderer};
use openrecord_media_core::MediaClock;

pub(crate) mod pressure;
pub(crate) mod rate;

use pressure::{ProgramLoad, UnderLoad};

/// The adapter the previews and their captures share a device on: the
/// default one, and in the tests the software one, never the hardware.
#[cfg(all(windows, not(test)))]
pub(crate) const CARD: openrecord_gpu::d3d11::AdapterPreference =
    openrecord_gpu::d3d11::AdapterPreference::Default;
#[cfg(all(windows, test))]
pub(crate) const CARD: openrecord_gpu::d3d11::AdapterPreference =
    openrecord_gpu::d3d11::AdapterPreference::Warp;
#[cfg(all(not(windows), not(test)))]
const CARD: openrecord_gpu::portable::AdapterPreference =
    openrecord_gpu::portable::AdapterPreference::Default;
#[cfg(all(not(windows), test))]
const CARD: openrecord_gpu::portable::AdapterPreference =
    openrecord_gpu::portable::AdapterPreference::Software;

/// The renderer of the program preview, timed and throttled on `clock`,
/// under the load of the app's program ([`pressure::program_load`]).
/// It is throttled at the rate the preview says it draws at ([`rate`]).
pub(crate) fn renderer(clock: Arc<dyn MediaClock>) -> Arc<dyn PreviewRenderer> {
    around(drawing(Arc::clone(&clock)), clock, pressure::program_load())
}

/// `drawing`, timed and throttled on `clock`, drawn less often while
/// `load` is under pressure.
fn around(
    drawing: Arc<dyn PreviewRenderer>,
    clock: Arc<dyn MediaClock>,
    load: &Arc<ProgramLoad>,
) -> Arc<dyn PreviewRenderer> {
    let timed = Arc::new(TimedPreviewRenderer::new(drawing, Arc::clone(&clock)));
    // Until the preview says its own as it starts.
    let interval = PreviewConfig::DEFAULT
        .frame_rate
        .frame_duration()
        .unwrap_or(Duration::from_millis(33));
    let throttled = Arc::new(ThrottledPreviewRenderer::new(
        timed,
        ThrottleConfig::for_interval(interval),
        Arc::clone(&clock),
        load.signal(),
    ));
    Arc::new(UnderLoad::new(throttled, Arc::clone(load), clock))
}

/// Draws the fades and wipes of the Program views (ADR-0195), as the
/// previews draw their scenes: on the card, on the CPU without one.
pub(crate) fn transitions(clock: Arc<dyn MediaClock>) -> Arc<dyn PreviewTransitionRenderer> {
    drawing_on(CARD, clock)
}

/// The filters of a preview: on the card for a capture that is there, on
/// the CPU otherwise, as every capture is outside Windows.
#[cfg(windows)]
pub(crate) fn filters() -> Arc<dyn SceneFilterer> {
    Arc::new(openrecord_compositor::SharedDeviceFilterer::new(CARD))
}

#[cfg(not(windows))]
pub(crate) fn filters() -> Arc<dyn SceneFilterer> {
    Arc::new(openrecord_compositor::CpuSceneFilterer::new())
}

fn drawing(clock: Arc<dyn MediaClock>) -> Arc<dyn PreviewRenderer> {
    drawing_on(CARD, clock)
}

/// Direct3D 11 on the adapter `preference` picks, recovered after a loss,
/// with the CPU renderer as fallback.
#[cfg(windows)]
fn drawing_on(
    preference: openrecord_gpu::d3d11::AdapterPreference,
    clock: Arc<dyn MediaClock>,
) -> Arc<openrecord_compositor::RecoveringPreviewRenderer<openrecord_compositor::D3d11PreviewFactory>>
{
    use openrecord_compositor::{
        D3d11PreviewFactory, ReadBackPreviewRenderer, RecoveringPreviewRenderer,
    };
    use openrecord_gpu::RecoveryPolicy;

    Arc::new(RecoveringPreviewRenderer::new(
        D3d11PreviewFactory { preference },
        RecoveryPolicy::DEFAULT,
        Box::new(ReadBackPreviewRenderer::new(preference)),
        clock,
    ))
}

/// Vulkan or Metal on the adapter `preference` picks (ADR-0393), recovered
/// after a loss, with the CPU renderer as fallback.
#[cfg(not(windows))]
fn drawing_on(
    preference: openrecord_gpu::portable::AdapterPreference,
    clock: Arc<dyn MediaClock>,
) -> Arc<openrecord_compositor::RecoveringPreviewRenderer<openrecord_compositor::WgpuPreviewFactory>>
{
    use openrecord_compositor::{
        CpuPreviewRenderer, RecoveringPreviewRenderer, WgpuPreviewFactory,
    };
    use openrecord_gpu::RecoveryPolicy;

    Arc::new(RecoveringPreviewRenderer::new(
        WgpuPreviewFactory { preference },
        RecoveryPolicy::DEFAULT,
        Box::new(CpuPreviewRenderer::new()),
        clock,
    ))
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
        // On a software adapter, never the hardware one in tests, or on
        // the CPU where the system has none: either way the same pixels
        // for a scene both draw exactly.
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
        let drawing = drawing_on(CARD, Arc::clone(&clock));
        let drawn = around(drawing, clock, &Arc::new(ProgramLoad::new()))
            .render(&scene, &sources, 5, 4)
            .unwrap();
        let expected = CpuPreviewRenderer::new()
            .render(&scene, &sources, 5, 4)
            .unwrap();
        assert_eq!(drawn, expected);
    }
}
