//! Behaviour of the Direct3D 11 compositor as a `FrameConverter`
//! (ADR-0017): storage, refused canvases and frames, output pool limits,
//! and two compositors sharing one device from two threads. Runs on WARP
//! and on the default hardware adapter.

#![cfg(windows)]

use std::sync::Arc;

use openrecord_application::ports::compositor::{CanvasFormat, CompositorError, FrameConverter};
use openrecord_compositor::{CpuConverter, D3d11Compositor};
use openrecord_gpu::d3d11::{
    read_texture, upload_image, AdapterPreference, D3d11Device, PooledTexture, BACKEND,
};
use openrecord_media_core::{
    ColorSpace, FrameStorage, GpuTextureHandle, MatrixCoefficients, PixelFormat, Timestamp,
    VideoFrame,
};

fn devices() -> Vec<Arc<D3d11Device>> {
    let mut devices =
        vec![D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows")];
    match D3d11Device::create(AdapterPreference::Default) {
        Ok(device) => devices.push(device),
        Err(error) => println!("no hardware device ({error}): hardware variant skipped"),
    }
    devices
}

fn canvas(width: u32, height: u32) -> CanvasFormat {
    CanvasFormat {
        width,
        height,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace::BT709_SDR,
    }
}

fn image(width: u32, height: u32, seed: u32) -> VideoFrame {
    let mut data = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            let value = (x.wrapping_mul(7) ^ y.wrapping_mul(13) ^ seed.wrapping_mul(97))
                .wrapping_mul(2_654_435_761);
            let [b, g, r, _] = value.to_le_bytes();
            data.extend_from_slice(&[b, g, r, 255]);
        }
    }
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width,
        height,
        stride: width * 4,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::new(i64::from(seed), 60),
    }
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

/// The NV12 bytes of a GPU frame, laid out as the CPU converter lays them.
fn nv12_bytes(device: &D3d11Device, frame: &VideoFrame) -> Vec<u8> {
    let VideoFrame::Gpu { handle, height, .. } = frame else {
        panic!("GPU frame expected");
    };
    let texture = PooledTexture::from_handle(handle, device).expect("texture of device");
    let image = read_texture(&device.lock_context(), texture.texture()).expect("readback");
    (0..height + height / 2)
        .flat_map(|y| image.row(y).to_vec())
        .collect()
}

fn cpu_bytes(frame: &VideoFrame) -> Vec<u8> {
    let VideoFrame::Cpu { data, .. } = frame else {
        panic!("CPU frame expected");
    };
    data.to_vec()
}

#[test]
fn output_is_gpu_nv12_and_refused_canvases_say_why() {
    for device in devices() {
        let compositor = D3d11Compositor::new(Arc::clone(&device), canvas(64, 36)).unwrap();
        assert_eq!(
            compositor.output_storage(),
            FrameStorage::Gpu { backend: BACKEND }
        );
        assert_eq!(compositor.canvas(), canvas(64, 36));

        let refuse = |format: CanvasFormat| {
            let error = D3d11Compositor::new(Arc::clone(&device), format).unwrap_err();
            assert!(
                matches!(error, CompositorError::Unsupported(_)),
                "{error:?}"
            );
            println!("refused: {error}");
        };
        refuse(CanvasFormat {
            pixel_format: PixelFormat::I420,
            ..canvas(64, 36)
        });
        refuse(canvas(63, 36));
        // Full range is drawn (ADR-0238); a matrix the compositor has no
        // coefficients for is not.
        let mut bt2020 = canvas(64, 36);
        bt2020.color_space.matrix = MatrixCoefficients::Bt2020Ncl;
        refuse(bt2020);
    }
}

