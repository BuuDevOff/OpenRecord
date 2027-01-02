//! The program preview shown from the graphics card (ADR-0474).
//!
//! A [`PreviewSurface`] is a swap chain made for DirectComposition: the
//! window that shows the preview puts it in its composition tree, and the
//! preview presents each frame to it. Nothing of the frame crosses to the
//! CPU. The BGRA rows the read-back path copies out stay in the texture
//! they were drawn in, held by a [`ShownRows`] for whoever asks for the
//! bytes later: the same texture, so the same pixels.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use windows::core::Interface;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11PixelShader, ID3D11RenderTargetView, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIFactory2, IDXGISwapChain1, DXGI_ERROR_WAS_STILL_DRAWING,
    DXGI_PRESENT_DO_NOT_WAIT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG,
    DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};

use super::compose::{pixel_shader, rect, viewport, Target, PS_ROWS_SHOWN};
use super::context::ContextGuard;
use super::device::D3d11Device;
use super::readback::{read_texture, read_texture_within};
use crate::GpuError;

/// Buffers of the swap chain: the fewest a flip swap chain takes.
const BUFFERS: u32 = 2;

/// A swap chain a window shows, to which a preview presents its frames.
pub struct PreviewSurface {
    device: Arc<D3d11Device>,
    swap_chain: IDXGISwapChain1,
    size: (u32, u32),
    /// The view of the back buffer, made again after a resize.
    back: Option<ID3D11RenderTargetView>,
    shader: ID3D11PixelShader,
    presented: u64,
    /// Frames the system could not take at once, and that were not shown.
    not_taken: u64,
}

impl fmt::Debug for PreviewSurface {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PreviewSurface")
            .field("device", &self.device.id())
            .field("size", &self.size)
            .field("presented", &self.presented)
            .field("not_taken", &self.not_taken)
            .finish_non_exhaustive()
    }
}

/// The swap chain of a [`PreviewSurface`], as the window that shows it
/// takes it: a COM object, kept alive by this value.
#[derive(Clone)]
pub struct SurfaceContent(IDXGISwapChain1);

impl fmt::Debug for SurfaceContent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("SurfaceContent").finish()
    }
}

impl SurfaceContent {
    /// The swap chain as a COM object of the `windows` GPUI is built
    /// with, which is not the one this crate is built with: a reference of
    /// its own, that lives as long as the value returned.
    #[must_use]
    pub fn unknown(&self) -> windows_of_gpui::core::IUnknown {
        use windows_of_gpui::core::Interface as _;
        let raw = self.0.as_raw();
        // SAFETY: `raw` is the `IUnknown` of a live swap chain, held by
        // `self` through the call. A COM interface pointer means the same
        // to every version of the bindings: the address of a table that
        // starts with QueryInterface, AddRef and Release. `from_raw_borrowed`
        // takes no reference; the clone takes the one the value returned
        // releases when dropped.
        let borrowed = unsafe { windows_of_gpui::core::IUnknown::from_raw_borrowed(&raw) };
        let Some(unknown) = borrowed else {
            unreachable!("an interface that is held is not null");
        };
        unknown.clone()
    }
}

