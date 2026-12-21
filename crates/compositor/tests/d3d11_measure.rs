//! GPU time of the Direct3D 11 compositor at 1920x1080 and 3440x1440
//! (ADR-0017). A measurement, not a check: run it in release on the
//! hardware adapter.
//!
//! ```text
//! cargo test --release -p openrecord-compositor --test d3d11_measure -- --ignored --nocapture
//! ```
//!
//! For each case, 300 frames are timed one at a time (after 30 warm-up
//! frames):
//!
//! - GPU composite: the fit scale pass, or every layer of the scene (both
//!   scenes and their mix for a transition), from timestamp queries;
//! - GPU convert: the NV12 luma and chroma passes, likewise;
//! - CPU submit: wall time of `convert` or `compose` on the calling thread
//!   (views, constants, draws, flush), before any wait.
//!
//! A sustained run then submits 300 frames back to back without waiting,
//! reads the last one back (which waits until the GPU has run every frame)
//! and reports wall time per frame, readback included. The CPU compositors
//! run a few frames of the same work for comparison.

#![cfg(windows)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::compositor::{CanvasFormat, FrameConverter};
use openrecord_compositor::{
    CpuConverter, CpuSceneCompositor, Crop, D3d11Compositor, GpuPassTimes, Layer, Rect, Scene,
    TransitionKind, WipeDirection,
};
use openrecord_gpu::d3d11::{
    compile_compositor_shaders, read_texture, upload_image, AdapterPreference, D3d11Device,
    PooledTexture,
};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

const WARM_UP: usize = 30;
const FRAMES: usize = 300;
const CPU_FRAMES: usize = 5;

fn canvas(width: u32, height: u32) -> CanvasFormat {
    CanvasFormat {
        width,
        height,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace::BT709_SDR,
    }
}

fn image(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> VideoFrame {
    let mut data = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            let [r, g, b, a] = pixel(x, y);
            data.extend_from_slice(&[b, g, r, a]);
        }
    }
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width,
        height,
        stride: width * 4,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::new(0, 60),
    }
}

fn hash(x: u32, y: u32) -> [u8; 4] {
    let value = (x.wrapping_mul(7) ^ y.wrapping_mul(13)).wrapping_mul(2_654_435_761);
    let [red, green, blue, _] = value.to_le_bytes();
    [red, green, blue, 255]
}

fn byte(value: u32) -> u8 {
    u8::try_from(value.min(255)).unwrap_or(u8::MAX)
}

fn on_gpu(device: &D3d11Device, frame: &VideoFrame) -> VideoFrame {
    let VideoFrame::Cpu {
        format,
        width,
        height,
        stride,
        data,
        color_space,
        pts,
    } = frame
    else {
        panic!("CPU frame expected");
    };
    let guard = device.lock_context();
    let texture = upload_image(&guard, *width, *height, *format, data, *stride).expect("upload");
    drop(guard);
    VideoFrame::Gpu {
        format: *format,
        width: *width,
        height: *height,
        handle: texture.into_handle(),
        color_space: *color_space,
        pts: *pts,
    }
}

/// The four-layer scene of the parity test, scaled to a canvas.
#[allow(clippy::cast_precision_loss)]
fn four_layers(width: u32, height: u32) -> Scene {
    let (w, h) = (width as f32, height as f32);
    Scene {
        background: [16, 16, 16],
        layers: vec![
            // The display capture over the whole canvas (area, downscaled).
            Layer::new(0, Rect::new(0.0, 0.0, w, h)),
            // A camera-sized source in a corner (bilinear, upscaled).
            Layer::new(1, Rect::new(w * 0.6, h * 0.6, w * 0.35, h * 0.35)),
            // A translucent overlay, rotated.
            Layer {
                rotation_degrees: -15.0,
                opacity: 0.8,
                ..Layer::new(2, Rect::new(w * 0.3, h * 0.3, w * 0.3, h * 0.3))
            },
            // A cropped region of the capture, 1:1, at a fractional position.
            Layer {
                crop: Some(Crop {
                    x: 1000,
                    y: 500,
                    width: 400,
                    height: 200,
                }),
                opacity: 0.6,
                ..Layer::new(0, Rect::new(w * 0.05 + 0.25, h * 0.05 + 0.5, 400.0, 200.0))
            },
        ],
    }
}

#[derive(Debug)]
struct Summary {
    count: usize,
    mean: Duration,
    p50: Duration,
    p95: Duration,
    max: Duration,
}

impl Summary {
    fn of(mut samples: Vec<Duration>) -> Self {
        samples.sort_unstable();
        let count = samples.len();
        let at = |q: f64| {
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                clippy::cast_precision_loss
            )]
            let index = ((count as f64 - 1.0) * q).round() as usize;
            samples[index]
        };
        let total: Duration = samples.iter().sum();
        Self {
            count,
            mean: total / u32::try_from(count.max(1)).unwrap_or(u32::MAX),
            p50: at(0.5),
            p95: at(0.95),
            max: samples[count - 1],
        }
    }
}

impl std::fmt::Display for Summary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "mean {:?}, p50 {:?}, p95 {:?}, max {:?} ({} frames)",
            self.mean, self.p50, self.p95, self.max, self.count
        )
    }
}

fn timed(times: GpuPassTimes, composite: &mut Vec<Duration>, convert: &mut Vec<Duration>) {
    composite.extend(times.composite.into_iter().flatten());
    convert.extend(times.convert.into_iter().flatten());
}

