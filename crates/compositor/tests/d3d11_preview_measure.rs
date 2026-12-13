//! Program preview timings on Direct3D 11, for `docs/benchmarks.md`
//! (ADR-0030).
//!
//! A 3440 × 1440 display fitted into previews of 640 × 360, 1280 × 720,
//! 1920 × 1080 and 2560 × 1440, on the default hardware adapter. For each
//! size, 300 frames after 30 to warm up, with the display as a GPU texture
//! (as a capture on the same device delivers it; the capture's own copy is
//! not timed) and as a CPU frame (as the read-back capture delivers it,
//! uploaded for every frame):
//!
//! - GPU: drawing the layers (`composite`) and making the BGRA rows and
//!   copying them to the staging ring (`convert`), from timestamp queries.
//!   An upload's GPU work is in neither.
//! - submit: CPU time of `submit`, uploads included.
//! - map: from `submit` returning to the rows mapped, the wait for the GPU
//!   included; copy: copying the mapped rows out.
//! - render: `render` as the preview service calls it, which returns new
//!   rows each frame; publish: the copy of those rows into an `Arc<[u8]>`
//!   that the service makes; end to end: both.
//!
//! Then the throughput at 1920 × 1080 from four animated 3440 × 1440 GPU
//! textures, one copied into the display texture before each frame,
//! unthrottled for 10 s (`OPENRECORD_PREVIEW_SECONDS`): pipelined (submit
//! frame N, read frame N − 1, ring of three) and blocking (`render`).
//!
//! ```text
//! cargo test --release -p openrecord-compositor --test d3d11_preview_measure -- --ignored --nocapture --test-threads=1
//! ```

#![cfg(windows)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::program::PreviewRenderer;
use openrecord_compositor::{D3d11PreviewRenderer, Layer, ReadWait, Rect, Scene, Summary};
use openrecord_gpu::d3d11::{
    copy_texture, upload_image, AdapterPreference, D3d11Device, PooledTexture,
};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

const SIZES: [(u32, u32); 4] = [(640, 360), (1280, 720), (1920, 1080), (2560, 1440)];
const DISPLAY: (u32, u32) = (3440, 1440);
const WARM_UP: usize = 30;
const FRAMES: usize = 300;
const PATTERNS: usize = 4;

fn seconds() -> Duration {
    let seconds = std::env::var("OPENRECORD_PREVIEW_SECONDS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(10);
    Duration::from_secs(seconds)
}

/// A 3440 × 1440 BGRA pattern, different for each `index`.
fn pattern(index: u32) -> Vec<u8> {
    let (width, height) = DISPLAY;
    let mut data = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            let value = (x.wrapping_mul(7) ^ y.wrapping_mul(13))
                .wrapping_add(index.wrapping_mul(977))
                .wrapping_mul(2_654_435_761);
            let [blue, green, red, _] = value.to_le_bytes();
            data.extend_from_slice(&[blue, green, red, 255]);
        }
    }
    data
}

fn cpu_frame(data: &[u8]) -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: DISPLAY.0,
        height: DISPLAY.1,
        stride: DISPLAY.0 * 4,
        data: Arc::from(data),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

/// The animated display on `device`: pattern textures, and the texture a
/// capture would deliver, which `next` refreshes from them.
struct GpuDisplay {
    device: Arc<D3d11Device>,
    patterns: Vec<PooledTexture>,
    frame: VideoFrame,
    shown: usize,
}

impl GpuDisplay {
    fn new(device: &Arc<D3d11Device>, patterns: &[Vec<u8>]) -> Self {
        let (width, height) = DISPLAY;
        let guard = device.lock_context();
        let upload = |data: &[u8]| {
            upload_image(&guard, width, height, PixelFormat::Bgra8, data, width * 4)
                .expect("upload")
        };
        let textures: Vec<PooledTexture> = patterns.iter().map(|data| upload(data)).collect();
        let captured = upload(&patterns[0]);
        drop(guard);
        let frame = VideoFrame::Gpu {
            format: PixelFormat::Bgra8,
            width,
            height,
            handle: captured.into_handle(),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(0),
        };
        Self {
            device: Arc::clone(device),
            patterns: textures,
            frame,
            shown: 0,
        }
    }