impl PreviewSurface {
    /// A surface on `device`, one pixel wide until the first frame.
    ///
    /// Fails when the device has no DXGI factory that makes composition
    /// swap chains (Windows 8 and later have one).
    pub fn new(device: Arc<D3d11Device>) -> Result<Self, GpuError> {
        let shader = pixel_shader(&device, PS_ROWS_SHOWN)?;
        let size = (1, 1);
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: size.0,
            Height: size.1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: false.into(),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: BUFFERS,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            Flags: 0,
        };
        let dxgi: IDXGIDevice = device
            .device()
            .cast()
            .map_err(|e| device.error("QueryInterface(IDXGIDevice)", &e))?;
        // SAFETY: `dxgi` is the live device; the adapter and its factory
        // are returned as owned interfaces; `desc` outlives the call.
        let swap_chain = unsafe {
            let factory: IDXGIFactory2 = dxgi
                .GetAdapter()
                .and_then(|adapter| adapter.GetParent())
                .map_err(|e| device.error("IDXGIAdapter::GetParent", &e))?;
            factory
                .CreateSwapChainForComposition(device.device(), &raw const desc, None)
                .map_err(|e| device.error("CreateSwapChainForComposition", &e))?
        };
        Ok(Self {
            device,
            swap_chain,
            size,
            back: None,
            shader,
            presented: 0,
            not_taken: 0,
        })
    }

    /// What the window shows.
    #[must_use]
    pub fn content(&self) -> SurfaceContent {
        SurfaceContent(self.swap_chain.clone())
    }

    /// The size of the frames presented now.
    #[must_use]
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Frames presented so far.
    #[must_use]
    pub fn presented(&self) -> u64 {
        self.presented
    }

    /// Frames the system could not take at once: each was left out rather
    /// than waited for, and the next one came a tick later.
    #[must_use]
    pub fn not_taken(&self) -> u64 {
        self.not_taken
    }

    /// The rows of the buffer drawn to next, `width * 4` bytes each: with
    /// the two buffers of the surface, what the frame before the last one
    /// put on screen. Waits for the GPU; for tests and diagnostics.
    pub fn before_last(&self) -> Result<Vec<u8>, GpuError> {
        let device = &self.device;
        // SAFETY: buffer 0 of a swap chain is a texture of its device.
        let buffer: ID3D11Texture2D = unsafe { self.swap_chain.GetBuffer(0) }
            .map_err(|e| device.error("IDXGISwapChain::GetBuffer", &e))?;
        let image = read_texture(&device.lock_context(), &buffer)?;
        let row = self.size.0 as usize * 4;
        let mut rows = Vec::with_capacity(row * self.size.1 as usize);
        for y in 0..self.size.1 {
            rows.extend_from_slice(&image.row(y)[..row]);
        }
        Ok(rows)
    }

    /// Present `rows`, the BGRA rows of a `width` × `height` frame. The
    /// caller has the fullscreen vertex shader, the rasterizer and the
    /// topology of the layer pipeline bound.
    pub(super) fn show(
        &mut self,
        guard: &ContextGuard<'_>,
        rows: &Target,
        width: u32,
        height: u32,
    ) -> Result<(), GpuError> {
        let device = &self.device;
        if self.size != (width, height) {
            // No view of a buffer may live through a resize.
            self.back = None;
            // SAFETY: nothing of ours holds a buffer of the swap chain;
            // the count and the format are kept.
            unsafe {
                self.swap_chain.ResizeBuffers(
                    0,
                    width,
                    height,
                    DXGI_FORMAT_UNKNOWN,
                    DXGI_SWAP_CHAIN_FLAG(0),
                )
            }
            .map_err(|e| device.error("IDXGISwapChain::ResizeBuffers", &e))?;
            self.size = (width, height);
        }
        let back = if let Some(back) = &self.back {
            back
        } else {
            // SAFETY: buffer 0 of a swap chain is a texture of its
            // device, which is `device`; the out-parameter is a local.
            let view = unsafe {
                let buffer: ID3D11Texture2D = self
                    .swap_chain
                    .GetBuffer(0)
                    .map_err(|e| device.error("IDXGISwapChain::GetBuffer", &e))?;
                let mut view = None;
                device
                    .device()
                    .CreateRenderTargetView(&buffer, None, Some(&raw mut view))
                    .map_err(|e| device.error("CreateRenderTargetView", &e))?;
                view
            };
            self.back.insert(view.ok_or_else(|| {
                GpuError::Invalid("the swap chain gave no view of its buffer".into())
            })?)
        };
        let context = guard.context();
        // SAFETY: the rows are no longer a render target (the caller unbound
        // them); the views and the shader belong to the guard's device; both
        // are unbound before the buffer is presented. The guard gives this
        // thread the context, which Present uses.
        unsafe {
            context.OMSetRenderTargets(Some(&[Some(back.clone())]), None);
            context.RSSetViewports(Some(&[viewport(width, height)]));
            context.RSSetScissorRects(Some(&[rect(0, 0, width, height)]));
            context.PSSetShader(&self.shader, None);
            context.PSSetShaderResources(0, Some(&[Some(rows.srv.clone())]));
            context.Draw(3, 0);
            context.OMSetRenderTargets(None, None);
            context.PSSetShaderResources(0, Some(&[None]));
            // Never waited for: a present that would block the thread
            // that draws the preview, as where nothing composes the
            // desktop, is given up, and the frame with it.
            let taken = self.swap_chain.Present(0, DXGI_PRESENT_DO_NOT_WAIT);
            if taken == DXGI_ERROR_WAS_STILL_DRAWING {
                self.not_taken += 1;
                NOT_TAKEN.fetch_add(1, Ordering::Relaxed);
                return Ok(());
            }
            taken
                .ok()
                .map_err(|e| device.error("IDXGISwapChain::Present", &e))?;
        }
        self.presented += 1;
        Ok(())
    }
}

