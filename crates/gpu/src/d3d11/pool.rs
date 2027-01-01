//! Texture pools: the textures behind `VideoFrame::Gpu` frames, reused once
//! every clone of a frame is gone (ADR-0017).

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

use openrecord_media_core::{GpuTextureHandle, PixelFormat};
use windows::core::Interface;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11RenderTargetView, ID3D11ShaderResourceView, ID3D11Texture2D, D3D11_BIND_SHADER_RESOURCE,
    D3D11_TEXTURE2D_DESC,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_FORMAT_R8G8B8A8_UNORM,
};

use super::copy::check_owner;
use super::device::{D3d11Device, DeviceId};
use super::BACKEND;
use crate::GpuError;

/// What a [`TexturePool`] makes and how many it keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TexturePoolConfig {
    /// Format of every texture.
    pub format: DXGI_FORMAT,
    /// `D3D11_BIND_FLAG` bits of every texture.
    pub bind_flags: u32,
    /// `D3D11_RESOURCE_MISC_FLAG` bits of every texture.
    pub misc_flags: u32,
    /// Textures kept for reuse. Textures are created lazily, on demand, up
    /// to this many in steady state.
    pub capacity: usize,
    /// Textures of the current size that may exist at once, in use or free.
    /// Above [`capacity`](Self::capacity), returned textures are released
    /// instead of kept. When reached, [`TexturePool::acquire`] fails with
    /// [`GpuError::PoolExhausted`].
    pub max_textures: usize,
}

impl TexturePoolConfig {
    /// 8-bit BGRA textures a shader can sample, such as copies of captured
    /// frames: `capacity` kept, up to twice that alive.
    #[must_use]
    pub fn bgra8(capacity: usize) -> Self {
        Self {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            bind_flags: D3D11_BIND_SHADER_RESOURCE.0.cast_unsigned(),
            misc_flags: 0,
            capacity,
            max_textures: capacity.saturating_mul(2),
        }
    }

    /// NV12 textures the compositor renders and the encoder reads
    /// ([`nv12_bind_flags`](super::nv12_bind_flags)): `capacity` kept, at
    /// most `max_textures` alive.
    #[must_use]
    pub fn nv12_render_target(capacity: usize, max_textures: usize) -> Self {
        Self {
            format: DXGI_FORMAT_NV12,
            bind_flags: super::nv12_bind_flags(),
            misc_flags: 0,
            capacity,
            max_textures,
        }
    }
}

/// Counters of a [`TexturePool`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PoolStats {
    /// Increments whenever the texture size changes.
    pub generation: u64,
    /// Current texture size.
    pub size: (u32, u32),
    /// Textures of the current generation waiting for reuse.
    pub free: usize,
    /// Textures of the current generation held downstream.
    pub in_use: usize,
    /// Most textures of one generation in use at once.
    pub peak_in_use: usize,
    /// Textures created since the pool was made.
    pub created: u64,
    /// Requests refused because [`TexturePoolConfig::max_textures`] were
    /// in use.
    pub exhausted: u64,
}

/// A pool of same-size textures on one device.
///
/// [`acquire`](Self::acquire) hands out a [`PooledTexture`]; once it is
/// published in a frame, every clone of the frame shares it, and the
/// texture comes back to the pool only when the last clone drops. A
/// texture may outlive its pool, in which case it is released.
pub struct TexturePool {
    inner: Arc<PoolInner>,
}

/// The views filters read and write a texture through, made on first use and
/// kept with it: a texture reused is not given new ones at each frame.
#[derive(Default)]
pub(super) struct Views {
    pub(super) read: OnceLock<ID3D11ShaderResourceView>,
    pub(super) write: OnceLock<ID3D11RenderTargetView>,
}

struct PoolInner {
    device: Arc<D3d11Device>,
    config: TexturePoolConfig,
    state: Mutex<PoolState>,
}

impl Drop for PoolInner {
    fn drop(&mut self) {
        self.device.let_go();
    }
}

#[derive(Default)]
struct PoolState {
    width: u32,
    height: u32,
    generation: u64,
    free: Vec<(ID3D11Texture2D, Views)>,
    /// Textures of the current generation that exist: free or in use.
    live: usize,
    in_use: usize,
    peak_in_use: usize,
    created: u64,
    exhausted: u64,
}

impl fmt::Debug for TexturePool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TexturePool")
            .field("device", &self.inner.device.id())
            .field("config", &self.inner.config)
            .field("stats", &self.stats())
            .finish()
    }
}

impl TexturePool {
    /// An empty pool; textures are created on first use.
    pub fn new(device: Arc<D3d11Device>, config: TexturePoolConfig) -> Result<Self, GpuError> {
        if config.capacity == 0 || config.max_textures < config.capacity {
            return Err(GpuError::Invalid(format!(
                "pool capacity {} and maximum {} must satisfy 1 <= capacity <= maximum",
                config.capacity, config.max_textures
            )));
        }
        Ok(Self {
            inner: Arc::new(PoolInner {
                device,
                config,
                state: Mutex::new(PoolState::default()),
            }),
        })
    }

