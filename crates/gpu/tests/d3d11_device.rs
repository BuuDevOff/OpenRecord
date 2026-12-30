//! The shared Direct3D 11 device, its context guard and texture pools on
//! real adapters (ADR-0017).
//!
//! Every test runs on WARP, which every Windows installation has, and on
//! the default hardware adapter when one can be created; each test prints
//! which adapters ran. Run with `--nocapture` to see them:
//!
//! ```text
//! cargo test -p openrecord-gpu --test d3d11_device -- --nocapture
//! ```

#![cfg(windows)]

use std::sync::Arc;
use std::time::Duration;

use openrecord_gpu::d3d11::{
    copy_region, copy_texture, enumerate_adapters, read_texture, write_texture, AdapterPreference,
    D3d11Device, GpuTimer, PooledTexture, TexturePool, TexturePoolConfig, BACKEND,
};
use openrecord_gpu::GpuError;
use openrecord_media_core::{ColorSpace, GpuTextureHandle, PixelFormat, Timestamp, VideoFrame};
use windows::core::Interface;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

/// WARP always; the default hardware adapter when it can be created.
fn devices() -> Vec<Arc<D3d11Device>> {
    let mut devices =
        vec![D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows")];
    match D3d11Device::create(AdapterPreference::Default) {
        Ok(device) => devices.push(device),
        Err(error) => println!("no hardware device ({error}): hardware variant skipped"),
    }
    for device in &devices {
        let adapter = device.adapter();
        println!(
            "running on {}: {} (vendor {:#06x}, software {}), feature level {:?}",
            device.id(),
            adapter.description,
            adapter.vendor_id,
            adapter.software,
            device.feature_level()
        );
    }
    devices
}

/// A BGRA picture where every pixel depends on its position and `seed`.
fn pattern(width: u32, height: u32, seed: u32) -> Vec<u8> {
    let mut data = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            let value = x.wrapping_mul(7) ^ y.wrapping_mul(13) ^ seed.wrapping_mul(2_654_435_761);
            data.extend_from_slice(&[
                value.to_le_bytes()[0],
                value.to_le_bytes()[1],
                value.to_le_bytes()[2],
                255,
            ]);
        }
    }
    data
}

/// A default-usage BGRA texture holding `pattern(width, height, seed)`.
fn upload(device: &D3d11Device, width: u32, height: u32, seed: u32) -> PooledTexture {
    let texture = device
        .create_texture(width, height, DXGI_FORMAT_B8G8R8A8_UNORM, 0, 0)
        .expect("source texture");
    let guard = device.lock_context();
    write_texture(&guard, &texture, &pattern(width, height, seed), width * 4).expect("upload");
    drop(guard);
    PooledTexture::standalone(device, texture).expect("a texture of this device")
}

fn assert_holds_pattern(device: &D3d11Device, texture: &PooledTexture, seed: u32) {
    let (width, height) = texture.size();
    let image = read_texture(&device.lock_context(), texture.texture()).expect("readback");
    assert_eq!((image.width, image.height), (width, height));
    let expected = pattern(width, height, seed);
    for y in 0..height {
        let row = &expected[(y * width * 4) as usize..((y + 1) * width * 4) as usize];
        assert_eq!(image.row(y), row, "row {y} differs (seed {seed})");
    }
}

fn frame(handle: GpuTextureHandle, width: u32, height: u32) -> VideoFrame {
    VideoFrame::Gpu {
        format: PixelFormat::Bgra8,
        width,
        height,
        handle,
        color_space: ColorSpace::SRGB,
        pts: Timestamp::new(0, 60),
    }
}

