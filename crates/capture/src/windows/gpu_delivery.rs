//! Zero-copy delivery (ADR-0017): each WGC frame is copied once, on the GPU,
//! into a pooled texture of the shared device, and travels downstream as a
//! `VideoFrame::Gpu` without ever reaching CPU memory. A whole display is
//! not even copied: the frames themselves are lent (ADR-0439).

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use openrecord_application::ports::capture::CaptureRegion;
use openrecord_gpu::d3d11::{
    copy_region_from, filter_output_bind_flags, texture_bytes, ContextGuard, D3d11Device, GpuTimer,
    PooledTexture, ScrgbEngine, TexturePool, TexturePoolConfig,
};
use openrecord_gpu::GpuError;
use tracing::debug;
use windows::Graphics::Capture::Direct3D11CaptureFrame;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;

use super::session::WgcStats;

/// Timestamp-query sets in flight. Results arrive a frame or two after the
/// copy; with more frames pending, the copy goes untimed (and is counted).
const TIMER_DEPTH: usize = 8;

/// Pool textures per queued frame: the capture queue, plus the canvas's
/// pending frame, the frame being converted and the canvas's last frame
/// (ADR-0017). A scene's input empties the queue, and holds as many: the
/// two frames waiting for a tick and the one drawn (ADR-0359).
pub(super) const TEXTURES_BEYOND_QUEUE: usize = 3;

/// Frames of WGC lent at once, one fewer than the buffers of a session
/// that lends ([`LENDING_BUFFERS`]): the picture drawn and the two waiting
/// for a tick (ADR-0359). WGC so always has a buffer for the next one.
const MOST_LENT: usize = 3;

/// How many frames are lent in a row before the textures of the copies are
/// given back: about a second.
const COPIES_KEPT_FOR: u32 = 60;

/// The WGC buffers of a session that lends its frames.
pub(super) const LENDING_BUFFERS: i32 = 4;

/// One WGC frame drawn from downstream, given back to WGC when the last
/// clone of the frame drops.
struct Lent {
    frame: Direct3D11CaptureFrame,
    out: Arc<AtomicUsize>,
}

impl Drop for Lent {
    fn drop(&mut self) {
        // An error means that WGC is gone, and its buffers with it.
        let _ = self.frame.Close();
        self.out.fetch_sub(1, Ordering::AcqRel);
    }
}

/// The GPU objects a capture session uses on the zero-copy path.
pub(super) struct GpuDelivery {
    device: Arc<D3d11Device>,
    pool: TexturePool,
    /// Times the copies, for a session opened with its statistics only.
    timer: Option<Mutex<GpuTimer>>,
    /// Set for an HDR desktop, whose surfaces hold scRGB half floats: the
    /// pass that draws them in 8-bit SDR instead of copying them, and the
    /// display's SDR white in cd/m² (ADR-0303).
    hdr: Option<(ScrgbEngine, f32)>,
    /// How many WGC frames are lent, for a session that lends them.
    lent: Option<Arc<AtomicUsize>>,
    /// Frames lent since the last copy.
    lent_in_a_row: AtomicU32,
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
    /// grow to twice that. `sdr_white_nits` is set for an HDR desktop.
    /// Its copies are not timed; see [`timed`](Self::timed).
    pub(super) fn new(
        device: Arc<D3d11Device>,
        capacity: usize,
        sdr_white_nits: Option<f32>,
    ) -> Result<Self, GpuError> {
        let mut config = TexturePoolConfig::bgra8(capacity);
        if sdr_white_nits.is_some() {
            config.bind_flags = filter_output_bind_flags();
        }
        let pool = TexturePool::new(Arc::clone(&device), config)?;
        let hdr = sdr_white_nits
            .map(|nits| ScrgbEngine::new(Arc::clone(&device)).map(|engine| (engine, nits)))
            .transpose()?;
        Ok(Self {
            device,
            pool,
            timer: None,
            hdr,
            lent: None,
            lent_in_a_row: AtomicU32::new(0),
        })
    }

    /// The same delivery, lending the frames of WGC while it can instead of
    /// copying them. The session must have [`LENDING_BUFFERS`].
    pub(super) fn lending(mut self) -> Self {
        self.lent = Some(Arc::default());
        self
    }