    /// The device the textures belong to.
    #[must_use]
    pub fn device(&self) -> &Arc<D3d11Device> {
        &self.inner.device
    }

    /// The pool's configuration.
    #[must_use]
    pub fn config(&self) -> TexturePoolConfig {
        self.inner.config
    }

    /// Let go of the free textures; those in use come back as before.
    pub fn drop_free(&self) {
        let mut state = self.inner.lock();
        state.live -= state.free.len();
        state.free.clear();
        drop(state);
        self.inner.device.let_go();
    }

    /// A texture of `width` × `height`: a free one when available, a new one
    /// below the cap, otherwise [`GpuError::PoolExhausted`].
    ///
    /// A new size starts a new generation: free textures of the old size are
    /// released at once, and those still in use are released, never reused,
    /// when their last clone drops.
    #[track_caller]
    pub fn acquire(&self, width: u32, height: u32) -> Result<PooledTexture, GpuError> {
        if width == 0 || height == 0 {
            return Err(GpuError::Invalid(format!(
                "texture size {width}x{height} is empty"
            )));
        }
        let generation = {
            let mut state = self.inner.lock();
            if (state.width, state.height) != (width, height) {
                state.generation += 1;
                state.width = width;
                state.height = height;
                state.free.clear();
                state.live = 0;
                state.in_use = 0;
                state.peak_in_use = 0;
            }
            if let Some(texture) = state.free.pop() {
                state.mark_in_use();
                return Ok(self.wrap(texture, state.generation, width, height));
            }
            if state.live >= self.inner.config.max_textures {
                state.exhausted += 1;
                return Err(GpuError::PoolExhausted {
                    in_use: state.in_use,
                    max: self.inner.config.max_textures,
                });
            }
            // Reserve the slot, then create outside the lock: creation can
            // take a while and returning textures must not wait for it.
            state.live += 1;
            state.mark_in_use();
            state.generation
        };

        let config = &self.inner.config;
        let created = self.inner.device.create_texture(
            width,
            height,
            config.format,
            config.bind_flags,
            config.misc_flags,
        );
        let mut state = self.inner.lock();
        match created {
            Ok(texture) => {
                state.created += 1;
                Ok(self.wrap((texture, Views::default()), generation, width, height))
            }
            Err(error) => {
                if state.generation == generation {
                    state.live -= 1;
                    state.in_use -= 1;
                }
                Err(error)
            }
        }
    }

    /// Current counters.
    #[must_use]
    pub fn stats(&self) -> PoolStats {
        let state = self.inner.lock();
        PoolStats {
            generation: state.generation,
            size: (state.width, state.height),
            free: state.free.len(),
            in_use: state.in_use,
            peak_in_use: state.peak_in_use,
            created: state.created,
            exhausted: state.exhausted,
        }
    }

    fn wrap(
        &self,
        (texture, views): (ID3D11Texture2D, Views),
        generation: u64,
        width: u32,
        height: u32,
    ) -> PooledTexture {
        PooledTexture {
            texture,
            views,
            device: self.inner.device.id(),
            width,
            height,
            format: self.inner.config.format,
            generation,
            pool: Arc::downgrade(&self.inner),
            lender: None,
        }
    }
}

impl PoolState {
    fn mark_in_use(&mut self) {
        self.in_use += 1;
        self.peak_in_use = self.peak_in_use.max(self.in_use);
    }
}

impl PoolInner {
    fn lock(&self) -> MutexGuard<'_, PoolState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Take back `texture` of `generation` from a dropped [`PooledTexture`].
    fn give_back(&self, texture: (ID3D11Texture2D, Views), generation: u64) {
        let mut state = self.lock();
        if state.generation != generation {
            // Its size is no longer handed out: release it.
            return;
        }
        state.in_use -= 1;
        if state.free.len() < self.config.capacity {
            state.free.push(texture);
        } else {
            state.live -= 1;
        }
    }
}

/// A texture of a [`TexturePool`] (or a standalone one), the resource behind
/// `"d3d11"` [`GpuTextureHandle`]s.
///
/// Read-only once published: every clone of the handle reads the same
/// texture, through the device's context guard. Dropping the last clone
/// returns it to its pool.
pub struct PooledTexture {
    texture: ID3D11Texture2D,
    views: Views,
    device: DeviceId,
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
    generation: u64,
    pool: Weak<PoolInner>,
    /// What gives a lent texture back to its owner when it drops.
    lender: Option<Box<dyn Send + Sync>>,
}