#[test]
fn frames_of_another_device_or_a_wrong_description_are_invalid() {
    let devices = devices();
    let device = &devices[0];
    let other = D3d11Device::create(AdapterPreference::Warp).unwrap();
    let mut compositor = D3d11Compositor::new(Arc::clone(device), canvas(64, 36)).unwrap();
    let source = image(32, 18, 1);

    let foreign = on_gpu(&other, &source);
    let error = compositor.convert(&foreign).unwrap_err();
    assert!(
        matches!(error, CompositorError::InvalidFrame(_)),
        "{error:?}"
    );
    println!("another device: {error}");

    // A frame that claims RGBA but holds a BGRA texture.
    let VideoFrame::Gpu { handle, .. } = on_gpu(device, &source) else {
        unreachable!()
    };
    let mislabelled = VideoFrame::Gpu {
        format: PixelFormat::Rgba8,
        width: 32,
        height: 18,
        handle: handle.clone(),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::new(0, 60),
    };
    let error = compositor.convert(&mislabelled).unwrap_err();
    assert!(
        matches!(error, CompositorError::InvalidFrame(_)),
        "{error:?}"
    );

    // A handle of another backend.
    let vulkan = VideoFrame::Gpu {
        format: PixelFormat::Bgra8,
        width: 32,
        height: 18,
        handle: GpuTextureHandle::new("vulkan", Arc::new(0_u32)),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::new(0, 60),
    };
    let error = compositor.convert(&vulkan).unwrap_err();
    assert!(
        matches!(error, CompositorError::InvalidFrame(_)),
        "{error:?}"
    );

    // An empty frame, CPU or GPU, is refused before it is placed.
    let empty = VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: 0,
        height: 0,
        stride: 0,
        data: Arc::from(Vec::new().into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::new(0, 60),
    };
    let error = compositor.convert(&empty).unwrap_err();
    assert!(
        matches!(error, CompositorError::InvalidFrame(_)),
        "{error:?}"
    );
    let error = compositor
        .convert(&VideoFrame::Gpu {
            format: PixelFormat::Bgra8,
            width: 0,
            height: 0,
            handle: handle.clone(),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::new(0, 60),
        })
        .unwrap_err();
    assert!(
        matches!(error, CompositorError::InvalidFrame(_)),
        "{error:?}"
    );

    // NV12 input is not a source format.
    let error = compositor
        .convert(&VideoFrame::Gpu {
            format: PixelFormat::Nv12,
            width: 32,
            height: 18,
            handle,
            color_space: ColorSpace::BT709_SDR,
            pts: Timestamp::new(0, 60),
        })
        .unwrap_err();
    assert!(
        matches!(error, CompositorError::Unsupported(_)),
        "{error:?}"
    );
}

#[test]
fn outputs_return_to_the_pool_and_an_exhausted_pool_is_an_error() {
    for device in devices() {
        let mut compositor =
            D3d11Compositor::with_output_textures(Arc::clone(&device), canvas(64, 36), 1, 2)
                .unwrap();
        let source = on_gpu(&device, &image(64, 36, 2));
        let first = compositor.convert(&source).unwrap();
        let repeat = first.with_pts(Timestamp::new(1, 60));
        let second = compositor.convert(&source).unwrap();
        let error = compositor.convert(&source).unwrap_err();
        assert!(
            matches!(&error, CompositorError::Unsupported(message) if message.contains("exhausted")),
            "{error:?}"
        );
        // The repeat still holds the first texture.
        drop(first);
        assert!(compositor.convert(&source).is_err());
        drop(repeat);
        let third = compositor.convert(&source).expect("a texture came back");
        drop((second, third));
        let stats = compositor.output_stats();
        assert_eq!(stats.created, 2, "{stats:?}");
        assert_eq!(stats.in_use, 0, "{stats:?}");
    }
}

#[test]
fn two_compositors_share_a_device_from_two_threads() {
    const ROUNDS: usize = 40;
    for device in devices() {
        let jobs: Vec<(CanvasFormat, VideoFrame)> = vec![
            (canvas(320, 180), image(640, 400, 3)),
            (canvas(256, 256), image(300, 200, 4)),
        ];
        let workers: Vec<_> = jobs
            .into_iter()
            .map(|(format, source)| {
                let device = Arc::clone(&device);
                std::thread::spawn(move || {
                    let expected =
                        cpu_bytes(&CpuConverter::new(format).unwrap().convert(&source).unwrap());
                    let gpu_source = on_gpu(&device, &source);
                    let mut compositor = D3d11Compositor::new(Arc::clone(&device), format).unwrap();
                    for round in 0..ROUNDS {
                        let out = compositor.convert(&gpu_source).expect("convert");
                        assert_eq!(
                            nv12_bytes(&device, &out),
                            expected,
                            "{}x{} round {round}",
                            format.width,
                            format.height
                        );
                    }
                })
            })
            .collect();
        for worker in workers {
            worker.join().expect("worker");
        }
        println!(
            "{}: two compositors, {ROUNDS} rounds each, every frame bit-exact",
            device.adapter().description
        );
    }
}