    /// The WGC buffers the session needs, `usual` for one that copies.
    pub(super) fn buffers(&self, usual: i32) -> i32 {
        if self.lent.is_some() {
            LENDING_BUFFERS
        } else {
            usual
        }
    }

    /// `frame`, whose `surface` holds its content alone, as it is. `None`
    /// when the session copies its frames, or when as many as may be are
    /// lent: this one is then to be copied.
    pub(super) fn lend(
        &self,
        frame: &Direct3D11CaptureFrame,
        surface: &ID3D11Texture2D,
    ) -> Result<Option<PooledTexture>, GpuError> {
        let Some(out) = &self.lent else {
            return Ok(None);
        };
        // Only WGC's callback adds to the count, one frame at a time.
        if out.load(Ordering::Acquire) >= MOST_LENT {
            self.lent_in_a_row.store(0, Ordering::Relaxed);
            return Ok(None);
        }
        let before = self.lent_in_a_row.load(Ordering::Relaxed);
        self.lent_in_a_row
            .store(before.saturating_add(1), Ordering::Relaxed);
        if before == COPIES_KEPT_FOR {
            self.pool.drop_free();
        }
        out.fetch_add(1, Ordering::AcqRel);
        let lent = Lent {
            frame: frame.clone(),
            out: Arc::clone(out),
        };
        PooledTexture::lent(&self.device, surface.clone(), Box::new(lent)).map(Some)
    }

    /// The same delivery, each copy timed with timestamp queries: a cost
    /// on every frame, for measurements.
    pub(super) fn timed(mut self) -> Result<Self, GpuError> {
        self.timer = Some(Mutex::new(GpuTimer::new(&self.device, TIMER_DEPTH)?));
        Ok(self)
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
    /// WGC right after. The GPU copy times of a [`timed`](Self::timed)
    /// delivery that finished meanwhile are recorded in `stats`.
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
        let mut timer = self
            .timer
            .as_ref()
            .map(|timer| timer.lock().unwrap_or_else(PoisonError::into_inner));
        // The timer and the pool belong to this device, whose guard is held.
        let span = match &mut timer {
            Some(timer) => timer.begin(&guard)?,
            None => None,
        };
        let copied = match &self.hdr {
            None => copy_rect(&guard, texture.texture(), surface, region),
            Some((engine, sdr_white_nits)) => {
                let origin = (region.x, region.y);
                engine.draw(&guard, surface, origin, &texture, *sdr_white_nits)
            }
        };
        if let Some(timer) = &mut timer {
            match (span, &copied) {
                (Some(span), Ok(())) => timer.end(&guard, span)?,
                (Some(span), Err(_)) => timer.abandon(&guard, span)?,
                (None, _) => stats.record_untimed_gpu_copy(),
            }
        }
        copied?;
        stats.record_delivered_copy(texture_bytes(texture.format(), region.width, region.height));
        // Submit the copy before the surface is checked back in.
        guard.flush();
        let Some(mut timer) = timer else {
            // The copy itself never says that the device is gone.
            self.device.removed_reason()?;
            return Ok(Copied::Texture(texture));
        };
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
    use openrecord_media_core::hdr::ScrgbToBgra;
    use windows::Win32::Graphics::Direct3D11::D3D11_BIND_SHADER_RESOURCE;
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT,
    };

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
        let delivery = GpuDelivery::new(Arc::clone(&device), 2, None).unwrap();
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
        let delivery = GpuDelivery::new(Arc::clone(&device), 4, None).unwrap();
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
    fn copies_are_timed_only_when_asked_and_are_the_same_on_warp() {
        let device = D3d11Device::create(AdapterPreference::Warp).unwrap();
        let surface = patterned(&device, 96, 64);
        let region = CaptureRegion::new(8, 4, 64, 48);
        // The pixels delivered, and the copies timed or said not to be.
        let run = |delivery: GpuDelivery, stats: &WgcStats| {
            let mut pixels = Vec::new();
            for _ in 0..12 {
                let Copied::Texture(texture) = delivery.copy(&surface, region, stats).unwrap()
                else {
                    panic!("the pool had a free texture");
                };
                // Reading waits for the copy, so its time is there next.
                pixels = read_texture(&device.lock_context(), texture.texture())
                    .unwrap()
                    .data;
            }
            let timed = stats.gpu_copy_times().map_or(0, |times| times.count);
            (pixels, timed + stats.gpu_copies_untimed())
        };
        let delivery = || GpuDelivery::new(Arc::clone(&device), 2, None).unwrap();
        let (plain, timed) = (WgcStats::default(), WgcStats::timed());
        let (pixels, counted) = run(delivery(), &plain);
        assert_eq!(counted, 0, "nothing is timed");
        let (same, counted) = run(delivery().timed().unwrap(), &timed);
        assert!(counted > 0, "copies are timed");
        assert_eq!(pixels, same);
        assert_eq!(plain.transfers(), timed.transfers());
    }

