//! Textures handed from one Direct3D 11 device to another (ADR-0128).
//!
//! A pipeline shares one device (ADR-0017), and that stays the fast path.
//! When two stages hold different devices, such as a capture device and a
//! compositor device, a [`DeviceBridge`] moves each frame across:
//!
//! - **Shared texture**, when both devices run on the same adapter and a
//!   shared texture opens on both: the source device copies the frame into
//!   a keyed-mutex shared texture, and the target device copies it out into
//!   a texture of its own pool. Two GPU copies, nothing on the CPU.
//! - **CPU copy**, the bounded fallback, otherwise: one readback on the
//!   source device and one upload on the target device, each counted with
//!   its bytes and time.
//!
//! Both sides go through their device's context guard, one after the
//! other, never both at once. The keyed mutex orders the GPU work of the
//! two devices: key 0 lets the source write, key 1 lets the target read.
//! Every wait on it is bounded, and each side flushes its copy before it
//! releases the key.
//!
//! The key wait runs while the waiting side holds its own context guard,
//! since the keyed mutex orders that context's commands. This is an
//! exception to ADR-0017's rule against holding a guard across a wait on
//! another stage: the wait is bounded by the sync timeout, and in a single
//! bridge the key is always free by the time it is asked for, because the
//! same call released it just before.

use std::sync::Arc;

use windows::core::Interface;
use windows::Win32::Foundation::{HANDLE, WAIT_ABANDONED, WAIT_TIMEOUT};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Texture2D, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
    D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
use windows::Win32::Graphics::Dxgi::{IDXGIKeyedMutex, IDXGIResource};

use super::context::ContextGuard;
use super::copy::copy_region;
use super::device::D3d11Device;
use super::pool::{PooledTexture, TexturePool, TexturePoolConfig};
use super::readback::{read_texture, write_texture};
use crate::GpuError;

/// Key the source device acquires to write the shared texture.
const KEY_SOURCE: u64 = 0;
/// Key the target device acquires to read it.
const KEY_TARGET: u64 = 1;

/// How long one side waits for the other's key by default. A frame needs
/// one copy on the other device first; a wait this long means that device
/// is stuck or gone.
pub const DEFAULT_SYNC_TIMEOUT_MS: u32 = 500;

/// How a [`DeviceBridge`] moves frames.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BridgeMode {
    /// Through a keyed-mutex shared texture: two GPU copies per frame.
    SharedTexture,
    /// Through CPU memory: one readback and one upload per frame. `reason`
    /// says why the shared texture was not used.
    CpuCopy {
        /// Why the bridge fell back.
        reason: String,
    },
}

/// Moves BGRA8 or RGBA8 textures of a source device into textures of a
/// target device. See the module documentation.
pub struct DeviceBridge {
    source: Arc<D3d11Device>,
    target: Arc<D3d11Device>,
    mode: BridgeMode,
    pool: TexturePool,
    capacity: usize,
    slot: Option<SharedSlot>,
    timeout_ms: u32,
}

impl std::fmt::Debug for DeviceBridge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceBridge")
            .field("source", &self.source.id())
            .field("target", &self.target.id())
            .field("mode", &self.mode)
            .finish_non_exhaustive()
    }
}

/// One shared texture, as each device sees it.
struct SharedSlot {
    size: (u32, u32),
    format: DXGI_FORMAT,
    on_source: ID3D11Texture2D,
    on_target: ID3D11Texture2D,
    source_mutex: IDXGIKeyedMutex,
    target_mutex: IDXGIKeyedMutex,
}

impl DeviceBridge {
    /// A bridge from `source` to `target` whose target pool keeps
    /// `capacity` textures (up to twice that alive). It uses a shared
    /// texture when both devices run on the same adapter and a probe
    /// texture opens on both, and the CPU copy otherwise.
    pub fn new(
        source: Arc<D3d11Device>,
        target: Arc<D3d11Device>,
        capacity: usize,
    ) -> Result<Self, GpuError> {
        let mode = match shared_texture_refusal(&source, &target) {
            None => BridgeMode::SharedTexture,
            Some(reason) => BridgeMode::CpuCopy { reason },
        };
        Self::with_mode(source, target, capacity, mode)
    }