    /// Copy the next pattern into the display texture, as a capture would.
    fn next(&mut self) {
        self.shown += 1;
        let VideoFrame::Gpu { handle, .. } = &self.frame else {
            unreachable!("a GPU frame");
        };
        let target = PooledTexture::from_handle(handle, &self.device).expect("own texture");
        let source = &self.patterns[self.shown % self.patterns.len()];
        let guard = self.device.lock_context();
        copy_texture(&guard, target.texture(), source.texture()).expect("copy");
    }
}

/// The display fitted into a `width` × `height` preview.
#[allow(clippy::cast_precision_loss)]
fn fitted(width: u32, height: u32) -> Scene {
    let drawn = width as f32 * DISPLAY.1 as f32 / DISPLAY.0 as f32;
    let top = (height as f32 - drawn) / 2.0;
    Scene {
        background: [0, 0, 0],
        layers: vec![Layer::new(0, Rect::new(0.0, top, width as f32, drawn))],
    }
}

#[allow(clippy::cast_precision_loss)]
fn line(name: &str, summary: Summary) -> String {
    format!(
        "{name}: mean {:.3} ms, p95 {:.3} ms, max {:.3} ms",
        summary.mean_us as f64 / 1000.0,
        summary.p95_us as f64 / 1000.0,
        summary.max_us as f64 / 1000.0
    )
}

/// What the frames of one size and source measured.
#[derive(Default)]
struct Samples {
    composite: Vec<Duration>,
    convert: Vec<Duration>,
    submit: Vec<Duration>,
    map: Vec<Duration>,
    copy: Vec<Duration>,
    render: Vec<Duration>,
    publish: Vec<Duration>,
    end_to_end: Vec<Duration>,
}

impl Samples {
    fn print(&self, label: &str) {
        println!("{label}");
        println!("  {}", line("GPU composite", Summary::of(&self.composite)));
        println!(
            "  {}",
            line("GPU convert + copy", Summary::of(&self.convert))
        );
        println!("  {}", line("CPU submit", Summary::of(&self.submit)));
        println!(
            "  {}",
            line("submit -> rows mapped", Summary::of(&self.map))
        );
        println!("  {}", line("rows copied out", Summary::of(&self.copy)));
        println!(
            "  {}",
            line("render (new rows each frame)", Summary::of(&self.render))
        );
        println!(
            "  {}",
            line("publish copy into an Arc", Summary::of(&self.publish))
        );
        println!(
            "  {}",
            line(
                "end to end (render + publish copy)",
                Summary::of(&self.end_to_end)
            )
        );
    }
}

/// `FRAMES` frames of `scene` at `size`; `refresh` changes the source
/// before each one.
fn measure(
    renderer: &D3d11PreviewRenderer,
    scene: &Scene,
    size: (u32, u32),
    refresh: &mut dyn FnMut() -> VideoFrame,
) -> Samples {
    let (width, height) = size;
    let mut samples = Samples::default();
    let mut rows = Vec::new();
    for index in 0..WARM_UP + FRAMES {
        let source = [refresh()];
        let kept = index >= WARM_UP;
        // Submit and read, timed apart.
        let started = Instant::now();
        let ticket = renderer.submit(scene, &source, width, height).unwrap();
        let submitted = started.elapsed();
        assert!(renderer.read(ticket, &mut rows, ReadWait::Block).unwrap());
        let stats = renderer.stats().engine;
        // The service's path: render, then publish a copy.
        let source = [refresh()];
        let started = Instant::now();
        let bgra = renderer.render(scene, &source, width, height).unwrap();
        let render_time = started.elapsed();
        let published: Arc<[u8]> = Arc::from(bgra.into_boxed_slice());
        let end_to_end = started.elapsed();
        assert_eq!(published.len(), width as usize * height as usize * 4);
        let times = renderer.gpu_times(false).unwrap();
        if kept {
            samples.submit.push(submitted);
            samples.map.push(stats.last_map);
            samples.copy.push(stats.last_copy);
            samples.render.push(render_time);
            samples.publish.push(end_to_end.saturating_sub(render_time));
            samples.end_to_end.push(end_to_end);
            samples
                .composite
                .extend(times.composite.into_iter().flatten());
            samples.convert.extend(times.convert.into_iter().flatten());
        }
    }
    let times = renderer.gpu_times(true).unwrap();
    samples
        .composite
        .extend(times.composite.into_iter().flatten());
    samples.convert.extend(times.convert.into_iter().flatten());
    samples
}

