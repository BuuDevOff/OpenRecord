//! The recovering preview renderer on a real Direct3D 11 device (WARP
//! only: the software adapter every Windows installation has). Device loss
//! itself cannot be caused on demand; it is tested with fakes in the
//! module's unit tests.

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::program::PreviewRenderer;
use openrecord_compositor::{
    CpuPreviewRenderer, D3d11PreviewFactory, Layer, RecoveringPreviewRenderer, Rect, Scene,
};
use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device};
use openrecord_gpu::RecoveryPolicy;
use openrecord_media_core::{
    ColorSpace, ManualMediaClock, MediaClock, PixelFormat, Timestamp, VideoFrame,
};

#[test]
fn draws_on_warp_what_the_cpu_renderer_draws() {
    let renderer = RecoveringPreviewRenderer::new(
        D3d11PreviewFactory {
            preference: AdapterPreference::Warp,
        },
        RecoveryPolicy::DEFAULT,
        Box::new(CpuPreviewRenderer::new()),
        Arc::new(ManualMediaClock::new()) as Arc<dyn MediaClock>,
    );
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
    let expected = CpuPreviewRenderer::new()
        .render(&scene, &sources, 5, 4)
        .unwrap();
    for _ in 0..3 {
        assert_eq!(renderer.render(&scene, &sources, 5, 4).unwrap(), expected);
    }
    assert!(renderer.on_gpu());
    let stats = renderer.stats();
    assert_eq!((stats.gpu_frames, stats.fallback_frames), (3, 0));
    assert_eq!(stats.device.created, 1);
    assert_eq!(stats.device.losses, 0);

    // At rest, nothing in the process holds the shared device.
    assert!(D3d11Device::shared_now(AdapterPreference::Warp).is_some());
    renderer.rest();
    assert!(D3d11Device::shared_now(AdapterPreference::Warp).is_none());
    assert_eq!(renderer.render(&scene, &sources, 5, 4).unwrap(), expected);
}
