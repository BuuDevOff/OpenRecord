//! What frames cost in transfers on the shared device (ADR-0017,
//! ADR-0128), on WARP: captured textures composited to NV12 cost one GPU
//! copy each (the capture's) and nothing crosses to CPU memory; CPU frames,
//! the bounded fallback, cost one counted upload each.

#![cfg(windows)]

use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::compositor::{CanvasFormat, FrameConverter, Layer, Rect, Scene};
use openrecord_compositor::D3d11Compositor;
use openrecord_gpu::d3d11::{
    copy_region_from, read_texture, upload_image, AdapterPreference, BridgeMode, D3d11Device,
    DeviceBridge, PooledTexture, TexturePool, TexturePoolConfig,
};
use openrecord_gpu::TransferStats;
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

const FRAMES: u64 = 12;
const SURFACE: (u32, u32) = (320, 200);

fn warp() -> Arc<D3d11Device> {
    D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows")
}

fn canvas() -> CanvasFormat {
    CanvasFormat {
        width: 128,
        height: 72,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace::BT709_SDR,
    }
}

fn pixels(width: u32, height: u32) -> Vec<u8> {
    (0..width * height)
        .flat_map(|i| {
            let [b, g, r, _] = i.wrapping_mul(2_654_435_761).to_le_bytes();
            [b, g, r, 255]
        })
        .collect()
}

/// A BGRA texture standing for the surface a capture API hands over.
fn surface(device: &D3d11Device) -> PooledTexture {
    let (width, height) = SURFACE;
    upload_image(
        &device.lock_context(),
        width,
        height,
        PixelFormat::Bgra8,
        &pixels(width, height),
        width * 4,
    )
    .expect("surface")
}

/// What the zero-copy capture does with each surface (ADR-0017): one GPU
/// copy of the kept part into a pooled texture, published as a GPU frame.
fn capture(
    device: &D3d11Device,
    pool: &TexturePool,
    surface: &PooledTexture,
    origin: (u32, u32),
    size: (u32, u32),
    frame: u64,
) -> VideoFrame {
    let pooled = pool
        .acquire(size.0, size.1)
        .expect("a free capture texture");
    let guard = device.lock_context();
    copy_region_from(
        &guard,
        pooled.texture(),
        surface.texture(),
        origin,
        size.0,
        size.1,
    )
    .expect("capture copy");
    guard.flush();
    drop(guard);
    VideoFrame::Gpu {
        format: PixelFormat::Bgra8,
        width: size.0,
        height: size.1,
        handle: pooled.into_handle(),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::new(i64::try_from(frame).unwrap(), 60),
    }
}

fn assert_nv12_on(device: &D3d11Device, frame: &VideoFrame) {
    let VideoFrame::Gpu { format, handle, .. } = frame else {
        panic!("the compositor outputs GPU frames");
    };
    assert_eq!(*format, PixelFormat::Nv12);
    PooledTexture::from_handle(handle, device).expect("an output texture of the shared device");
}

#[test]
fn captured_frames_reach_nv12_with_one_gpu_copy_each_and_no_cpu_transfer() {
    let device = warp();
    let surface = surface(&device);
    let pool = TexturePool::new(Arc::clone(&device), TexturePoolConfig::bgra8(4)).unwrap();
    let mut compositor = D3d11Compositor::new(Arc::clone(&device), canvas()).unwrap();
    // Setup uploaded the surface; only the frames are measured.
    let before = device.transfers();

    let mut last = None;
    for frame in 0..FRAMES {
        let captured = capture(&device, &pool, &surface, (0, 0), SURFACE, frame);
        let output = compositor.convert(&captured).expect("fit to the canvas");
        assert_nv12_on(&device, &output);
        last = Some(output);
    }
    let run = device.transfers().since(&before);
    assert_eq!(run.gpu_copies, FRAMES, "{run:?}");
    assert_eq!(
        run.gpu_copy_bytes,
        FRAMES * u64::from(SURFACE.0 * SURFACE.1 * 4)
    );
    assert_eq!(run.readbacks, 0, "{run:?}");
    assert_eq!(run.uploads, 0, "{run:?}");
    let per_frame = run.per_frame(FRAMES).unwrap();
    assert!((per_frame.gpu_copies - 1.0).abs() < f64::EPSILON);
    assert!(per_frame.cpu_transfers.abs() < f64::EPSILON);
    assert!(per_frame.cpu_bytes.abs() < f64::EPSILON);
    assert_eq!(per_frame.cpu_time, Duration::ZERO);

    // Positive control: reading the last output back is seen.
    let Some(VideoFrame::Gpu { handle, .. }) = last else {
        unreachable!("frames were rendered");
    };
    let texture = PooledTexture::from_handle(&handle, &device).unwrap();
    let image = read_texture(&device.lock_context(), texture.texture()).unwrap();
    let control = device.transfers().since(&before);
    assert_eq!(control.readbacks, 1);
    assert_eq!(control.readback_bytes, image.data.len() as u64);
}