#[test]
#[ignore = "measurement; run in release with --ignored --nocapture --test-threads=1"]
fn preview_stage_times_on_the_gpu() {
    let device = D3d11Device::create(AdapterPreference::Default).expect("a hardware device");
    println!(
        "adapter: {}; build: {}",
        device.adapter().description,
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );
    let patterns: Vec<Vec<u8>> = (0..2).map(pattern).collect();
    let cpu_frames: Vec<VideoFrame> = patterns.iter().map(|data| cpu_frame(data)).collect();
    let mut display = GpuDisplay::new(&device, &patterns);
    for size in SIZES {
        let scene = fitted(size.0, size.1);
        let renderer = D3d11PreviewRenderer::new(Arc::clone(&device)).unwrap();
        renderer.enable_gpu_timing().unwrap();
        let gpu = measure(&renderer, &scene, size, &mut || {
            display.next();
            display.frame.clone()
        });
        gpu.print(&format!(
            "3440x1440 GPU texture -> {}x{} preview ({FRAMES} frames)",
            size.0, size.1
        ));

        let renderer = D3d11PreviewRenderer::new(Arc::clone(&device)).unwrap();
        renderer.enable_gpu_timing().unwrap();
        let mut next = 0;
        let cpu = measure(&renderer, &scene, size, &mut || {
            next += 1;
            cpu_frames[next % cpu_frames.len()].clone()
        });
        let stats = renderer.stats();
        assert_eq!(stats.reused, 0, "every CPU frame is new");
        cpu.print(&format!(
            "3440x1440 CPU frame, uploaded each frame -> {}x{} preview ({FRAMES} frames)",
            size.0, size.1
        ));
    }
}

/// `frames` in `elapsed`, as "N frames in S s = F fps, M ms a frame".
#[allow(clippy::cast_precision_loss)]
fn rate(frames: u64, elapsed: Duration) -> String {
    let seconds = elapsed.as_secs_f64();
    format!(
        "{frames} frames in {seconds:.2} s = {:.0} fps, {:.3} ms a frame",
        frames as f64 / seconds,
        seconds * 1000.0 / frames.max(1) as f64
    )
}

#[test]
#[ignore = "measurement; run in release with --ignored --nocapture --test-threads=1"]
fn preview_throughput_at_1080p() {
    let device = D3d11Device::create(AdapterPreference::Default).expect("a hardware device");
    println!("adapter: {}", device.adapter().description);
    let patterns: Vec<Vec<u8>> = (0..u32::try_from(PATTERNS).unwrap()).map(pattern).collect();
    let mut display = GpuDisplay::new(&device, &patterns);
    let (width, height) = (1920, 1080);
    let scene = fitted(width, height);
    let duration = seconds();

    let renderer = D3d11PreviewRenderer::with_ring_depth(Arc::clone(&device), 3).unwrap();
    let mut rows = Vec::new();
    let mut pending = None;
    let mut frames_read = 0_u64;
    let started = Instant::now();
    while started.elapsed() < duration {
        display.next();
        let ticket = renderer
            .submit(&scene, std::slice::from_ref(&display.frame), width, height)
            .unwrap();
        if let Some(previous) = pending.replace(ticket) {
            assert!(renderer.read(previous, &mut rows, ReadWait::Block).unwrap());
            frames_read += 1;
        }
    }
    if let Some(last) = pending {
        assert!(renderer.read(last, &mut rows, ReadWait::Block).unwrap());
        frames_read += 1;
    }
    let elapsed = started.elapsed();
    let stats = renderer.stats().engine;
    assert_eq!(stats.overwritten, 0);
    println!(
        "pipelined (submit N, read N-1): {}; {} reads waited",
        rate(frames_read, elapsed),
        stats.waited
    );

    let mut blocking_frames = 0_u64;
    let started = Instant::now();
    while started.elapsed() < duration {
        display.next();
        let rows = renderer
            .render(&scene, std::slice::from_ref(&display.frame), width, height)
            .unwrap();
        assert_eq!(rows.len(), width as usize * height as usize * 4);
        blocking_frames += 1;
    }
    let elapsed = started.elapsed();
    println!("blocking (render): {}", rate(blocking_frames, elapsed));
}