/// Frames of every surface that the system could not take at once.
static NOT_TAKEN: AtomicU64 = AtomicU64::new(0);

/// Frames given up since the process started because a present would have
/// waited, every surface together: pictures a preview did not show. What a
/// measure reads to know that a preview on a surface showed all of them.
#[must_use]
pub fn presents_not_taken() -> u64 {
    NOT_TAKEN.load(Ordering::Relaxed)
}

/// The longest a frame shown is waited for when someone reads its rows: the
/// time the read-back path gives a frame.
pub const READ_WITHIN: Duration = Duration::from_secs(2);

/// The BGRA rows of a frame that was shown, still on the card: the
/// texture every frame of its size is drawn into. Read at once they are
/// the frame's own; read after later frames they are the latest frame's.
/// No texture is kept for a frame nobody reads.
pub struct ShownRows {
    device: Arc<D3d11Device>,
    rows: Arc<Target>,
    width: u32,
    height: u32,
}

impl fmt::Debug for ShownRows {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ShownRows")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

impl ShownRows {
    pub(super) fn new(device: Arc<D3d11Device>, rows: Arc<Target>, size: (u32, u32)) -> Self {
        Self {
            device,
            rows,
            width: size.0,
            height: size.1,
        }
    }

    /// Width and height of the frame.
    #[must_use]
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// The rows, `width * 4` bytes each, top to bottom: what the read-back
    /// path gives for the frame last drawn at this size. Waits for the GPU,
    /// at most [`READ_WITHIN`]: an error after that, which the caller
    /// answers as it answers a card that is gone.
    pub fn read(&self) -> Result<Vec<u8>, GpuError> {
        let image = read_texture_within(&self.device, &self.rows.texture, READ_WITHIN)?;
        let row = self.width as usize * 4;
        if image.stride as usize == row {
            return Ok(image.data);
        }
        let mut rows = Vec::with_capacity(row * self.height as usize);
        for y in 0..self.height {
            rows.extend_from_slice(&image.row(y)[..row]);
        }
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use windows::core::{IUnknown, IUnknown_Vtbl};

    use super::*;
    use crate::d3d11::AdapterPreference;

    /// References held on the swap chain of `content`.
    fn references(content: &SurfaceContent) -> u32 {
        let unknown: IUnknown = content.0.cast().expect("every COM object is an IUnknown");
        let raw = unknown.as_raw();
        // SAFETY: `raw` is a live COM object, held by `unknown` through the
        // block, and every COM object starts with a pointer to a table whose
        // first three entries are those of IUnknown. The reference taken is
        // given back at once; Release answers how many are left, one of
        // which is `unknown`'s own.
        unsafe {
            let table = &**raw.cast::<*const IUnknown_Vtbl>();
            (table.AddRef)(raw);
            (table.Release)(raw) - 1
        }
    }

    #[test]
    fn the_object_handed_to_the_window_holds_one_reference_and_gives_it_back() {
        // Only a graphics card shows a surface (a software adapter's
        // frames are read back), so only one is asked for it.
        let device = match D3d11Device::create(AdapterPreference::Default) {
            Ok(device) if !device.adapter().software => device,
            _ => {
                println!("no graphics card: not checked here");
                return;
            }
        };
        let surface = PreviewSurface::new(device).expect("a composition swap chain");
        let content = surface.content();
        let before = references(&content);
        let handed: Vec<_> = (0..3).map(|_| content.unknown()).collect();
        assert_eq!(references(&content), before + 3);
        drop(handed);
        assert_eq!(references(&content), before);
    }
}