#[test]
fn devices_are_protected_distinct_and_describe_their_adapter() {
    for adapter in enumerate_adapters().expect("enumerate adapters") {
        println!(
            "adapter: {} (vendor {:#06x}, device {:#06x}, {} MiB dedicated, software {})",
            adapter.description,
            adapter.vendor_id,
            adapter.device_id,
            adapter.dedicated_video_memory / (1024 * 1024),
            adapter.software
        );
    }
    let devices = devices();
    for device in &devices {
        assert!(device.is_multithread_protected());
        assert!(device.feature_level() >= (11, 0));
        assert_ne!(device.adapter().description, "");
        assert_eq!(device.removed_reason(), Ok(()));
        device.winrt_device().expect("WinRT wrapper for WGC");
    }
    let other = D3d11Device::create(AdapterPreference::Warp).unwrap();
    assert_ne!(other.id(), devices[0].id());
    assert!(other.adapter().software);
}

#[test]
fn an_unknown_vendor_is_reported_with_the_adapters_found() {
    let error = D3d11Device::create(AdapterPreference::Vendor(0xFFFF)).unwrap_err();
    let GpuError::NoAdapter(message) = &error else {
        panic!("expected NoAdapter, got {error:?}");
    };
    println!("{error}");
    assert!(message.contains("0xffff"));
}

#[test]
fn a_texture_returns_to_the_pool_only_after_its_last_clone_drops() {
    for device in devices() {
        let pool = TexturePool::new(Arc::clone(&device), TexturePoolConfig::bgra8(4)).unwrap();
        let first = pool.acquire(64, 32).unwrap();
        let first_raw = first.texture().as_raw();
        let published = frame(first.into_handle(), 64, 32);
        let repeat = published.with_pts(Timestamp::new(1, 60));
        drop(published);

        // The repeat still holds the texture: it must not be handed out,
        // even after other textures went back to the pool.
        let mut others = Vec::new();
        for round in 0..3 {
            let texture = pool.acquire(64, 32).unwrap();
            assert_ne!(texture.texture().as_raw(), first_raw);
            others.push(texture);
            if round == 1 {
                drop(others.remove(0));
            }
        }
        assert_eq!(pool.stats().in_use, 3);
        drop(others);
        assert_eq!((pool.stats().in_use, pool.stats().free), (1, 2));

        drop(repeat);
        let stats = pool.stats();
        assert_eq!((stats.in_use, stats.free, stats.created), (0, 3, 3));
        // The free list now holds the first texture: reuse reaches it
        // without creating any.
        let again: Vec<_> = (0..3).map(|_| pool.acquire(64, 32).unwrap()).collect();
        assert!(again.iter().any(|t| t.texture().as_raw() == first_raw));
        assert_eq!(pool.stats().created, 3);
    }
}

#[test]
fn the_free_textures_go_when_asked_and_those_in_use_come_back() {
    for device in devices() {
        let pool = TexturePool::new(Arc::clone(&device), TexturePoolConfig::bgra8(2)).unwrap();
        let (held, free) = (pool.acquire(8, 8).unwrap(), pool.acquire(8, 8).unwrap());
        drop(free);
        pool.drop_free();
        assert_eq!((pool.stats().in_use, pool.stats().free), (1, 0));
        drop(held);
        assert_eq!((pool.stats().in_use, pool.stats().free), (0, 1));
        let both = [pool.acquire(8, 8).unwrap(), pool.acquire(8, 8).unwrap()];
        assert_eq!(pool.stats().created, 3);
        drop(both);
        assert_eq!(pool.stats().free, 2);
    }
}

/// What a lent texture came with is dropped with the last clone.
#[test]
fn a_lent_texture_is_given_back_after_its_last_clone_drops() {
    let lender = Arc::new(());
    let device = D3d11Device::create(AdapterPreference::Warp).unwrap();
    let pool = TexturePool::new(Arc::clone(&device), TexturePoolConfig::bgra8(1)).unwrap();
    let owned = pool.acquire(8, 4).unwrap();
    let lent = PooledTexture::lent(
        &device,
        owned.texture().clone(),
        Box::new(Arc::clone(&lender)),
    )
    .unwrap();
    assert_eq!(lent.size(), (8, 4));
    let published = frame(lent.into_handle(), 8, 4);
    let repeat = published.with_pts(Timestamp::new(1, 60));
    drop(published);
    assert_eq!(Arc::strong_count(&lender), 2);
    drop(repeat);
    assert_eq!(Arc::strong_count(&lender), 1);
}

