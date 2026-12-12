//! Direct3D 11 device and GPU-to-CPU readback.

use std::sync::Arc;

use windows::core::Interface;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_CPU_ACCESS_READ,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::CreateDirect3D11DeviceFromDXGIDevice;

/// A hardware Direct3D 11 device and its WinRT wrapper.
pub(super) struct D3dDevice {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    pub winrt: IDirect3DDevice,
}

/// Create a hardware device with BGRA support, as WGC requires.
pub(super) fn create_device() -> windows::core::Result<D3dDevice> {
    let mut device = None;
    let mut context = None;
    // SAFETY: every out-parameter points to a local Option that lives for
    // the duration of the call.
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&raw mut device),
            None,
            Some(&raw mut context),
        )?;
    }
    let device: ID3D11Device = device.ok_or_else(windows::core::Error::empty)?;
    let context: ID3D11DeviceContext = context.ok_or_else(windows::core::Error::empty)?;
    let dxgi: IDXGIDevice = device.cast()?;
    // SAFETY: `dxgi` is a valid DXGI device obtained from `device`.
    let inspectable = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? };
    let winrt: IDirect3DDevice = inspectable.cast()?;
    Ok(D3dDevice {
        device,
        context,
        winrt,
    })
}

/// A CPU copy of one captured texture.
pub(super) struct CpuImage {
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub data: Arc<[u8]>,
}

/// The GPU objects a capture session touches from its frame callback:
/// the WinRT device (to recreate the frame pool on resize) and the
/// Direct3D 11 device and context that copy textures into CPU memory
/// through a reusable staging texture. The copy is the bounded CPU
/// fallback of `TASK.md` 4.6: one GPU copy plus one memcpy per frame,
/// measured by `WgcStats`.
pub(super) struct GpuContext {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    winrt: IDirect3DDevice,
    staging: Option<(ID3D11Texture2D, D3D11_TEXTURE2D_DESC)>,
}

// SAFETY: Direct3D 11 devices are free-threaded and the WinRT device
// wraps one. The immediate context is not free-threaded, but a
// `GpuContext` is only ever reached through the `Mutex` in the session's
// shared state, so one thread at a time uses it.
unsafe impl Send for GpuContext {}

impl GpuContext {
    pub(super) fn new(device: D3dDevice) -> Self {
        Self {
            device: device.device,
            context: device.context,
            winrt: device.winrt,
            staging: None,
        }
    }

    /// The WinRT wrapper of the device, as the frame pool needs it.
    pub(super) fn winrt(&self) -> &IDirect3DDevice {
        &self.winrt
    }

    /// Copy `source` into a new CPU buffer that keeps the GPU row pitch.
    pub(super) fn copy(&mut self, source: &ID3D11Texture2D) -> windows::core::Result<CpuImage> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: `desc` is a valid out-parameter for the description.
        unsafe { source.GetDesc(&raw mut desc) };
        let staging = self.staging_for(&desc)?;

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: both textures belong to `self.device` and share size and
        // format; the staging texture is CPU-readable, so it can be mapped
        // for reading, and it is unmapped below before anyone else uses it.
        let data = unsafe {
            self.context.CopyResource(&staging, source);
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&raw mut mapped))?;
            let len = mapped.RowPitch as usize * desc.Height as usize;
            let bytes = std::slice::from_raw_parts(mapped.pData.cast::<u8>(), len);
            let data: Arc<[u8]> = Arc::from(bytes);
            self.context.Unmap(&staging, 0);
            data
        };
        Ok(CpuImage {
            width: desc.Width,
            height: desc.Height,
            stride: mapped.RowPitch,
            data,
        })
    }

    /// The staging texture matching `source`, recreated when the size or
    /// format changes.
    fn staging_for(
        &mut self,
        source: &D3D11_TEXTURE2D_DESC,
    ) -> windows::core::Result<ID3D11Texture2D> {
        if let Some((texture, desc)) = &self.staging {
            if desc.Width == source.Width
                && desc.Height == source.Height
                && desc.Format == source.Format
            {
                return Ok(texture.clone());
            }
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: source.Width,
            Height: source.Height,
            MipLevels: 1,
            ArraySize: 1,
            Format: source.Format,
            SampleDesc: source.SampleDesc,
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut texture = None;
        // SAFETY: `desc` describes a valid staging texture and `texture` is
        // a valid out-parameter.
        unsafe {
            self.device
                .CreateTexture2D(&raw const desc, None, Some(&raw mut texture))?;
        }
        let texture = texture.ok_or_else(windows::core::Error::empty)?;
        self.staging = Some((texture.clone(), desc));
        Ok(texture)
    }
}