    #[test]
    fn a_dropped_frame_costs_no_copy() {
        let device = D3d11Device::create(AdapterPreference::Warp).unwrap();
        let surface = patterned(&device, 16, 16);
        // A pool of one texture, which may grow to two.
        let delivery = GpuDelivery::new(Arc::clone(&device), 1, None).unwrap();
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
        let delivery = GpuDelivery::new(Arc::clone(&device), 2, None).unwrap();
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

    /// Half-float bits of a `value` from 0 up that a half holds exactly.
    fn half(value: f32) -> u16 {
        let bits = value.to_bits();
        if bits == 0 {
            return 0;
        }
        let exponent = u16::try_from((bits >> 23) - 112).unwrap();
        exponent << 10 | u16::try_from(bits >> 13 & 0x3FF).unwrap()
    }

    #[test]
    fn an_hdr_desktop_comes_out_in_sdr_as_the_cpu_reads_it_on_warp() {
        const NITS: f32 = 200.0;
        let device = D3d11Device::create(AdapterPreference::Warp).unwrap();
        let (width, height) = (64_u32, 48_u32);
        // Light from black to four times SDR white, more or less of it in
        // each channel.
        let mut pixels = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let light = f32::from(byte(x)) * 0.15625;
                for part in [1.0, f32::from(byte(y % 8)) * 0.125, 0.25] {
                    pixels.extend_from_slice(&half(light * part).to_le_bytes());
                }
                pixels.extend_from_slice(&half(1.0).to_le_bytes());
            }
        }
        let surface = device
            .create_texture(
                width,
                height,
                DXGI_FORMAT_R16G16B16A16_FLOAT,
                D3D11_BIND_SHADER_RESOURCE.0.cast_unsigned(),
                0,
            )
            .unwrap();
        {
            let guard = device.lock_context();
            // SAFETY: a default texture of the guard's device; `pixels`
            // holds its rows, `width * 8` bytes each.
            unsafe {
                guard.context().UpdateSubresource(
                    &surface,
                    0,
                    None,
                    pixels.as_ptr().cast(),
                    width * 8,
                    0,
                );
            }
        }

        let delivery = GpuDelivery::new(Arc::clone(&device), 2, Some(NITS)).unwrap();
        let region = CaptureRegion::new(3, 5, 60, 40);
        let Copied::Texture(pooled) = delivery
            .copy(&surface, region, &WgcStats::default())
            .unwrap()
        else {
            panic!("the pool had a free texture");
        };
        assert_eq!(pooled.size(), (60, 40));
        assert_eq!(pooled.format(), DXGI_FORMAT_B8G8R8A8_UNORM);
        let gpu = read_texture(&device.lock_context(), pooled.texture()).unwrap();
        let cpu = ScrgbToBgra::new(NITS)
            .convert(&pixels, width as usize * 8, width as usize, height as usize)
            .unwrap();
        let mut brightest = 0;
        for y in 0..region.height {
            let from = (((y + region.y) * width + region.x) * 4) as usize;
            let want = &cpu[from..from + region.width as usize * 4];
            for (index, (got, want)) in gpu.row(y).iter().zip(want).enumerate() {
                assert!(
                    got.abs_diff(*want) <= 1,
                    "row {y}, byte {index}: {got}, {want}"
                );
                brightest = brightest.max(*got);
            }
        }
        assert_eq!(brightest, 255);
    }

    #[test]
    fn an_hdr_pass_refuses_an_sdr_surface() {
        let device = D3d11Device::create(AdapterPreference::Warp).unwrap();
        let surface = patterned(&device, 16, 16);
        let delivery = GpuDelivery::new(Arc::clone(&device), 1, Some(80.0)).unwrap();
        assert!(matches!(
            delivery.copy(&surface, CaptureRegion::whole(16, 16), &WgcStats::default()),
            Err(GpuError::Invalid(_))
        ));
    }
}