#[test]
fn a_scene_of_captured_regions_moves_nothing_to_the_cpu() {
    let device = warp();
    let surface = surface(&device);
    let pool = TexturePool::new(Arc::clone(&device), TexturePoolConfig::bgra8(4)).unwrap();
    let corner = TexturePool::new(Arc::clone(&device), TexturePoolConfig::bgra8(4)).unwrap();
    let mut compositor = D3d11Compositor::new(Arc::clone(&device), canvas()).unwrap();
    let scene = Scene {
        background: [16, 32, 48],
        layers: vec![
            Layer::new(0, Rect::new(0.0, 0.0, 128.0, 72.0)),
            Layer {
                rotation_degrees: 15.0,
                opacity: 0.7,
                ..Layer::new(1, Rect::new(70.0, 30.0, 48.0, 30.0))
            },
        ],
    };
    let before = device.transfers();
    for frame in 0..FRAMES {
        let display = capture(&device, &pool, &surface, (0, 0), SURFACE, frame);
        let region = capture(&device, &corner, &surface, (200, 120), (96, 64), frame);
        let pts = Timestamp::new(i64::try_from(frame).unwrap(), 60);
        let output = compositor
            .compose(&scene, &[display, region], pts)
            .expect("scene");
        assert_nv12_on(&device, &output);
    }
    let run = device.transfers().since(&before);
    assert_eq!(run.gpu_copies, 2 * FRAMES, "two captured sources per frame");
    assert_eq!(
        run.gpu_copy_bytes,
        FRAMES * u64::from(SURFACE.0 * SURFACE.1 * 4 + 96 * 64 * 4)
    );
    assert!(run.is_zero_copy(), "{run:?}");
}

#[test]
fn cpu_frames_cost_one_counted_upload_each() {
    let device = warp();
    let mut compositor = D3d11Compositor::new(Arc::clone(&device), canvas()).unwrap();
    let (width, height) = (160, 90);
    let data: Arc<[u8]> = Arc::from(pixels(width, height).into_boxed_slice());
    let before = device.transfers();
    for frame in 0..FRAMES {
        let cpu = VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width,
            height,
            stride: width * 4,
            data: Arc::clone(&data),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::new(i64::try_from(frame).unwrap(), 60),
        };
        let output = compositor.convert(&cpu).expect("fit to the canvas");
        assert_nv12_on(&device, &output);
    }
    let run = device.transfers().since(&before);
    assert_eq!(
        run,
        TransferStats {
            uploads: FRAMES,
            upload_bytes: FRAMES * u64::from(width * height * 4),
            upload_time: run.upload_time,
            ..TransferStats::default()
        }
    );
    let per_frame = run.per_frame(FRAMES).unwrap();
    assert!((per_frame.cpu_transfers - 1.0).abs() < f64::EPSILON);
    assert!((per_frame.cpu_bytes - f64::from(width * height * 4)).abs() < f64::EPSILON);
    println!(
        "CPU fallback on WARP: {:.0} bytes and {:?} of upload per {width}x{height} frame",
        per_frame.cpu_bytes, per_frame.cpu_time
    );
}

#[test]
fn frames_bridged_from_a_capture_device_reach_nv12_on_another_device_without_cpu_transfer() {
    let (capture_device, compositor_device) = (warp(), warp());
    let surface = surface(&capture_device);
    let pool = TexturePool::new(Arc::clone(&capture_device), TexturePoolConfig::bgra8(4)).unwrap();
    let mut bridge = DeviceBridge::new(
        Arc::clone(&capture_device),
        Arc::clone(&compositor_device),
        4,
    )
    .unwrap();
    assert_eq!(bridge.mode(), &BridgeMode::SharedTexture);
    let mut compositor = D3d11Compositor::new(Arc::clone(&compositor_device), canvas()).unwrap();
    let before = (capture_device.transfers(), compositor_device.transfers());

    for frame in 0..FRAMES {
        let captured = capture(&capture_device, &pool, &surface, (0, 0), SURFACE, frame);
        let VideoFrame::Gpu {
            format,
            width,
            height,
            handle,
            color_space,
            pts,
        } = captured
        else {
            unreachable!("capture delivers GPU frames");
        };
        let texture = PooledTexture::from_handle(&handle, &capture_device).unwrap();
        let bridged = VideoFrame::Gpu {
            format,
            width,
            height,
            handle: bridge.transfer(texture).expect("bridge").into_handle(),
            color_space,
            pts,
        };
        let output = compositor.convert(&bridged).expect("fit to the canvas");
        assert_nv12_on(&compositor_device, &output);
    }

    let frame_bytes = u64::from(SURFACE.0 * SURFACE.1 * 4);
    let on_capture = capture_device.transfers().since(&before.0);
    let on_compositor = compositor_device.transfers().since(&before.1);
    // The capture copy and the copy into the shared texture.
    assert_eq!(on_capture.gpu_copies, 2 * FRAMES, "{on_capture:?}");
    assert_eq!(on_capture.gpu_copy_bytes, 2 * FRAMES * frame_bytes);
    // The copy out of the shared texture.
    assert_eq!(on_compositor.gpu_copies, FRAMES, "{on_compositor:?}");
    assert!(on_capture.is_zero_copy(), "{on_capture:?}");
    assert!(on_compositor.is_zero_copy(), "{on_compositor:?}");
}