    /// A bridge that always copies through CPU memory, as when sharing is
    /// not possible. For tests and diagnostics.
    pub fn cpu_copy(
        source: Arc<D3d11Device>,
        target: Arc<D3d11Device>,
        capacity: usize,
    ) -> Result<Self, GpuError> {
        let reason = "CPU copy requested".to_owned();
        Self::with_mode(source, target, capacity, BridgeMode::CpuCopy { reason })
    }

    fn with_mode(
        source: Arc<D3d11Device>,
        target: Arc<D3d11Device>,
        capacity: usize,
        mode: BridgeMode,
    ) -> Result<Self, GpuError> {
        if source.id() == target.id() {
            return Err(GpuError::Invalid(format!(
                "{} needs no bridge to itself: share the texture",
                source.id()
            )));
        }
        let pool = TexturePool::new(Arc::clone(&target), TexturePoolConfig::bgra8(capacity))?;
        match &mode {
            BridgeMode::SharedTexture => tracing::info!(
                source = %source.id(),
                target = %target.id(),
                "device bridge through a shared texture"
            ),
            BridgeMode::CpuCopy { reason } => tracing::info!(
                source = %source.id(),
                target = %target.id(),
                %reason,
                "device bridge through CPU memory"
            ),
        }
        Ok(Self {
            source,
            target,
            mode,
            pool,
            capacity,
            slot: None,
            timeout_ms: DEFAULT_SYNC_TIMEOUT_MS,
        })
    }

    /// Wait at most `timeout_ms` for the other device's key, instead of
    /// [`DEFAULT_SYNC_TIMEOUT_MS`].
    #[must_use]
    pub fn with_sync_timeout(mut self, timeout_ms: u32) -> Self {
        self.timeout_ms = timeout_ms;
        self
    }

    /// How frames cross.
    #[must_use]
    pub fn mode(&self) -> &BridgeMode {
        &self.mode
    }

    /// The device frames come from.
    #[must_use]
    pub fn source(&self) -> &Arc<D3d11Device> {
        &self.source
    }

    /// The device frames go to.
    #[must_use]
    pub fn target(&self) -> &Arc<D3d11Device> {
        &self.target
    }

    /// A texture of the target device's pool holding the pixels of
    /// `texture`, a BGRA8 or RGBA8 texture of the source device.
    ///
    /// Errors: [`GpuError::WrongDevice`] for a texture of another device,
    /// [`GpuError::Invalid`] for another format,
    /// [`GpuError::PoolExhausted`] when every target texture is still held,
    /// and an [`GpuError::Api`] error for `AcquireSync` when the other
    /// device did not give the key back in time.
    pub fn transfer(&mut self, texture: &PooledTexture) -> Result<PooledTexture, GpuError> {
        if texture.device_id() != self.source.id() {
            return Err(GpuError::WrongDevice(format!(
                "a texture of {} given to a bridge from {}",
                texture.device_id(),
                self.source.id()
            )));
        }
        let format = texture.format();
        let Some(pixel_format) = texture.pixel_format().filter(|format| {
            matches!(
                format,
                openrecord_media_core::PixelFormat::Bgra8
                    | openrecord_media_core::PixelFormat::Rgba8
            )
        }) else {
            return Err(GpuError::Invalid(format!(
                "a device bridge moves BGRA8 or RGBA8 textures, not format {}",
                format.0
            )));
        };
        if self.pool.config().format != format {
            let config = TexturePoolConfig {
                format,
                ..TexturePoolConfig::bgra8(self.capacity)
            };
            tracing::debug!(?pixel_format, "device bridge pool format changed");
            self.pool = TexturePool::new(Arc::clone(&self.target), config)?;
        }
        let (width, height) = texture.size();
        let output = self.pool.acquire(width, height)?;
        match self.mode {
            BridgeMode::SharedTexture => self.through_shared_texture(texture, &output)?,
            BridgeMode::CpuCopy { .. } => self.through_cpu(texture, &output)?,
        }
        Ok(output)
    }

    fn through_cpu(&self, texture: &PooledTexture, output: &PooledTexture) -> Result<(), GpuError> {
        let image = read_texture(&self.source.lock_context(), texture.texture())?;
        let guard = self.target.lock_context();
        write_texture(&guard, output.texture(), &image.data, image.stride)?;
        guard.flush();
        Ok(())
    }

