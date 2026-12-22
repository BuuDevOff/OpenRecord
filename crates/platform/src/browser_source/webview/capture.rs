//! The visual a page is drawn into and its pictures (ADR-0313). This
//! module may use `unsafe`; each block states why it is sound.
//!
//! The visual is in no window's tree, so nothing of it is ever on screen.
//! Its pictures come from Windows.Graphics.Capture, one only when the page
//! changed, premultiplied BGRA with the page's transparency; they are read
//! back through one staging texture.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use ::windows::core::{w, IUnknown, Interface, Result};
use ::windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use ::windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use ::windows::Graphics::DirectX::DirectXPixelFormat;
use ::windows::Graphics::SizeInt32;
use ::windows::System::DispatcherQueueController;
use ::windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, HMODULE, HWND};
use ::windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP,
};
use ::windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_CPU_ACCESS_READ,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use ::windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use ::windows::Win32::Graphics::Dxgi::IDXGIDevice;
use ::windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use ::windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT,
};
use ::windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE,
};
use ::windows::UI::Composition::{Compositor, ContainerVisual};

use super::super::host::straighten;

/// Pictures the system may have ready: the newest is held until the turn
/// ends, and one more may come while the last is being looked at.
const BUFFERS: i32 = 3;

/// The visual of a page, and its capture. Dropping it ends both.
pub(super) struct Visual {
    parent: HWND,
    /// Where WebView2 puts the page.
    page: IUnknown,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    context: ID3D11DeviceContext,
    staging: ID3D11Texture2D,
    width: usize,
    height: usize,
    /// Kept while the page is open: the visuals and the queue they are
    /// composed from.
    _root: ContainerVisual,
    _compositor: Compositor,
    _queue: DispatcherQueueController,
}

impl Visual {
    /// A visual of this size, captured from now on.
    pub(super) fn new(width: u32, height: u32) -> Result<Self> {
        let size = SizeInt32 {
            Width: i32::try_from(width).map_err(|_| E_INVALIDARG)?,
            Height: i32::try_from(height).map_err(|_| E_INVALIDARG)?,
        };
        let options = DispatcherQueueOptions {
            dwSize: u32::try_from(size_of::<DispatcherQueueOptions>()).map_err(|_| E_FAIL)?,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        };
        // SAFETY: the options say their own size; the thread has no queue
        // yet, and its messages are run until the process ends.
        let queue = unsafe { CreateDispatcherQueueController(options) }?;
        // SAFETY: a system class with NUL-ended names; a message-only
        // window is never shown, whatever is done to it.
        let parent = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                w!(""),
                WINDOW_STYLE::default(),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        }?;

        let compositor = Compositor::new()?;
        let root = sized(&compositor, width, height)?;
        let page = sized(&compositor, width, height)?;
        root.Children()?.InsertAtTop(&page)?;

        let (device, context) =
            device(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| device(D3D_DRIVER_TYPE_WARP))?;
        let staging = staging(&device, width, height)?;
        let dxgi: IDXGIDevice = device.cast()?;
        // SAFETY: a live DXGI device.
        let winrt: IDirect3DDevice =
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }?.cast()?;
        let item = GraphicsCaptureItem::CreateFromVisual(&root)?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &winrt,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            BUFFERS,
            size,
        )?;
        let session = pool.CreateCaptureSession(&item)?;
        session.StartCapture()?;
        Ok(Self {
            parent,
            page: page.cast()?,
            pool,
            session,
            context,
            staging,
            width: width as usize,
            height: height as usize,
            _root: root,
            _compositor: compositor,
            _queue: queue,
        })
    }

    /// The message-only window the page is told it belongs to.
    pub(super) fn parent(&self) -> HWND {
        self.parent
    }

    /// The visual WebView2 draws the page into.
    pub(super) fn page(&self) -> &IUnknown {
        &self.page
    }

    /// The next picture the system has ready, if any. It keeps one of the
    /// pool's buffers until it is dropped.
    pub(super) fn next(&self) -> Option<Direct3D11CaptureFrame> {
        // No picture left is said as an error without a code.
        self.pool.TryGetNextFrame().ok()
    }

    /// Put `frame` in `rows` as straight BGRA.
    pub(super) fn read(&self, frame: &Direct3D11CaptureFrame, rows: &mut Vec<u8>) -> Result<()> {
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        // SAFETY: the surface wraps a texture of the pool's device.
        let texture: ID3D11Texture2D = unsafe { access.GetInterface() }?;
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: both textures are of the same device, size and format,
        // as the pool was made; the staging texture is read by the
        // processor, and `mapped` is valid for the call.
        unsafe {
            self.context.CopyResource(&self.staging, &texture);
            self.context
                .Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&raw mut mapped))?;
        }
        let row = self.width * 4;
        rows.clear();
        rows.reserve(row * self.height);
        for line in 0..self.height {
            // SAFETY: mapped above until the `Unmap` below, the texture
            // holds `height` lines `RowPitch` bytes apart, each at least
            // `row` bytes long.
            let line = unsafe {
                std::slice::from_raw_parts(
                    mapped
                        .pData
                        .cast::<u8>()
                        .cast_const()
                        .add(line * mapped.RowPitch as usize),
                    row,
                )
            };
            rows.extend_from_slice(line);
        }
        // SAFETY: mapped above, once; no line of it is held any more.
        unsafe { self.context.Unmap(&self.staging, 0) };
        straighten(rows);
        Ok(())
    }
}

impl Drop for Visual {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

fn sized(compositor: &Compositor, width: u32, height: u32) -> Result<ContainerVisual> {
    let visual = compositor.CreateContainerVisual()?;
    let mut size = visual.Size()?;
    // Sides are at most 4096: exact.
    #[allow(clippy::cast_precision_loss)]
    {
        size.x = width as f32;
        size.y = height as f32;
    }
    visual.SetSize(size)?;
    Ok(visual)
}

fn device(kind: D3D_DRIVER_TYPE) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let mut device = None;
    let mut context = None;
    // SAFETY: both out-pointers are valid; no adapter is named, so the
    // driver type chooses it.
    unsafe {
        D3D11CreateDevice(
            None,
            kind,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&raw mut device),
            None,
            Some(&raw mut context),
        )
    }?;
    Ok((device.ok_or(E_FAIL)?, context.ok_or(E_FAIL)?))
}

fn staging(device: &ID3D11Device, width: u32, height: u32) -> Result<ID3D11Texture2D> {
    let description = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_STAGING,
        CPUAccessFlags: u32::try_from(D3D11_CPU_ACCESS_READ.0).unwrap_or_default(),
        ..D3D11_TEXTURE2D_DESC::default()
    };
    let mut texture = None;
    // SAFETY: a valid description, no first content, a valid out-pointer.
    unsafe { device.CreateTexture2D(&raw const description, None, Some(&raw mut texture)) }?;
    texture.ok_or_else(|| E_FAIL.into())
}