#[test]
fn the_pool_is_capped_and_keeps_only_its_capacity() {
    for device in devices() {
        let config = TexturePoolConfig {
            capacity: 2,
            max_textures: 3,
            ..TexturePoolConfig::bgra8(2)
        };
        let pool = TexturePool::new(Arc::clone(&device), config).unwrap();
        let held: Vec<_> = (0..3).map(|_| pool.acquire(16, 16).unwrap()).collect();
        assert_eq!(
            pool.acquire(16, 16).unwrap_err(),
            GpuError::PoolExhausted { in_use: 3, max: 3 }
        );
        assert_eq!(pool.stats().exhausted, 1);
        assert_eq!(pool.stats().peak_in_use, 3);
        drop(held);
        // Two are kept, the third is released.
        assert_eq!(pool.stats().free, 2);
        let _a = pool.acquire(16, 16).unwrap();
        let _b = pool.acquire(16, 16).unwrap();
        let _c = pool.acquire(16, 16).unwrap();
        assert_eq!(pool.stats().created, 4);

        assert!(matches!(
            TexturePool::new(
                Arc::clone(&device),
                TexturePoolConfig {
                    max_textures: 1,
                    ..config
                }
            ),
            Err(GpuError::Invalid(_))
        ));
        assert!(matches!(pool.acquire(0, 16), Err(GpuError::Invalid(_))));
    }
}

#[test]
fn a_new_size_starts_a_generation_and_old_textures_are_never_reused() {
    for device in devices() {
        let pool = TexturePool::new(Arc::clone(&device), TexturePoolConfig::bgra8(3)).unwrap();
        let large = pool.acquire(64, 64).unwrap();
        let spare = pool.acquire(64, 64).unwrap();
        drop(spare);
        assert_eq!(pool.stats().free, 1);

        let small = pool.acquire(32, 32).unwrap();
        let stats = pool.stats();
        assert_eq!(stats.generation, 2);
        assert_eq!(stats.size, (32, 32));
        // The free 64x64 texture was released, the held one is not counted.
        assert_eq!((stats.free, stats.in_use), (0, 1));

        drop(large);
        assert_eq!((pool.stats().free, pool.stats().in_use), (0, 1));
        drop(small);
        assert_eq!((pool.stats().free, pool.stats().in_use), (1, 0));

        // Back to 64x64: a third generation, built from new textures.
        let created = pool.stats().created;
        let again = pool.acquire(64, 64).unwrap();
        assert_eq!(again.size(), (64, 64));
        assert_eq!(pool.stats().generation, 3);
        assert_eq!(pool.stats().created, created + 1);
    }
}

#[test]
fn a_texture_may_outlive_its_pool() {
    let device = D3d11Device::create(AdapterPreference::Warp).unwrap();
    let pool = TexturePool::new(Arc::clone(&device), TexturePoolConfig::bgra8(1)).unwrap();
    let texture = pool.acquire(8, 8).unwrap();
    let held = frame(texture.into_handle(), 8, 8);
    drop(pool);
    let VideoFrame::Gpu { handle, .. } = &held else {
        unreachable!()
    };
    let texture = PooledTexture::from_handle(handle, &device).unwrap();
    assert_eq!(texture.size(), (8, 8));
    drop(held);
}

