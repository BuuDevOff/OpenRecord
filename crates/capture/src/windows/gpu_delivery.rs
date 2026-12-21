//! Zero-copy delivery (ADR-0017): each WGC frame is copied once, on the GPU,
//! into a pooled texture of the shared device, and travels downstream as a
//! `VideoFrame::Gpu` without ever reaching CPU memory.

use std::sync::{Arc, Mutex, PoisonError};

use openrecord_application::ports::capture::CaptureRegion;
use openrecord_gpu::d3d11::{
    copy_region_from, texture_bytes, ContextGuard, D3d11Device, GpuTimer, PooledTexture,
    TexturePool, TexturePoolConfig,
};
use openrecord_gpu::GpuError;
use tracing::debug;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;

use super::session::WgcStats;

/// Timestamp-query sets in flight. Results arrive a frame or two after the
/// copy; with more frames pending, the copy goes untimed (and is counted).
const TIMER_DEPTH: usize = 8;

/// Pool textures per queued frame: the capture queue, plus the canvas's
/// pending frame, the frame being converted and the canvas's last frame
/// (ADR-0017).
pub(super) const TEXTURES_BEYOND_QUEUE: usize = 3;

/// The GPU objects a capture session uses on the zero-copy path.
pub(super) struct GpuDelivery {
    device: Arc<D3d11Device>,
    pool: TexturePool,
    timer: Mutex<GpuTimer>,
}

/// What [`GpuDelivery::copy`] produced.
pub(super) enum Copied {
    /// The frame's pixels, in a texture of the pool.
    Texture(PooledTexture),
    /// Every texture is still held downstream: the frame is dropped.
    PoolExhausted,
}

impl GpuDelivery {
    /// A delivery on `device` whose pool keeps `capacity` textures and may
    /// grow to twice that.
    pub(super) fn new(device: Arc<D3d11Device>, capacity: usize) -> Result<Self, GpuError> {
        let pool = TexturePool::new(Arc::clone(&device), TexturePoolConfig::bgra8(capacity))?;
        let timer = GpuTimer::new(&device, TIMER_DEPTH)?;
        Ok(Self {
            device,
            pool,
            timer: Mutex::new(timer),
        })
    }

    /// The shared device.
    pub(super) fn device(&self) -> &Arc<D3d11Device> {
        &self.device
    }

    /// The WinRT wrapper of the device, to (re)create the frame pool.
    pub(super) fn winrt(&self) -> Result<IDirect3DDevice, GpuError> {
        self.device.winrt_device()
    }

    /// Copy `region` of the WGC `surface` (the whole content, or the part a
    /// region capture keeps, ADR-0107) into a pooled texture of the
    /// region's size and submit the copy, so the surface can go back to
    /// WGC right after. GPU copy times that finished meanwhile are recorded
    /// in `stats`.
    pub(super) fn copy(
        &self,
        surface: &ID3D11Texture2D,
        region: CaptureRegion,
        stats: &WgcStats,
    ) -> Result<Copied, GpuError> {
        let texture = match self.pool.acquire(region.width, region.height) {
            Ok(texture) => texture,
            Err(GpuError::PoolExhausted { .. }) => return Ok(Copied::PoolExhausted),
            Err(error) => return Err(error),
        };
        let guard = self.device.lock_context();
        let mut timer = self.timer.lock().unwrap_or_else(PoisonError::into_inner);
        // The timer and the pool belong to this device, whose guard is held.
        let span = timer.begin(&guard)?;
        let copied = copy_rect(&guard, texture.texture(), surface, region);
        match (span, &copied) {
            (Some(span), Ok(())) => timer.end(&guard, span)?,
            (Some(span), Err(_)) => timer.abandon(&guard, span)?,
            (None, _) => stats.record_untimed_gpu_copy(),
        }
        copied?;
        stats.record_delivered_copy(texture_bytes(texture.format(), region.width, region.height));
        // Submit the copy before the surface is checked back in.
        guard.flush();
        // Timing is diagnostics: a failed query costs the measurement, not
        // the frame, unless it says the device is gone.
        match timer.poll(&guard) {
            Ok(intervals) => {
                for interval in intervals {
                    stats.record_gpu_copy(interval);
                }
            }
            Err(error) if error.is_device_lost() => return Err(error),
            // The failed query stays pending; once every query set is
            // pending, later copies are counted as untimed.
            Err(error) => debug!(%error, "GPU copy timing unavailable"),
        }
        Ok(Copied::Texture(texture))
    }
}

