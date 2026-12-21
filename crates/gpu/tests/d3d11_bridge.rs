//! Frames handed from one Direct3D 11 device to another (ADR-0128), on two
//! WARP devices: through a keyed-mutex shared texture with GPU copies only,
//! and through the counted CPU fallback.

#![cfg(windows)]

use std::sync::Arc;

use openrecord_gpu::d3d11::{
    read_texture, upload_image, AdapterPreference, BridgeMode, D3d11Device, DeviceBridge,
    PooledTexture, TexturePool, TexturePoolConfig,
};
use openrecord_gpu::{GpuError, TransferStats};
use openrecord_media_core::PixelFormat;

const FRAMES: u64 = 10;

fn warp() -> Arc<D3d11Device> {
    D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows")
}

/// BGRA pixels that depend on position and `seed`.
fn pixels(width: u32, height: u32, seed: u32) -> Vec<u8> {
    (0..width * height)
        .flat_map(|i| {
            let [b, g, r, _] = (i ^ seed.wrapping_mul(0x9E37_79B9))
                .wrapping_mul(2_654_435_761)
                .to_le_bytes();
            [b, g, r, 255]
        })
        .collect()
}

fn image(device: &D3d11Device, width: u32, height: u32, seed: u32) -> PooledTexture {
    upload_image(
        &device.lock_context(),
        width,
        height,
        PixelFormat::Bgra8,
        &pixels(width, height, seed),
        width * 4,
    )
    .expect("source image")
}

fn assert_holds(device: &D3d11Device, texture: &PooledTexture, seed: u32) {
    assert_eq!(texture.device_id(), device.id());
    let (width, height) = texture.size();
    let read = read_texture(&device.lock_context(), texture.texture()).expect("readback");
    let expected = pixels(width, height, seed);
    for y in 0..height {
        let row = (y * width * 4) as usize..((y + 1) * width * 4) as usize;
        assert_eq!(read.row(y), &expected[row], "row {y} of seed {seed}");
    }
}

#[test]
fn two_devices_of_one_adapter_share_frames_with_gpu_copies_only() {
    let (source, target) = (warp(), warp());
    let mut bridge = DeviceBridge::new(Arc::clone(&source), Arc::clone(&target), 3).unwrap();
    assert_eq!(bridge.mode(), &BridgeMode::SharedTexture);

    let inputs: Vec<_> = (0..FRAMES)
        .map(|seed| image(&source, 96, 54, u32::try_from(seed).unwrap()))
        .collect();
    let (source_before, target_before) = (source.transfers(), target.transfers());
    let mut outputs = Vec::new();
    for input in &inputs {
        let output = bridge.transfer(input).expect("shared transfer");
        // Downstream keeps only the latest frame.
        outputs.clear();
        outputs.push(output);
    }
    let on_source = source.transfers().since(&source_before);
    let on_target = target.transfers().since(&target_before);
    let frame_bytes = 96 * 54 * 4;
    assert_eq!(
        on_source,
        TransferStats {
            gpu_copies: FRAMES,
            gpu_copy_bytes: FRAMES * frame_bytes,
            ..TransferStats::default()
        }
    );
    assert_eq!(
        on_target,
        TransferStats {
            gpu_copies: FRAMES,
            gpu_copy_bytes: FRAMES * frame_bytes,
            ..TransferStats::default()
        }
    );
    // The last frame arrived intact.
    assert_holds(&target, &outputs[0], u32::try_from(FRAMES - 1).unwrap());

    // Every frame, not just the last, carries its own pixels.
    for (seed, input) in inputs.iter().enumerate().take(3) {
        let output = bridge.transfer(input).unwrap();
        assert_holds(&target, &output, u32::try_from(seed).unwrap());
    }
}

