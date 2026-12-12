//! Zero-copy delivery (ADR-0017): each WGC frame is copied once, on the GPU,
//! into a pooled texture of the shared device, and travels downstream as a
//! `VideoFrame::Gpu` without ever reaching CPU memory.

use std::sync::{Arc, Mutex, PoisonError};

use openrecord_gpu::d3d11::{
    copy_region, D3d11Device, GpuTimer, PooledTexture, TexturePool, TexturePoolConfig,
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

    /// Copy the top-left `width` × `height` of the WGC `surface` into a
    /// pooled texture and submit the copy, so the surface can go back to
    /// WGC right after. GPU copy times that finished meanwhile are recorded
    /// in `stats`.
    pub(super) fn copy(
        &self,
        surface: &ID3D11Texture2D,
        width: u32,
        height: u32,
        stats: &WgcStats,
    ) -> Result<Copied, GpuError> {
        let texture = match self.pool.acquire(width, height) {
            Ok(texture) => texture,
            Err(GpuError::PoolExhausted { .. }) => return Ok(Copied::PoolExhausted),
            Err(error) => return Err(error),
        };
        let guard = self.device.lock_context();
        let mut timer = self.timer.lock().unwrap_or_else(PoisonError::into_inner);
        // The timer and the pool belong to this device, whose guard is held.
        let span = timer.begin(&guard)?;
        let copied = copy_region(&guard, texture.texture(), surface, width, height);
        match (span, &copied) {
            (Some(span), Ok(())) => timer.end(&guard, span)?,
            (Some(span), Err(_)) => timer.abandon(&guard, span)?,
            (None, _) => stats.record_untimed_gpu_copy(),
        }
        copied?;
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