#[test]
fn readback_round_trips_a_pattern_through_a_pooled_copy() {
    for device in devices() {
        let source = upload(&device, 97, 61, 5);
        assert_holds_pattern(&device, &source, 5);

        let pool = TexturePool::new(Arc::clone(&device), TexturePoolConfig::bgra8(1)).unwrap();
        let copy = pool.acquire(97, 61).unwrap();
        copy_texture(&device.lock_context(), copy.texture(), source.texture()).unwrap();
        assert_holds_pattern(&device, &copy, 5);

        // A region copy, as capture does with the frame's content size.
        let larger = upload(&device, 128, 80, 9);
        let target = upload(&device, 97, 61, 0);
        copy_region(
            &device.lock_context(),
            target.texture(),
            larger.texture(),
            97,
            61,
        )
        .unwrap();
        let image = read_texture(&device.lock_context(), target.texture()).unwrap();
        let expected = pattern(128, 80, 9);
        for y in 0..61 {
            let start = (y * 128 * 4) as usize;
            assert_eq!(image.row(y), &expected[start..start + 97 * 4], "row {y}");
        }
        assert!(matches!(
            copy_region(
                &device.lock_context(),
                target.texture(),
                larger.texture(),
                98,
                61
            ),
            Err(GpuError::Invalid(_))
        ));
    }
}

#[test]
fn textures_of_another_device_or_backend_are_refused() {
    let a = D3d11Device::create(AdapterPreference::Warp).unwrap();
    let b = D3d11Device::create(AdapterPreference::Warp).unwrap();
    let texture = upload(&a, 4, 4, 1);
    let foreign = upload(&b, 4, 4, 1);
    let handle = texture.into_handle();
    assert_eq!(handle.backend, BACKEND);
    assert!(PooledTexture::from_handle(&handle, &a).is_ok());
    assert!(matches!(
        PooledTexture::from_handle(&handle, &b),
        Err(GpuError::WrongDevice(_))
    ));
    let vulkan = GpuTextureHandle::new("vulkan", Arc::new(1_u32));
    assert!(matches!(
        PooledTexture::from_handle(&vulkan, &a),
        Err(GpuError::WrongDevice(_))
    ));
    let impostor = GpuTextureHandle::new(BACKEND, Arc::new(1_u32));
    assert!(matches!(
        PooledTexture::from_handle(&impostor, &a),
        Err(GpuError::WrongDevice(_))
    ));

    // Commands refuse textures of another device instead of running them.
    let target = upload(&a, 4, 4, 2);
    let guard = a.lock_context();
    assert!(matches!(
        copy_texture(&guard, target.texture(), foreign.texture()),
        Err(GpuError::WrongDevice(_))
    ));
    assert!(matches!(
        read_texture(&guard, foreign.texture()),
        Err(GpuError::WrongDevice(_))
    ));
}

/// Four threads upload, copy and read back their own textures through the
/// one immediate context, interleaving freely between guards. Any lost or
/// reordered command shows up as a wrong pixel.
#[test]
fn four_threads_share_the_immediate_context_without_corrupting_pixels() {
    const THREADS: u32 = 4;
    const ROUNDS: u32 = 60;
    const SIZE: (u32, u32) = (64, 48);
    for device in devices() {
        std::thread::scope(|scope| {
            for thread in 0..THREADS {
                let device = Arc::clone(&device);
                scope.spawn(move || {
                    let pool =
                        TexturePool::new(Arc::clone(&device), TexturePoolConfig::bgra8(2)).unwrap();
                    let source = device
                        .create_texture(SIZE.0, SIZE.1, DXGI_FORMAT_B8G8R8A8_UNORM, 0, 0)
                        .unwrap();
                    for round in 0..ROUNDS {
                        let seed = thread * 1_000 + round;
                        let copy = pool.acquire(SIZE.0, SIZE.1).unwrap();
                        {
                            let guard = device.lock_context();
                            let data = pattern(SIZE.0, SIZE.1, seed);
                            write_texture(&guard, &source, &data, SIZE.0 * 4).unwrap();
                            copy_texture(&guard, copy.texture(), &source).unwrap();
                        }
                        std::thread::yield_now();
                        assert_holds_pattern(&device, &copy, seed);
                    }
                });
            }
        });
        assert_eq!(device.removed_reason(), Ok(()));
    }
}