/// Time `render` frame by frame, then sustained, on `compositor`.
fn measure(
    label: &str,
    compositor: &mut D3d11Compositor,
    mut render: impl FnMut(&mut D3d11Compositor) -> VideoFrame,
) {
    for _ in 0..WARM_UP {
        drop(render(compositor));
    }
    compositor.enable_gpu_timing().expect("timing");
    let (mut composite, mut convert, mut submit) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..FRAMES {
        let started = Instant::now();
        let frame = render(compositor);
        submit.push(started.elapsed());
        drop(frame);
        timed(
            compositor.gpu_times(true).expect("GPU times"),
            &mut composite,
            &mut convert,
        );
    }
    println!("{label}: GPU composite {}", Summary::of(composite));
    println!("{label}: GPU convert   {}", Summary::of(convert));
    println!("{label}: CPU submit    {}", Summary::of(submit));

    let device = Arc::clone(compositor.device());
    let started = Instant::now();
    let mut last = None;
    for _ in 0..FRAMES {
        last = Some(render(compositor));
    }
    // The timing queries may have skipped the last frames (every slot
    // busy), so waiting on them proves nothing. Mapping a copy of the last
    // frame waits until the GPU has run every command before it.
    let Some(VideoFrame::Gpu { handle, .. }) = &last else {
        panic!("GPU frame expected");
    };
    let texture = PooledTexture::from_handle(handle, &device).expect("texture of device");
    let read_started = Instant::now();
    drop(read_texture(&device.lock_context(), texture.texture()).expect("readback"));
    let readback = read_started.elapsed();
    let elapsed = started.elapsed();
    drop(last);
    drop(compositor.gpu_times(true).expect("drain"));
    println!(
        "{label}: sustained {FRAMES} frames back to back in {elapsed:?}, {:?} per frame, \
         final readback {readback:?} included (output pool {:?})",
        elapsed / u32::try_from(FRAMES).unwrap_or(1),
        compositor.output_stats()
    );
}

fn cpu_time(mut render: impl FnMut()) -> Duration {
    render();
    let started = Instant::now();
    for _ in 0..CPU_FRAMES {
        render();
    }
    started.elapsed() / u32::try_from(CPU_FRAMES).unwrap_or(1)
}

#[test]
#[ignore = "measurement; run with --release -- --ignored --nocapture"]
fn measure_gpu_composite_and_conversion() {
    let started = Instant::now();
    let compile = compile_compositor_shaders().expect("shaders");
    println!(
        "shaders: compiled in {compile:?} (first call in this process took {:?})",
        started.elapsed()
    );
    let device = D3d11Device::create(AdapterPreference::Default).expect("hardware device");
    let adapter = device.adapter();
    println!(
        "device {}: {} (vendor {:#06x}), feature level {:?}",
        device.id(),
        adapter.description,
        adapter.vendor_id,
        device.feature_level()
    );

    let display = image(3440, 1440, hash);
    let camera = image(1280, 720, |x, y| {
        [byte(x * 255 / 1279), byte(y * 255 / 719), 128, 255]
    });
    let overlay = image(640, 360, |x, y| {
        let [r, g, b, _] = hash(x, y);
        [r, g, b, byte(x * 255 / 639)]
    });
    let cpu_sources = [display.clone(), camera.clone(), overlay.clone()];
    let gpu_sources: Vec<VideoFrame> = cpu_sources.iter().map(|s| on_gpu(&device, s)).collect();

    for (width, height) in [(1920, 1080), (3440, 1440)] {
        let created = Instant::now();
        let mut compositor =
            D3d11Compositor::new(Arc::clone(&device), canvas(width, height)).expect("compositor");
        println!(
            "\ncanvas {width}x{height} NV12: compositor created in {:?}",
            created.elapsed()
        );

        let source = &gpu_sources[0];
        measure(
            &format!("fit 3440x1440 -> {width}x{height}"),
            &mut compositor,
            |compositor| compositor.convert(source).expect("fit"),
        );
        let scene = four_layers(width, height);
        measure(
            &format!("4-layer scene on {width}x{height}"),
            &mut compositor,
            |compositor| {
                compositor
                    .compose(&scene, &gpu_sources, Timestamp::new(0, 60))
                    .expect("scene")
            },
        );
        // A transition draws both scenes, mixes them, then converts
        // (ADR-0079): the 4-layer scene to a 2-layer one, midway.
        let other = Scene {
            background: [200, 40, 40],
            layers: scene.layers[..2].to_vec(),
        };
        for (name, kind) in [
            ("fade", TransitionKind::Fade),
            (
                "soft wipe",
                TransitionKind::Wipe {
                    direction: WipeDirection::Right,
                    softness: 0.1,
                },
            ),
        ] {
            measure(
                &format!("{name} from the 4-layer scene to a 2-layer one on {width}x{height}"),
                &mut compositor,
                |compositor| {
                    compositor
                        .compose_transition(
                            kind,
                            0.5,
                            &scene,
                            &other,
                            &gpu_sources,
                            Timestamp::new(0, 60),
                        )
                        .expect("transition")
                },
            );
        }

        let mut converter = CpuConverter::new(canvas(width, height)).unwrap();
        println!(
            "CPU reference: CpuConverter fit 3440x1440 -> {width}x{height}: {:?} per frame",
            cpu_time(|| drop(converter.convert(&display).unwrap()))
        );
        let reference = CpuSceneCompositor::new(canvas(width, height)).unwrap();
        println!(
            "CPU reference: CpuSceneCompositor 4-layer scene on {width}x{height}: {:?} per frame",
            cpu_time(|| drop(
                reference
                    .compose(&scene, &cpu_sources, Timestamp::new(0, 60))
                    .unwrap()
            ))
        );
    }
}