impl fmt::Debug for PooledTexture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PooledTexture")
            .field("texture", &self.texture.as_raw())
            .field("device", &self.device)
            .field("size", &(self.width, self.height))
            .field("format", &self.format.0)
            .field("generation", &self.generation)
            .finish_non_exhaustive()
    }
}

impl PooledTexture {
    /// Wrap a texture of `device` made outside any pool, such as a test
    /// pattern or a still image. It is released when the last clone of its
    /// handle drops. [`GpuError::WrongDevice`] when another device made it:
    /// the recorded device is what every later check trusts.
    pub fn standalone(device: &D3d11Device, texture: ID3D11Texture2D) -> Result<Self, GpuError> {
        check_owner(device, &texture)?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: `desc` is a valid out-parameter for the description.
        unsafe { texture.GetDesc(&raw mut desc) };
        Ok(Self {
            texture,
            views: Views::default(),
            device: device.id(),
            width: desc.Width,
            height: desc.Height,
            format: desc.Format,
            generation: 0,
            pool: Weak::new(),
            lender: None,
        })
    }

    /// Wrap a texture of `device` that someone else owns and will not
    /// write to while `lender` lives, such as a buffer of a capture. The
    /// last clone of its handle drops `lender`.
    pub fn lent(
        device: &D3d11Device,
        texture: ID3D11Texture2D,
        lender: Box<dyn Send + Sync>,
    ) -> Result<Self, GpuError> {
        let mut lent = Self::standalone(device, texture)?;
        super::inventory::note(
            &lent.texture,
            lent.device,
            "lent by its owner (a buffer of a capture)",
        );
        lent.lender = Some(lender);
        Ok(lent)
    }

    /// The texture. Read it only while holding the device's context guard,
    /// and never write to it once it is published.
    #[must_use]
    pub fn texture(&self) -> &ID3D11Texture2D {
        &self.texture
    }

    pub(super) fn views(&self) -> &Views {
        &self.views
    }

    /// The device the texture belongs to.
    #[must_use]
    pub fn device_id(&self) -> DeviceId {
        self.device
    }

    /// `(width, height)` in pixels.
    #[must_use]
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// DXGI format.
    #[must_use]
    pub fn format(&self) -> DXGI_FORMAT {
        self.format
    }

    /// The pixel format of the texture, when frames describe it: BGRA8 and
    /// RGBA8 UNORM, and NV12.
    #[must_use]
    pub fn pixel_format(&self) -> Option<PixelFormat> {
        pixel_format_of(self.format)
    }

    /// Publish the texture as a `"d3d11"` handle.
    #[must_use]
    pub fn into_handle(self) -> GpuTextureHandle {
        GpuTextureHandle::new(BACKEND, Arc::new(self))
    }

    /// The texture behind `handle`, when it is a `"d3d11"` texture of
    /// `device`; [`GpuError::WrongDevice`] otherwise.
    pub fn from_handle<'a>(
        handle: &'a GpuTextureHandle,
        device: &D3d11Device,
    ) -> Result<&'a Self, GpuError> {
        if handle.backend != BACKEND {
            return Err(GpuError::WrongDevice(format!(
                "a {} texture, expected {BACKEND}",
                handle.backend
            )));
        }
        let texture = handle.downcast_ref::<Self>().ok_or_else(|| {
            GpuError::WrongDevice(format!(
                "a {BACKEND} handle that does not hold an openrecord-gpu texture"
            ))
        })?;
        if texture.device != device.id() {
            return Err(GpuError::WrongDevice(format!(
                "a texture of {}, expected {}",
                texture.device,
                device.id()
            )));
        }
        Ok(texture)
    }
}

impl Drop for PooledTexture {
    fn drop(&mut self) {
        if let Some(pool) = self.pool.upgrade() {
            let views = std::mem::take(&mut self.views);
            pool.give_back((self.texture.clone(), views), self.generation);
        }
        drop(self.lender.take());
    }
}

/// The DXGI format of textures holding `format`: BGRA8 and RGBA8 as UNORM,
/// and NV12. `None` for formats this crate does not put in textures.
#[must_use]
pub fn dxgi_format(format: PixelFormat) -> Option<DXGI_FORMAT> {
    match format {
        PixelFormat::Bgra8 => Some(DXGI_FORMAT_B8G8R8A8_UNORM),
        PixelFormat::Rgba8 => Some(DXGI_FORMAT_R8G8B8A8_UNORM),
        PixelFormat::Nv12 => Some(DXGI_FORMAT_NV12),
        _ => None,
    }
}

fn pixel_format_of(format: DXGI_FORMAT) -> Option<PixelFormat> {
    [PixelFormat::Bgra8, PixelFormat::Rgba8, PixelFormat::Nv12]
        .into_iter()
        .find(|candidate| dxgi_format(*candidate) == Some(format))
}