#[test]
fn the_gpu_timer_measures_submitted_work() {
    for device in devices() {
        let mut timer = GpuTimer::new(&device, 2).unwrap();
        let source = upload(&device, 1024, 1024, 3);
        let target = upload(&device, 1024, 1024, 4);
        let mut measured = None;
        for _ in 0..5 {
            let guard = device.lock_context();
            let span = timer.begin(&guard).unwrap().expect("a free slot");
            for _ in 0..4 {
                copy_texture(&guard, target.texture(), source.texture()).unwrap();
            }
            timer.end(&guard, span).unwrap();
            let results = timer.wait_all(&guard).unwrap();
            assert_eq!(results.len(), 1);
            if let Some(duration) = results[0] {
                measured = Some(duration);
                break;
            }
            println!("interval was disjoint, retrying");
        }
        let duration = measured.expect("a timed interval in 5 tries");
        println!(
            "{}: 4 copies of 1024x1024 BGRA took {duration:?} of GPU time",
            device.adapter().description
        );
        assert!(duration > Duration::ZERO && duration < Duration::from_secs(5));

        // Every slot busy: begin refuses instead of waiting.
        let guard = device.lock_context();
        let first = timer.begin(&guard).unwrap().unwrap();
        let second = timer.begin(&guard).unwrap().unwrap();
        assert!(timer.begin(&guard).unwrap().is_none());
        assert_eq!(timer.skipped(), 1);
        timer.end(&guard, first).unwrap();
        timer.end(&guard, second).unwrap();
        assert_eq!(timer.wait_all(&guard).unwrap().len(), 2);
    }
}

#[test]
fn a_standalone_texture_must_belong_to_its_device() {
    let device = D3d11Device::create(AdapterPreference::Warp).unwrap();
    let other = D3d11Device::create(AdapterPreference::Warp).unwrap();
    let texture = other
        .create_texture(8, 8, DXGI_FORMAT_B8G8R8A8_UNORM, 0, 0)
        .unwrap();
    let error = PooledTexture::standalone(&device, texture.clone()).unwrap_err();
    assert!(matches!(error, GpuError::WrongDevice(_)), "{error:?}");
    let wrapped = PooledTexture::standalone(&other, texture).unwrap();
    assert_eq!(wrapped.device_id(), other.id());
}

#[test]
fn a_gpu_timer_refuses_other_devices_and_other_spans() {
    let device = D3d11Device::create(AdapterPreference::Warp).unwrap();
    let other = D3d11Device::create(AdapterPreference::Warp).unwrap();
    let mut timer = GpuTimer::new(&device, 1).unwrap();
    let mut second = GpuTimer::new(&device, 1).unwrap();

    let foreign = other.lock_context();
    for error in [
        timer.begin(&foreign).unwrap_err(),
        timer.poll(&foreign).unwrap_err(),
        timer.wait_all(&foreign).unwrap_err(),
    ] {
        assert!(matches!(error, GpuError::WrongDevice(_)), "{error:?}");
    }
    drop(foreign);

    let guard = device.lock_context();
    let span = timer.begin(&guard).unwrap().unwrap();
    let error = second.end(&guard, span).unwrap_err();
    assert!(matches!(error, GpuError::Invalid(_)), "{error:?}");
    // That span is lost with its slot; a span abandoned on its own timer
    // frees the slot without a result.
    let span = second.begin(&guard).unwrap().unwrap();
    second.abandon(&guard, span).unwrap();
    assert_eq!(second.wait_all(&guard).unwrap(), Vec::new());
    let span = second
        .begin(&guard)
        .unwrap()
        .expect("the slot is free again");
    second.end(&guard, span).unwrap();
    assert_eq!(second.wait_all(&guard).unwrap().len(), 1);
}
