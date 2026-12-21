//! Transfer counters of the shared device (ADR-0128) on WARP: every GPU
//! copy, upload and readback that goes through `openrecord-gpu` is counted
//! once, with its bytes, on the device that ran it, and nothing else is.

#![cfg(windows)]

use std::sync::Arc;

use openrecord_gpu::d3d11::{
    copy_region, copy_region_from, copy_texture, read_texture, texture_bytes, write_texture,
    AdapterPreference, D3d11Device, PooledTexture, TexturePool, TexturePoolConfig,
};
use openrecord_gpu::{GpuError, TransferStats};
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_FORMAT_P010, DXGI_FORMAT_R8_UNORM,
};

fn warp() -> Arc<D3d11Device> {
    D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows")
}

fn bgra(device: &D3d11Device, width: u32, height: u32) -> ID3D11Texture2D {
    device
        .create_texture(width, height, DXGI_FORMAT_B8G8R8A8_UNORM, 0, 0)
        .expect("BGRA texture")
}

/// `bgra` filled with pixel (x, y) = [x, y, 7, 255].
fn patterned(device: &D3d11Device, width: u32, height: u32) -> ID3D11Texture2D {
    let texture = bgra(device, width, height);
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            pixels.extend_from_slice(&[x.to_le_bytes()[0], y.to_le_bytes()[0], 7, 255]);
        }
    }
    write_texture(&device.lock_context(), &texture, &pixels, width * 4).expect("upload");
    texture
}

#[test]
fn a_new_device_has_moved_nothing() {
    assert_eq!(warp().transfers(), TransferStats::default());
}

#[test]
fn copies_count_once_each_with_the_bytes_of_their_region() {
    let device = warp();
    let source = patterned(&device, 64, 32);
    let destination = bgra(&device, 64, 32);
    let before = device.transfers();
    {
        let guard = device.lock_context();
        copy_texture(&guard, &destination, &source).expect("whole copy");
        copy_region(&guard, &destination, &source, 10, 4).expect("corner copy");
        copy_region_from(&guard, &destination, &source, (50, 20), 14, 12).expect("offset copy");
    }
    let delta = device.transfers().since(&before);
    assert_eq!(delta.gpu_copies, 3);
    assert_eq!(delta.gpu_copy_bytes, (64 * 32 + 10 * 4 + 14 * 12) * 4);
    assert!(delta.is_zero_copy(), "{delta:?}");
}

#[test]
fn an_offset_copy_moves_the_pixels_of_its_region() {
    let device = warp();
    let source = patterned(&device, 64, 32);
    let destination = bgra(&device, 8, 8);
    let guard = device.lock_context();
    copy_region_from(&guard, &destination, &source, (40, 10), 8, 8).expect("offset copy");
    let image = read_texture(&guard, &destination).expect("readback");
    assert_eq!(image.row(0)[..4], [40, 10, 7, 255]);
    assert_eq!(image.row(7)[7 * 4..], [47, 17, 7, 255]);
}

#[test]
fn refused_copies_are_not_counted() {
    let device = warp();
    let source = patterned(&device, 16, 16);
    let destination = bgra(&device, 8, 8);
    let other = warp();
    let foreign = bgra(&other, 16, 16);
    let before = device.transfers();
    {
        let guard = device.lock_context();
        // Past the right edge of the source, and wrapping around u32.
        assert!(matches!(
            copy_region_from(&guard, &destination, &source, (12, 0), 8, 8),
            Err(GpuError::Invalid(_))
        ));
        assert!(matches!(
            copy_region_from(&guard, &destination, &source, (u32::MAX, 0), 2, 2),
            Err(GpuError::Invalid(_))
        ));
        // Larger than the destination.
        assert!(matches!(
            copy_region(&guard, &destination, &source, 16, 16),
            Err(GpuError::Invalid(_))
        ));
        // A texture of another device.
        assert!(matches!(
            copy_region(&guard, &destination, &foreign, 4, 4),
            Err(GpuError::WrongDevice(_))
        ));
    }
    assert_eq!(device.transfers().since(&before), TransferStats::default());
    assert_eq!(other.transfers().gpu_copies, 0);
}

#[test]
fn readbacks_and_uploads_count_their_bytes_and_time() {
    let device = warp();
    let texture = bgra(&device, 32, 16);
    let before = device.transfers();
    let guard = device.lock_context();
    write_texture(&guard, &texture, &vec![9; 32 * 16 * 4], 32 * 4).expect("upload");
    let image = read_texture(&guard, &texture).expect("readback");
    drop(guard);
    let delta = device.transfers().since(&before);
    assert_eq!((delta.uploads, delta.upload_bytes), (1, 32 * 16 * 4));
    assert_eq!(delta.readbacks, 1);
    // Row padding is read back too.
    assert_eq!(delta.readback_bytes, image.data.len() as u64);
    assert!(delta.readback_bytes >= 32 * 16 * 4);
    assert!(delta.readback_time > std::time::Duration::ZERO);
    assert_eq!(
        delta.gpu_copies, 0,
        "a readback's staging copy is part of it"
    );
    assert!(!delta.is_zero_copy());
}

#[test]
fn transfers_are_counted_on_the_device_that_ran_them() {
    let first = warp();
    let second = warp();
    let source = patterned(&first, 8, 8);
    let before = (first.transfers(), second.transfers());
    let pool = TexturePool::new(Arc::clone(&first), TexturePoolConfig::bgra8(2)).unwrap();
    let pooled: PooledTexture = pool.acquire(8, 8).unwrap();
    copy_texture(&first.lock_context(), pooled.texture(), &source).unwrap();
    assert_eq!(first.transfers().since(&before.0).gpu_copies, 1);
    assert_eq!(
        second.transfers().since(&before.1),
        TransferStats::default()
    );
}

#[test]
fn texture_bytes_follow_each_format_layout() {
    assert_eq!(
        texture_bytes(DXGI_FORMAT_B8G8R8A8_UNORM, 1920, 1080),
        1920 * 1080 * 4
    );
    assert_eq!(texture_bytes(DXGI_FORMAT_R8_UNORM, 3, 5), 15);
    // NV12: a luma byte per pixel plus a CbCr pair per 2x2 block.
    assert_eq!(
        texture_bytes(DXGI_FORMAT_NV12, 1920, 1080),
        1920 * 1080 * 3 / 2
    );
    assert_eq!(texture_bytes(DXGI_FORMAT_NV12, 3, 3), 9 + 2 * 2 * 2);
    assert_eq!(texture_bytes(DXGI_FORMAT_P010, 1920, 1080), 1920 * 1080 * 3);
}
