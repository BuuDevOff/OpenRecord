//! How long a 1080p frame takes, against the CPU reference. Timings of a
//! software adapter say nothing of a graphics card.

use std::time::{Duration, Instant};

use openrecord_application::ports::program::PreviewRenderer;
use openrecord_compositor::{CpuSceneCompositor, Layer, Rect, Scene, WgpuPreviewRenderer};
use openrecord_media_core::{FrameRate, VideoFrame};

use crate::common::{byte, canvas, compositor, devices, gradient, hash, image, name};

/// The middle and the 95th percentile of `times`, in milliseconds.
fn summary(mut times: Vec<Duration>) -> String {
    times.sort_unstable();
    let at = |percent: usize| times[(times.len() - 1) * percent / 100].as_secs_f64() * 1_000.0;
    format!("median {:.2} ms, p95 {:.2} ms", at(50), at(95))
}

/// Frames drawn before the measured ones.
const WARM_UP: usize = 5;

fn time(frames: usize, mut draw: impl FnMut(usize)) -> String {
    let mut times = Vec::with_capacity(frames);
    for frame in 0..frames + WARM_UP {
        let started = Instant::now();
        draw(frame);
        if frame >= WARM_UP {
            times.push(started.elapsed());
        }
    }
    summary(times)
}

#[test]
#[ignore = "a measurement: run it alone, in release, with --nocapture"]
fn a_1080p_scene_is_timed_against_the_cpu_reference() {
    // A display that changes on every frame, a still image and a text.
    let displays = [0, 1, 2].map(|seed| image(1920, 1080, move |x, y| hash(x + seed, y)));
    let still = image(800, 600, gradient(800, 600));
    let text = image(900, 120, |x, y| {
        let inside = (x / 6 + y / 9).is_multiple_of(3);
        [255, 255, 255, if inside { 255 } else { byte(x % 40) }]
    });
    let scene = Scene {
        background: [0, 0, 0],
        layers: vec![
            Layer::new(0, Rect::new(0.0, 0.0, 1920.0, 1080.0)),
            Layer::new(1, Rect::new(1400.0, 60.0, 480.0, 360.0)),
            Layer::new(2, Rect::new(80.0, 900.0, 900.0, 120.0)),
        ],
    };
    let sources = |frame: usize| -> Vec<VideoFrame> {
        vec![displays[frame % 3].clone(), still.clone(), text.clone()]
    };
    let pts = |frame: usize| FrameRate::FPS_60.pts(i64::try_from(frame).expect("few frames"));

    let cpu = CpuSceneCompositor::new(canvas(1920, 1080)).expect("reference");
    let spent = time(20, |frame| {
        cpu.compose(&scene, &sources(frame), pts(frame))
            .expect("composed");
    });
    println!("CPU reference, 1920x1080: {spent}");
    for device in devices() {
        let kind = if device.adapter().software {
            "software adapter"
        } else {
            "graphics card"
        };
        let label = format!("{} ({kind}, {})", name(&device), device.adapter().api);
        let mut gpu = compositor(&device, canvas(1920, 1080));
        let before = device.transfers();
        let spent = time(120, |frame| {
            gpu.compose(&scene, &sources(frame), pts(frame))
                .expect("composed");
        });
        println!("{label}, 1920x1080 NV12: {spent}");
        println!("{label}: {:?}", device.transfers().since(&before));
        let preview = WgpuPreviewRenderer::new(device).expect("renderer");
        let mut small = scene.clone();
        for layer in &mut small.layers {
            let Rect {
                x,
                y,
                width,
                height,
            } = layer.rect;
            layer.rect = Rect::new(x / 3.0, y / 3.0, width / 3.0, height / 3.0);
        }
        let spent = time(120, |frame| {
            preview
                .render(&small, &sources(frame), 640, 360)
                .expect("drawn");
        });
        println!("{label}, 640x360 preview: {spent}");
    }
}
