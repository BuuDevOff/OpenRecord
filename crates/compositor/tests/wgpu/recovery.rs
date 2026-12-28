//! The recovering preview on a real device, lost on purpose.

use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::program::PreviewRenderer;
use openrecord_compositor::{
    CpuPreviewRenderer, Layer, RecoveringPreviewRenderer, Rect, Scene, WgpuPreviewFactory,
};
use openrecord_gpu::portable::{AdapterPreference, WgpuDevice};
use openrecord_gpu::RecoveryPolicy;
use openrecord_media_core::{ManualMediaClock, MediaClock};

use crate::common::{canvas, compositor, devices, image};

#[test]
fn a_lost_device_is_replaced_and_no_frame_is_missed() {
    for device in devices() {
        // The device of the test is another one, on the same adapter.
        let preference = AdapterPreference::Adapter(device.adapter().id);
        let clock = Arc::new(ManualMediaClock::new());
        let renderer = RecoveringPreviewRenderer::new(
            WgpuPreviewFactory { preference },
            RecoveryPolicy::DEFAULT,
            Box::new(CpuPreviewRenderer::new()),
            Arc::clone(&clock) as Arc<dyn MediaClock>,
        );
        let sources = [image(2, 2, |_, _| [255, 0, 0, 255])];
        let scene = Scene {
            background: [10, 20, 30],
            layers: vec![Layer::new(0, Rect::new(1.0, 1.0, 2.0, 2.0))],
        };
        let expected = CpuPreviewRenderer::new()
            .render(&scene, &sources, 5, 4)
            .expect("drawn");
        let draw = || {
            let rows = renderer.render(&scene, &sources, 5, 4).expect("drawn");
            assert_eq!(rows, expected);
        };
        draw();
        draw();
        assert!(renderer.on_gpu());
        assert_eq!(renderer.stats().gpu_frames, 2);

        let lost = WgpuDevice::shared_now(preference).expect("the renderer's");
        lost.destroy();
        assert!(matches!(
            lost.removed_reason(),
            Err(error) if error.is_device_lost()
        ));
        assert!(WgpuDevice::shared_now(preference).is_none());
        draw();
        let stats = renderer.stats();
        assert_eq!((stats.device.losses, stats.fallback_frames), (1, 1));

        clock.advance(Duration::from_secs(60));
        draw();
        assert!(renderer.on_gpu());
        let stats = renderer.stats();
        assert_eq!((stats.device.created, stats.gpu_frames), (2, 3));

        // At rest, nothing in the process holds the shared device.
        renderer.rest();
        assert!(WgpuDevice::shared_now(preference).is_none());
        draw();
    }
}

#[test]
fn a_compositor_on_a_lost_device_says_so() {
    for device in devices() {
        let mut compositor = compositor(&device, canvas(64, 36));
        let scene = Scene {
            background: [10, 20, 30],
            layers: Vec::new(),
        };
        let pts = openrecord_media_core::Timestamp::new(0, 60);
        compositor.compose(&scene, &[], pts).expect("drawn");
        device.destroy();
        let error = compositor
            .compose(&scene, &[], pts)
            .expect_err("the device is lost");
        assert!(error.to_string().contains("GPU device lost"), "{error}");
    }
}
