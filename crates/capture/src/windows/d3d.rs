//! Direct3D 11 device and GPU-to-CPU readback.

use std::sync::Arc;

use openrecord_application::ports::capture::CaptureRegion;
use openrecord_media_core::hdr::ScrgbToBgra;
use windows::core::Interface;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_BOX,
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE,
    D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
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
    create_device_of(D3D_DRIVER_TYPE_HARDWARE)
}

/// Create a device of `driver_type` with BGRA support. The tests use the
/// WARP software rasterizer.
pub(super) fn create_device_of(driver_type: D3D_DRIVER_TYPE) -> windows::core::Result<D3dDevice> {
    let mut device = None;
    let mut context = None;
    // SAFETY: every out-parameter points to a local Option that lives for
    // the duration of the call.
    unsafe {
        D3D11CreateDevice(
            None,
            driver_type,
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
    /// Set for an HDR desktop, whose surfaces hold scRGB half floats
    /// (ADR-0303).
    hdr: Option<ScrgbToBgra>,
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
            hdr: None,
        }
    }

    /// Read surfaces of an HDR desktop, whose SDR white is at
    /// `sdr_white_nits`, down to 8-bit SDR.
    pub(super) fn with_hdr(mut self, sdr_white_nits: Option<f32>) -> Self {
        self.hdr = sdr_white_nits.map(ScrgbToBgra::new);
        self
    }

    /// The image of `bytes`, the rows of a mapped staging texture `pitch`
    /// bytes apart.
    fn image(&self, bytes: &[u8], pitch: u32, width: u32, height: u32) -> CpuImage {
        let sdr = self
            .hdr
            .as_ref()
            .and_then(|hdr| hdr.convert(bytes, pitch as usize, width as usize, height as usize));
        match sdr {
            Some(pixels) => CpuImage {
                width,
                height,
                stride: width * 4,
                data: Arc::from(pixels),
            },
            None => CpuImage {
                width,
                height,
                stride: pitch,
                data: Arc::from(bytes),
            },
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
        let image = unsafe {
            self.context.CopyResource(&staging, source);
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&raw mut mapped))?;
            let len = mapped.RowPitch as usize * desc.Height as usize;
            let bytes = std::slice::from_raw_parts(mapped.pData.cast::<u8>(), len);
            let image = self.image(bytes, mapped.RowPitch, desc.Width, desc.Height);
            self.context.Unmap(&staging, 0);
            image
        };
        Ok(image)
    }

    /// Copy `region` of `source` into a new CPU buffer that keeps the GPU
    /// row pitch of a `region`-sized staging texture: only the region is
    /// copied and read back (ADR-0107).
    pub(super) fn copy_region(
        &mut self,
        source: &ID3D11Texture2D,
        region: CaptureRegion,
    ) -> windows::core::Result<CpuImage> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: `desc` is a valid out-parameter for the description.
        unsafe { source.GetDesc(&raw mut desc) };
        if region.validate((desc.Width, desc.Height)).is_err() {
            return Err(windows::core::Error::new(
                E_INVALIDARG,
                "the capture region does not fit the captured texture",
            ));
        }
        let staging = self.staging_for(&D3D11_TEXTURE2D_DESC {
            Width: region.width,
            Height: region.height,
            ..desc
        })?;
        let copy_box = region_box(region);

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: both textures belong to `self.device` and share format and
        // sample count; the box was checked to lie inside `source` and has
        // the staging texture's size, so it fits at its origin. The staging
        // texture is CPU-readable and is unmapped below before anyone else
        // uses it.
        let image = unsafe {
            self.context.CopySubresourceRegion(
                &staging,
                0,
                0,
                0,
                0,
                source,
                0,
                Some(&raw const copy_box),
            );
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&raw mut mapped))?;
            let len = mapped.RowPitch as usize * region.height as usize;
            let bytes = std::slice::from_raw_parts(mapped.pData.cast::<u8>(), len);
            let image = self.image(bytes, mapped.RowPitch, region.width, region.height);
            self.context.Unmap(&staging, 0);
            image
        };
        Ok(image)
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

/// The copy box of `region`: one slice deep (an empty depth range copies
/// nothing).
pub(super) fn region_box(region: CaptureRegion) -> D3D11_BOX {
    D3D11_BOX {
        left: region.x,
        top: region.y,
        front: 0,
        right: region.x + region.width,
        bottom: region.y + region.height,
        back: 1,
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
    use windows::Win32::Graphics::Direct3D11::{D3D11_SUBRESOURCE_DATA, D3D11_USAGE_DEFAULT};
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};

    use super::*;

    fn byte(value: u32) -> u8 {
        u8::try_from(value).unwrap()
    }

    /// A BGRA texture on `device` whose pixel (x, y) is [x, y, 0x5A, 0xFF].
    fn patterned(device: &ID3D11Device, width: u32, height: u32) -> ID3D11Texture2D {
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                pixels.extend_from_slice(&[byte(x), byte(y), 0x5A, 0xFF]);
            }
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: 0,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let initial = D3D11_SUBRESOURCE_DATA {
            pSysMem: pixels.as_ptr().cast(),
            SysMemPitch: width * 4,
            SysMemSlicePitch: 0,
        };
        let mut texture = None;
        // SAFETY: `desc` and `initial` describe `pixels`, which outlives the
        // call; `texture` is a valid out-parameter.
        unsafe {
            device
                .CreateTexture2D(
                    &raw const desc,
                    Some(&raw const initial),
                    Some(&raw mut texture),
                )
                .unwrap();
        }
        texture.unwrap()
    }

    #[test]
    fn only_the_region_is_read_back_on_warp() {
        let device = create_device_of(D3D_DRIVER_TYPE_WARP).unwrap();
        let source = patterned(&device.device, 64, 48);
        let mut gpu = GpuContext::new(device);

        let image = gpu
            .copy_region(&source, CaptureRegion::new(10, 20, 7, 5))
            .unwrap();
        assert_eq!((image.width, image.height), (7, 5));
        assert!(image.stride >= 7 * 4);
        for row in 0..5_u32 {
            for column in 0..7_u32 {
                let at = (row * image.stride + column * 4) as usize;
                assert_eq!(
                    &image.data[at..at + 4],
                    &[byte(10 + column), byte(20 + row), 0x5A, 0xFF],
                    "pixel ({column}, {row})"
                );
            }
        }

        // The whole texture through the same path, then a region past an
        // edge, which is refused before any copy.
        let whole = gpu
            .copy_region(&source, CaptureRegion::whole(64, 48))
            .unwrap();
        assert_eq!((whole.width, whole.height), (64, 48));
        assert!(gpu
            .copy_region(&source, CaptureRegion::new(60, 0, 5, 1))
            .is_err());
    }
}
