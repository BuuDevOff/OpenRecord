//! Three previews of a 3440×1440 capture, 30 pictures a second for 10 s,
//! on the default hardware adapter: through memory, as before ADR-0355,
//! and on the card. A process each, so that its memory can be read:
//!
//! `cargo test --release -p openrecord-compositor --test
//! previews_on_the_card_measure through_memory -- --ignored --nocapture`,
//! then `on_the_card`. `on_the_card_at_each_rate` draws them as often as
//! canvases of 30 to 240 pictures a second do (ADR-0372).

#![cfg(windows)]
// Counts and durations far below 2^52.
#![allow(clippy::cast_precision_loss)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::program::PreviewRenderer;
use openrecord_compositor::{D3d11PreviewRenderer, Layer, Rect, Scene};
use openrecord_gpu::d3d11::{
    copy_texture, read_texture, write_texture, AdapterPreference, D3d11Device, TexturePool,
    TexturePoolConfig,
};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

const SIZE: (u32, u32) = (3440, 1440);
const PREVIEWS: usize = 3;
const SECONDS: u32 = 10;

fn measure(through_memory: bool, rate: u32) {
    let pictures = SECONDS * rate;
    let capture = D3d11Device::create(AdapterPreference::Default).expect("a hardware adapter");
    let previews: Vec<_> = (0..PREVIEWS)
        .map(|_| {
            let device = if through_memory {
                D3d11Device::create(AdapterPreference::Default).unwrap()
            } else {
                Arc::clone(&capture)
            };
            D3d11PreviewRenderer::new(device).unwrap()
        })
        .collect();
    let pool = TexturePool::new(Arc::clone(&capture), TexturePoolConfig::bgra8(5)).unwrap();
    let blank = vec![90_u8; (SIZE.0 * SIZE.1 * 4) as usize];
    let screen = pool.acquire(SIZE.0, SIZE.1).unwrap();
    write_texture(
        &capture.lock_context(),
        screen.texture(),
        &blank,
        SIZE.0 * 4,
    )
    .unwrap();
    drop(blank);
    let scene = Scene {
        background: [0; 3],
        layers: vec![Layer::new(0, Rect::new(0.0, 69.0, 960.0, 402.0))],
    };
    let (mut busy, mut slowest) = (Duration::ZERO, Duration::ZERO);
    let begun = Instant::now();
    let mut last = None;
    for picture in 0..pictures {
        let due = begun + Duration::from_secs(1) * picture / rate;
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        let started = Instant::now();
        let texture = pool.acquire(SIZE.0, SIZE.1).unwrap();
        let guard = capture.lock_context();
        copy_texture(&guard, texture.texture(), screen.texture()).unwrap();
        let pts = Timestamp::from_nanos(i64::from(picture));
        let (width, height) = SIZE;
        let frame = if through_memory {
            let image = read_texture(&guard, texture.texture()).unwrap();
            VideoFrame::Cpu {
                format: PixelFormat::Bgra8,
                width,
                height,
                stride: image.stride,
                data: Arc::from(image.data.into_boxed_slice()),
                color_space: ColorSpace::SRGB,
                pts,
            }
        } else {
            VideoFrame::Gpu {
                format: PixelFormat::Bgra8,
                width,
                height,
                handle: texture.into_handle(),
                color_space: ColorSpace::SRGB,
                pts,
            }
        };
        drop(guard);
        for preview in &previews {
            let sources = std::slice::from_ref(&frame);
            preview.render(&scene, sources, 960, 540).unwrap();
        }
        last = Some(frame);
        busy += started.elapsed();
        slowest = slowest.max(started.elapsed());
    }
    let moved: u64 = std::iter::once(&capture)
        .chain(previews.iter().map(D3d11PreviewRenderer::device))
        .take(if through_memory { 1 + PREVIEWS } else { 1 })
        .map(|device| {
            let moved = device.transfers();
            moved.upload_bytes + moved.readback_bytes + moved.shown_readback_bytes
        })
        .sum();
    println!(
        "through memory {through_memory}, {rate} a second: {:.1} reached, {:.2} ms a picture \
         (slowest {:.1}), {:.1} MiB a picture over the bus",
        f64::from(pictures) / begun.elapsed().as_secs_f64(),
        busy.as_secs_f64() * 1e3 / f64::from(pictures),
        slowest.as_secs_f64() * 1e3,
        moved as f64 / f64::from(pictures) / 1_048_576.0,
    );
    // Its memory is read from outside meanwhile.
    std::thread::sleep(Duration::from_secs(1));
    drop(last);
}

#[test]
#[ignore = "measurement on the hardware adapter"]
fn through_memory() {
    measure(true, 30);
}

#[test]
#[ignore = "measurement on the hardware adapter"]
fn on_the_card() {
    measure(false, 30);
}

#[test]
#[ignore = "measurement on the hardware adapter"]
fn on_the_card_at_each_rate() {
    for rate in [30, 60, 120, 144, 240] {
        measure(false, rate);
    }
}