    fn through_shared_texture(
        &mut self,
        texture: &PooledTexture,
        output: &PooledTexture,
    ) -> Result<(), GpuError> {
        let size = texture.size();
        let format = texture.format();
        if self
            .slot
            .as_ref()
            .is_none_or(|slot| slot.size != size || slot.format != format)
        {
            self.slot = None;
            self.slot = Some(SharedSlot::new(&self.source, &self.target, size, format)?);
        }
        let Some(slot) = self.slot.as_ref() else {
            return Err(GpuError::Invalid("the shared texture is missing".into()));
        };
        let result = slot.pass(
            &self.source,
            &self.target,
            texture.texture(),
            output.texture(),
            self.timeout_ms,
        );
        if result.is_err() {
            // The keys may be out of step now: start over with a new
            // shared texture next time.
            self.slot = None;
        }
        result
    }
}

impl SharedSlot {
    /// A keyed-mutex shared texture made on `source` and opened on
    /// `target`.
    fn new(
        source: &D3d11Device,
        target: &D3d11Device,
        size: (u32, u32),
        format: DXGI_FORMAT,
    ) -> Result<Self, GpuError> {
        let on_source = source.create_texture(
            size.0,
            size.1,
            format,
            (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0).cast_unsigned(),
            D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX.0.cast_unsigned(),
        )?;
        let resource: IDXGIResource = on_source
            .cast()
            .map_err(|e| source.error("QueryInterface(IDXGIResource)", &e))?;
        // SAFETY: `resource` is the DXGI view of a live texture made with a
        // shared misc flag; GetSharedHandle only returns its handle. The
        // handle is not an NT handle and is never closed.
        let handle: HANDLE = unsafe { resource.GetSharedHandle() }
            .map_err(|e| source.error("IDXGIResource::GetSharedHandle", &e))?;
        let mut opened: Option<ID3D11Texture2D> = None;
        // SAFETY: `handle` names a shared texture that `on_source` keeps
        // alive for the whole call; the out-parameter points to a local.
        // The device is free-threaded.
        unsafe { target.device().OpenSharedResource(handle, &raw mut opened) }
            .map_err(|e| target.error("ID3D11Device::OpenSharedResource", &e))?;
        let on_target = opened
            .ok_or_else(|| GpuError::Invalid("OpenSharedResource returned no texture".into()))?;
        let source_mutex: IDXGIKeyedMutex = on_source
            .cast()
            .map_err(|e| source.error("QueryInterface(IDXGIKeyedMutex)", &e))?;
        let target_mutex: IDXGIKeyedMutex = on_target
            .cast()
            .map_err(|e| target.error("QueryInterface(IDXGIKeyedMutex)", &e))?;
        Ok(Self {
            size,
            format,
            on_source,
            on_target,
            source_mutex,
            target_mutex,
        })
    }

    /// Copy `texture` (source device) into the shared texture, then the
    /// shared texture into `output` (target device). One guard at a time.
    fn pass(
        &self,
        source: &D3d11Device,
        target: &D3d11Device,
        texture: &ID3D11Texture2D,
        output: &ID3D11Texture2D,
        timeout_ms: u32,
    ) -> Result<(), GpuError> {
        let (width, height) = self.size;
        {
            let guard = source.lock_context();
            acquire(&guard, &self.source_mutex, KEY_SOURCE, timeout_ms)?;
            let copied = copy_region(&guard, &self.on_source, texture, width, height);
            // Hand the key to the target only when the copy was queued.
            let next = if copied.is_ok() {
                KEY_TARGET
            } else {
                KEY_SOURCE
            };
            // Submit the copy before the other device may take the key,
            // whether or not the release flushes by itself.
            guard.flush();
            release(&guard, &self.source_mutex, next)?;
            copied?;
        }
        let guard = target.lock_context();
        acquire(&guard, &self.target_mutex, KEY_TARGET, timeout_ms)?;
        let copied = copy_region(&guard, output, &self.on_target, width, height);
        guard.flush();
        release(&guard, &self.target_mutex, KEY_SOURCE)?;
        copied?;
        Ok(())
    }
}

