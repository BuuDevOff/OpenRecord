//! Transfer counters of the shared device (ADR-0128) on WARP: every GPU
//! copy, upload and readback that goes through `openrecord-gpu` is counted
//! once, with its bytes, on the device that ran it, and nothing else is.

#![cfg(windows)]

use std::sync::Arc;

use openrecord_gpu::d3d11::{
    copy_region, copy_region_from, copy_texture, read_texture, texture_bytes, write_texture,
    AdapterPreference, D3d11Device, PooledTexture, TexturePool, TexturePoolConfig, TextureReader,
};
use openrecord_gpu::{GpuError, TransferStats};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Texture2D, D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_FORMAT_P010, DXGI_FORMAT_R8_UNORM,
    DXGI_SAMPLE_DESC,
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

/// An NV12 texture whose luma and chroma are `luma` and `chroma`.
fn nv12(device: &D3d11Device, (width, height): (u32, u32), luma: u8) -> ID3D11Texture2D {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_NV12,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        ..D3D11_TEXTURE2D_DESC::default()
    };
    // Rows that differ, so that one out of its place shows.
    let data: Vec<u8> = (0..width * height * 3 / 2)
        .map(|at| luma ^ (at % 239).to_le_bytes()[0])
        .collect();
    let first = D3D11_SUBRESOURCE_DATA {
        pSysMem: data.as_ptr().cast(),
        SysMemPitch: width,
        SysMemSlicePitch: 0,
    };
    let mut texture = None;
    let guard = device.lock_context();
    // SAFETY: `first` holds every luma and chroma row of the texture that
    // `desc` describes, and outlives the call, which copies them.
    unsafe {
        guard
            .context()
            .GetDevice()
            .expect("device")
            .CreateTexture2D(
                &raw const desc,
                Some(&raw const first),
                Some(&raw mut texture),
            )
            .expect("NV12 texture");
    }
    texture.expect("made")
}

#[test]
fn a_reader_gives_what_a_single_read_does_and_keeps_its_memory() {
    let device = warp();
    let mut reader = TextureReader::new(Arc::clone(&device)).expect("reader");
    assert_eq!(reader.allocations(), 0);
    let mut compare = |texture: &ID3D11Texture2D| {
        let expected = read_texture(&device.lock_context(), texture).expect("one read");
        let before = device.transfers();
        let (data, stride) = reader.read(texture).expect("read");
        assert!(data[..] == expected.data[..] && stride == expected.stride);
        let delta = device.transfers().since(&before);
        assert_eq!((delta.readbacks, delta.gpu_copies), (1, 0));
        assert_eq!(delta.readback_bytes, expected.data.len() as u64);
        (data, reader.allocations())
    };
    let (first, _) = compare(&nv12(&device, (638, 362), 16));
    let kept = first.clone();
    for luma in 17..40 {
        let (data, made) = compare(&nv12(&device, (638, 362), luma));
        assert!(data != first);
        assert_eq!(made, 1, "one staging texture for them all");
    }
    assert!(kept == first, "a frame is never written again");
    assert_eq!(compare(&nv12(&device, (640, 360), 90)).1, 2, "another size");
    assert_eq!(
        compare(&patterned(&device, 640, 360)).1,
        3,
        "another format"
    );
}

#[test]
fn a_reader_refuses_what_a_single_read_refuses_and_goes_on() {
    let device = warp();
    let mut reader = TextureReader::new(Arc::clone(&device)).expect("reader");
    let p010 = device
        .create_texture(16, 16, DXGI_FORMAT_P010, 0, 0)
        .expect("P010 texture");
    assert!(matches!(reader.read(&p010), Err(GpuError::Invalid(_))));
    let foreign = bgra(&warp(), 16, 16);
    assert!(matches!(
        reader.read(&foreign),
        Err(GpuError::WrongDevice(_))
    ));
    assert_eq!(device.transfers(), TransferStats::default());
    let (data, stride) = reader.read(&patterned(&device, 16, 16)).expect("read");
    assert_eq!(data[stride as usize + 4..][..4], [1, 1, 7, 255]);
}

/// The device goes on for the other threads while a reader reads.
#[test]
fn a_reader_shares_the_device_with_other_threads() {
    let device = warp();
    let texture = patterned(&device, 1920, 1080);
    let expected = read_texture(&device.lock_context(), &texture).expect("one read");
    std::thread::scope(|scope| {
        for _ in 0..3 {
            scope.spawn(|| {
                let mut reader = TextureReader::new(Arc::clone(&device)).expect("reader");
                for _ in 0..20 {
                    let (data, _) = reader.read(&texture).expect("read");
                    assert!(data[..] == expected.data[..]);
                }
            });
        }
    });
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