#[test]
fn the_cpu_fallback_counts_one_readback_and_one_upload_per_frame() {
    let (source, target) = (warp(), warp());
    let mut bridge = DeviceBridge::cpu_copy(Arc::clone(&source), Arc::clone(&target), 3).unwrap();
    assert!(matches!(bridge.mode(), BridgeMode::CpuCopy { .. }));

    let input = image(&source, 64, 40, 5);
    let (source_before, target_before) = (source.transfers(), target.transfers());
    for _ in 0..FRAMES {
        let output = bridge.transfer(&input).expect("CPU transfer");
        drop(output);
    }
    let on_source = source.transfers().since(&source_before);
    let on_target = target.transfers().since(&target_before);
    assert_eq!((on_source.readbacks, on_source.uploads), (FRAMES, 0));
    assert_eq!(on_source.gpu_copies, 0);
    assert!(on_source.readback_bytes >= FRAMES * 64 * 40 * 4);
    assert_eq!((on_target.uploads, on_target.readbacks), (FRAMES, 0));
    assert!(on_target.upload_bytes >= FRAMES * 64 * 40 * 4);

    let output = bridge.transfer(&input).unwrap();
    assert_holds(&target, &output, 5);
}

#[test]
fn sizes_and_formats_can_change_between_frames() {
    let (source, target) = (warp(), warp());
    let mut bridge = DeviceBridge::new(Arc::clone(&source), Arc::clone(&target), 2).unwrap();
    let small = image(&source, 16, 8, 1);
    let large = image(&source, 40, 30, 2);
    let rgba = upload_image(
        &source.lock_context(),
        12,
        12,
        PixelFormat::Rgba8,
        &pixels(12, 12, 3),
        12 * 4,
    )
    .unwrap();
    for _ in 0..2 {
        assert_holds(&target, &bridge.transfer(&small).unwrap(), 1);
        assert_holds(&target, &bridge.transfer(&large).unwrap(), 2);
        let output = bridge.transfer(&rgba).unwrap();
        assert_eq!(output.pixel_format(), Some(PixelFormat::Rgba8));
        assert_holds(&target, &output, 3);
    }
}

#[test]
fn foreign_textures_odd_formats_and_one_device_are_refused() {
    let (source, target) = (warp(), warp());
    let mut bridge = DeviceBridge::new(Arc::clone(&source), Arc::clone(&target), 2).unwrap();
    let foreign = image(&target, 8, 8, 0);
    assert!(matches!(
        bridge.transfer(&foreign),
        Err(GpuError::WrongDevice(_))
    ));
    let nv12 = TexturePool::new(
        Arc::clone(&source),
        TexturePoolConfig::nv12_render_target(1, 1),
    )
    .unwrap()
    .acquire(8, 8)
    .unwrap();
    assert!(matches!(bridge.transfer(&nv12), Err(GpuError::Invalid(_))));
    assert!(matches!(
        DeviceBridge::new(Arc::clone(&source), Arc::clone(&source), 2),
        Err(GpuError::Invalid(_))
    ));
}

#[test]
fn a_full_target_pool_drops_the_frame_without_copying_it() {
    let (source, target) = (warp(), warp());
    // One texture kept, two alive at most.
    let mut bridge = DeviceBridge::new(Arc::clone(&source), Arc::clone(&target), 1).unwrap();
    let input = image(&source, 8, 8, 4);
    let held = [
        bridge.transfer(&input).unwrap(),
        bridge.transfer(&input).unwrap(),
    ];
    let before = (source.transfers(), target.transfers());
    assert!(matches!(
        bridge.transfer(&input),
        Err(GpuError::PoolExhausted { .. })
    ));
    assert_eq!(
        source.transfers().since(&before.0),
        TransferStats::default()
    );
    assert_eq!(
        target.transfers().since(&before.1),
        TransferStats::default()
    );
    drop(held);
    assert_holds(&target, &bridge.transfer(&input).unwrap(), 4);
}

#[test]
fn bridges_on_two_threads_keep_their_frames_apart() {
    let (source, target) = (warp(), warp());
    let workers: Vec<_> = (0..2_u32)
        .map(|worker| {
            let (source, target) = (Arc::clone(&source), Arc::clone(&target));
            std::thread::spawn(move || {
                let mut bridge =
                    DeviceBridge::new(Arc::clone(&source), Arc::clone(&target), 2).expect("bridge");
                for frame in 0..8 {
                    let seed = worker * 100 + frame;
                    let input = image(&source, 32 + worker * 8, 24, seed);
                    let output = bridge.transfer(&input).expect("transfer");
                    assert_holds(&target, &output, seed);
                }
            })
        })
        .collect();
    for worker in workers {
        worker.join().expect("worker");
    }
}