/// Wait at most `timeout_ms` for `key`. The wait and the GPU work it
/// orders belong to the guard's device.
///
/// `AcquireSync` reports a timeout and an abandoned mutex as success codes
/// (`WAIT_TIMEOUT`, `WAIT_ABANDONED`), which the `windows` crate's wrapper
/// turns into `Ok`; the raw result is therefore checked here.
fn acquire(
    guard: &ContextGuard<'_>,
    mutex: &IDXGIKeyedMutex,
    key: u64,
    timeout_ms: u32,
) -> Result<(), GpuError> {
    // SAFETY: `mutex` is the keyed mutex of a live shared texture of the
    // guard's device, called through its own vtable with its own pointer.
    // The guard gives this thread the device's context, which the wait
    // synchronizes.
    let result = unsafe {
        (Interface::vtable(mutex).AcquireSync)(Interface::as_raw(mutex), key, timeout_ms)
    };
    let device = guard.device();
    if result.is_err() {
        return Err(device.error(
            "IDXGIKeyedMutex::AcquireSync",
            &windows::core::Error::from_hresult(result),
        ));
    }
    let code = result.0.cast_unsigned();
    if code == WAIT_TIMEOUT.0 || code == WAIT_ABANDONED.0 {
        let what = if code == WAIT_TIMEOUT.0 {
            format!("key {key} not released within {timeout_ms} ms")
        } else {
            format!("key {key} abandoned by its holder")
        };
        return Err(GpuError::Api {
            call: "IDXGIKeyedMutex::AcquireSync",
            hresult: result.0,
            message: what,
        });
    }
    Ok(())
}

/// Give the shared texture to whoever waits for `key`.
fn release(guard: &ContextGuard<'_>, mutex: &IDXGIKeyedMutex, key: u64) -> Result<(), GpuError> {
    // SAFETY: `mutex` belongs to a live shared texture of the guard's
    // device, whose key this thread acquired.
    unsafe { mutex.ReleaseSync(key) }
        .map_err(|e| guard.device().error("IDXGIKeyedMutex::ReleaseSync", &e))
}

/// Why `source` and `target` cannot share textures, or `None` when a probe
/// texture opens on both.
fn shared_texture_refusal(source: &D3d11Device, target: &D3d11Device) -> Option<String> {
    if let Some(reason) = adapter_mismatch(source.adapter().luid, target.adapter().luid) {
        return Some(reason);
    }
    let format = windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
    match SharedSlot::new(source, target, (2, 2), format) {
        Ok(_) => None,
        Err(error) => Some(format!(
            "a shared texture does not open on both devices: {error}"
        )),
    }
}

/// Why two adapters cannot share a texture, when their LUIDs differ: a
/// shared texture lives in one adapter's memory.
fn adapter_mismatch(source_luid: i64, target_luid: i64) -> Option<String> {
    (source_luid != target_luid).then(|| {
        format!("the devices run on different adapters ({source_luid:#x} and {target_luid:#x})")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::d3d11::AdapterPreference;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

    #[test]
    fn devices_on_different_adapters_do_not_share() {
        assert_eq!(adapter_mismatch(7, 7), None);
        let reason = adapter_mismatch(7, 9).unwrap();
        assert!(reason.contains("different adapters"), "{reason}");
    }

    #[test]
    fn a_key_nobody_released_times_out_instead_of_passing() {
        let source = D3d11Device::create(AdapterPreference::Warp).unwrap();
        let target = D3d11Device::create(AdapterPreference::Warp).unwrap();
        let slot = SharedSlot::new(&source, &target, (4, 4), DXGI_FORMAT_B8G8R8A8_UNORM).unwrap();
        // The key starts at KEY_SOURCE: the target's key is not available.
        let error = acquire(&target.lock_context(), &slot.target_mutex, KEY_TARGET, 0)
            .expect_err("the target's key was never released");
        assert!(
            matches!(error, GpuError::Api { hresult, .. } if hresult.cast_unsigned() == WAIT_TIMEOUT.0),
            "{error:?}"
        );
        // The source's key is free, and once released to the target the
        // target gets it.
        let guard = source.lock_context();
        acquire(&guard, &slot.source_mutex, KEY_SOURCE, 0).unwrap();
        release(&guard, &slot.source_mutex, KEY_TARGET).unwrap();
        drop(guard);
        let guard = target.lock_context();
        acquire(&guard, &slot.target_mutex, KEY_TARGET, 0).unwrap();
        release(&guard, &slot.target_mutex, KEY_SOURCE).unwrap();
    }
}
