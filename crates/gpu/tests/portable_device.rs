//! The Vulkan or Metal device, on the adapters the computer has: lavapipe
//! on Linux, a graphics card. Without any, the tests say so and check
//! nothing, unless `OPENRECORD_GPU_REQUIRED` is set.

#![cfg(not(windows))]

use std::sync::Arc;

use openrecord_gpu::portable::{
    enumerate_adapters, AdapterInfo, AdapterPreference, FitPlacement, OutputFormat, SceneEngine,
    UploadSlot, WgpuDevice,
};
use openrecord_gpu::GpuError;
use openrecord_media_core::PixelFormat;

/// The adapters, each openable by its identifier.
fn adapters() -> Vec<AdapterInfo> {
    let adapters = enumerate_adapters();
    if adapters.is_empty() {
        assert!(
            std::env::var_os("OPENRECORD_GPU_REQUIRED").is_none(),
            "no Vulkan or Metal adapter"
        );
        println!("SKIPPED: no Vulkan or Metal adapter");
    }
    adapters
}

#[test]
fn every_adapter_listed_opens_by_its_identifier() {
    let adapters = adapters();
    assert_eq!(adapters, enumerate_adapters(), "the same at every listing");
    for (index, adapter) in adapters.iter().enumerate() {
        println!("{adapter:?}");
        assert!(adapter.id >= 0 && !adapter.description.is_empty());
        assert!(adapters[..index].iter().all(|other| other.id != adapter.id));
        let device = WgpuDevice::create(AdapterPreference::Adapter(adapter.id)).expect("a device");
        assert_eq!(device.adapter(), adapter);
        device.removed_reason().expect("the device works");
    }
    let wanted = |software| adapters.iter().find(|adapter| adapter.software == software);
    for (preference, wanted) in [
        (AdapterPreference::Software, wanted(true)),
        (AdapterPreference::Default, wanted(false)),
    ] {
        match (WgpuDevice::create(preference), wanted) {
            (Ok(device), Some(adapter)) => assert_eq!(device.adapter(), adapter),
            (Err(GpuError::NoAdapter(_)), None) => {}
            (other, wanted) => panic!("{preference:?}: {other:?}, listed {wanted:?}"),
        }
    }
}

#[test]
fn an_adapter_that_is_gone_is_refused() {
    let error = WgpuDevice::create(AdapterPreference::Adapter(-1)).expect_err("no such adapter");
    assert!(matches!(error, GpuError::NoAdapter(_)), "{error}");
}

#[test]
fn the_shared_device_is_one_until_it_is_dropped_or_lost() {
    for adapter in adapters() {
        let preference = AdapterPreference::Adapter(adapter.id);
        assert!(WgpuDevice::shared_now(preference).is_none());
        let first = WgpuDevice::shared(preference).expect("a device");
        let again = WgpuDevice::shared(preference).expect("a device");
        assert!(Arc::ptr_eq(&first, &again));
        assert!(WgpuDevice::shared_now(preference).is_some());

        first.destroy();
        let error = first.removed_reason().expect_err("lost");
        assert!(error.is_device_lost(), "{error}");
        assert!(WgpuDevice::shared_now(preference).is_none());
        let next = WgpuDevice::shared(preference).expect("a device");
        assert_ne!(next.id(), first.id());
        drop((first, again, next));
        assert!(WgpuDevice::shared_now(preference).is_none());
    }
}

/// A `side` x `side` BGRA picture of one color.
fn plain(side: u32, color: [u8; 4]) -> Vec<u8> {
    color.repeat((side * side) as usize)
}

#[test]
fn engines_of_several_threads_share_a_device_and_get_their_own_frames() {
    for adapter in adapters() {
        let device = WgpuDevice::create(AdapterPreference::Adapter(adapter.id)).expect("a device");
        std::thread::scope(|scope| {
            for thread in 0..4_u8 {
                let device = Arc::clone(&device);
                scope.spawn(move || {
                    let mut engine = SceneEngine::new(Arc::clone(&device), OutputFormat::Bgra)
                        .expect("an engine");
                    let mut slot = UploadSlot::new();
                    for frame in 0..30_u8 {
                        let color = [thread * 50, frame * 8, 7, 255];
                        let source = slot
                            .upload(&device, (16, 16), PixelFormat::Bgra8, &plain(16, color), 64)
                            .expect("uploaded");
                        let placement = FitPlacement {
                            x: 0,
                            y: 0,
                            width: 64,
                            height: 64,
                        };
                        let rows = engine
                            .fit((64, 64), source, placement, <[u8]>::to_vec)
                            .expect("drawn");
                        assert!(rows == plain(64, color), "thread {thread}, frame {frame}");
                    }
                });
            }
        });
        let transfers = device.transfers();
        assert_eq!((transfers.uploads, transfers.readbacks), (120, 120));
    }
}

#[test]
fn a_texture_of_another_device_and_short_pictures_are_refused() {
    for adapter in adapters() {
        let preference = AdapterPreference::Adapter(adapter.id);
        let mine = WgpuDevice::create(preference).expect("a device");
        let other = WgpuDevice::create(preference).expect("a device");
        let mut engine = SceneEngine::new(mine.clone(), OutputFormat::Bgra).expect("an engine");
        let mut slot = UploadSlot::new();
        let picture = plain(4, [1, 2, 3, 255]);
        let source = slot
            .upload(&other, (4, 4), PixelFormat::Bgra8, &picture, 16)
            .expect("uploaded");
        let placement = FitPlacement {
            x: 0,
            y: 0,
            width: 4,
            height: 4,
        };
        assert!(matches!(
            engine.fit((4, 4), source, placement, |_| ()),
            Err(GpuError::WrongDevice(_))
        ));
        for (size, format, stride) in [
            ((4, 5), PixelFormat::Bgra8, 16),
            ((4, 4), PixelFormat::Bgra8, 12),
            ((0, 4), PixelFormat::Bgra8, 16),
            ((4, 4), PixelFormat::Nv12, 16),
        ] {
            assert!(slot.upload(&mine, size, format, &picture, stride).is_err());
        }
        // The slot moves to the device it is asked for.
        let source = slot
            .upload(&mine, (4, 4), PixelFormat::Bgra8, &picture, 16)
            .expect("uploaded");
        let rows = engine
            .fit((4, 4), source, placement, <[u8]>::to_vec)
            .expect("drawn");
        assert_eq!(rows, picture);
    }
}