/// Copy `region` of `source` to the top-left of `destination` through
/// `openrecord_gpu`'s checked copy, which also counts it on the device
/// (ADR-0128): both textures of the guard's device, one format,
/// single-sampled, the region inside both.
fn copy_rect(
    guard: &ContextGuard<'_>,
    destination: &ID3D11Texture2D,
    source: &ID3D11Texture2D,
    region: CaptureRegion,
) -> Result<(), GpuError> {
    copy_region_from(
        guard,
        destination,
        source,
        (region.x, region.y),
        region.width,
        region.height,
    )
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use openrecord_gpu::d3d11::{read_texture, write_texture, AdapterPreference};
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

    use super::*;

    fn byte(value: u32) -> u8 {
        u8::try_from(value).unwrap()
    }

    /// A BGRA texture on `device` whose pixel (x, y) is [x, y, 0x3C, 0xFF].
    fn patterned(device: &D3d11Device, width: u32, height: u32) -> ID3D11Texture2D {
        let texture = device
            .create_texture(width, height, DXGI_FORMAT_B8G8R8A8_UNORM, 0, 0)
            .unwrap();
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                pixels.extend_from_slice(&[byte(x), byte(y), 0x3C, 0xFF]);
            }
        }
        write_texture(&device.lock_context(), &texture, &pixels, width * 4).unwrap();
        texture
    }

    #[test]
    fn a_region_of_the_surface_lands_in_a_pooled_texture_of_its_size_on_warp() {
        let device = D3d11Device::create(AdapterPreference::Warp).unwrap();
        let surface = patterned(&device, 96, 64);
        let delivery = GpuDelivery::new(Arc::clone(&device), 2).unwrap();
        let stats = WgcStats::default();

        let region = CaptureRegion::new(30, 12, 9, 6);
        let Copied::Texture(pooled) = delivery.copy(&surface, region, &stats).unwrap() else {
            panic!("the pool had a free texture");
        };
        assert_eq!(pooled.size(), (9, 6));
        let image = read_texture(&device.lock_context(), pooled.texture()).unwrap();
        for row in 0..6_u32 {
            assert_eq!(
                image.row(row)[..4],
                [30, byte(12 + row), 0x3C, 0xFF],
                "first pixel of row {row}"
            );
            assert_eq!(
                image.row(row)[8 * 4..9 * 4],
                [38, byte(12 + row), 0x3C, 0xFF],
                "last pixel of row {row}"
            );
        }

        // The top-left corner goes through the shared checked copy.
        let Copied::Texture(corner) = delivery
            .copy(&surface, CaptureRegion::new(0, 0, 4, 4), &stats)
            .unwrap()
        else {
            panic!("the pool had a free texture");
        };
        let image = read_texture(&device.lock_context(), corner.texture()).unwrap();
        assert_eq!(image.row(3)[12..16], [3, 3, 0x3C, 0xFF]);
    }

    #[test]
    fn delivered_frames_cost_one_gpu_copy_each_and_no_cpu_transfer_on_warp() {
        const FRAMES: u64 = 24;
        let device = D3d11Device::create(AdapterPreference::Warp).unwrap();
        let surface = patterned(&device, 96, 64);
        let delivery = GpuDelivery::new(Arc::clone(&device), 4).unwrap();
        let stats = WgcStats::default();
        // Setup uploaded the surface; only the frames are measured.
        let before = device.transfers();
        let mut delivered = 0_u64;
        for frame in 0..FRAMES {
            let region = if frame % 2 == 0 {
                CaptureRegion::whole(96, 64)
            } else {
                CaptureRegion::new(8, 4, 64, 48)
            };
            // Each frame is dropped downstream at once, as a consumer that
            // keeps up would, so the pool never runs out.
            if let Copied::Texture(texture) = delivery.copy(&surface, region, &stats).unwrap() {
                delivered += 1;
                drop(texture);
            }
        }
        assert_eq!(delivered, FRAMES);

        let frame_bytes = (96 * 64 * 4 + 64 * 48 * 4) * FRAMES / 2;
        let run = device.transfers().since(&before);
        assert_eq!(run.gpu_copies, FRAMES, "{run:?}");
        assert_eq!(run.gpu_copy_bytes, frame_bytes);
        assert_eq!((run.readbacks, run.uploads), (0, 0), "{run:?}");
        assert!(run.is_zero_copy());
        let per_frame = run.per_frame(delivered).unwrap();
        assert!((per_frame.gpu_copies - 1.0).abs() < f64::EPSILON);
        assert!(per_frame.cpu_transfers.abs() < f64::EPSILON);
        assert_eq!(per_frame.cpu_time, Duration::ZERO);

        // The session's own counters agree with the device's.
        let session = stats.transfers();
        assert_eq!(
            (session.gpu_copies, session.gpu_copy_bytes),
            (FRAMES, frame_bytes)
        );
        assert!(session.is_zero_copy());

        // Positive control: a readback on the same device is seen, so the
        // zero above is a measurement and not a counter that never moves.
        let Copied::Texture(last) = delivery
            .copy(&surface, CaptureRegion::whole(96, 64), &stats)
            .unwrap()
        else {
            panic!("the pool had a free texture");
        };
        let _image = read_texture(&device.lock_context(), last.texture()).unwrap();
        let control = device.transfers().since(&before);
        assert_eq!(control.readbacks, 1);
        assert!(!control.is_zero_copy());
    }

    #[test]
    fn a_dropped_frame_costs_no_copy() {
        let device = D3d11Device::create(AdapterPreference::Warp).unwrap();
        let surface = patterned(&device, 16, 16);
        // A pool of one texture, which may grow to two.
        let delivery = GpuDelivery::new(Arc::clone(&device), 1).unwrap();
        let stats = WgcStats::default();
        let before = device.transfers();
        let held: Vec<_> = (0..2)
            .map(
                |_| match delivery.copy(&surface, CaptureRegion::whole(16, 16), &stats) {
                    Ok(Copied::Texture(texture)) => texture,
                    _ => panic!("the pool had a free texture"),
                },
            )
            .collect();
        assert!(matches!(
            delivery.copy(&surface, CaptureRegion::whole(16, 16), &stats),
            Ok(Copied::PoolExhausted)
        ));
        assert_eq!(device.transfers().since(&before).gpu_copies, 2);
        assert_eq!(stats.transfers().gpu_copies, 2);
        drop(held);
    }

    #[test]
    fn a_region_past_the_surface_is_refused() {
        let device = D3d11Device::create(AdapterPreference::Warp).unwrap();
        let surface = patterned(&device, 16, 16);
        let delivery = GpuDelivery::new(Arc::clone(&device), 2).unwrap();
        let stats = WgcStats::default();
        assert!(matches!(
            delivery.copy(&surface, CaptureRegion::new(10, 10, 8, 4), &stats),
            Err(GpuError::Invalid(_))
        ));
        let other = D3d11Device::create(AdapterPreference::Warp).unwrap();
        let foreign = patterned(&other, 16, 16);
        assert!(matches!(
            delivery.copy(&foreign, CaptureRegion::new(1, 1, 4, 4), &stats),
            Err(GpuError::WrongDevice(_))
        ));
    }
}
