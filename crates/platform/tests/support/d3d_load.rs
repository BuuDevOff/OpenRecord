//! A Direct3D 11 load for the live GPU test and the probe example: a
//! 256 MiB render target on the adapter with the most dedicated video
//! memory, cleared in a loop on a thread of its own.
//!
//! Test support only; it is included with `#[path]` and never reaches the
//! library.

#![warn(clippy::undocumented_unsafe_blocks)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread::JoinHandle;

use windows::core::BOOL;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Query, ID3D11RenderTargetView,
    ID3D11Texture2D, D3D11_BIND_RENDER_TARGET, D3D11_CREATE_DEVICE_FLAG, D3D11_QUERY_DESC,
    D3D11_QUERY_EVENT, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
    DXGI_ERROR_NOT_FOUND,
};

/// Width and height of the render target: 8192² RGBA8 texels = 256 MiB.
const TARGET_SIZE: u32 = 8192;

/// Bytes of the render target.
pub const TARGET_BYTES: u64 = 8192 * 8192 * 4;

/// Clears submitted between two waits for the GPU.
const CLEARS_PER_BATCH: u32 = 16;

/// The device, the render target and an event query to wait on.
struct GpuLoad {
    _device: ID3D11Device,
    context: ID3D11DeviceContext,
    _texture: ID3D11Texture2D,
    view: ID3D11RenderTargetView,
    query: ID3D11Query,
}

/// The hardware adapter with the most dedicated video memory, and its
/// name.
fn largest_adapter() -> windows::core::Result<(IDXGIAdapter1, String)> {
    // SAFETY: plain factory creation; no pointers are passed.
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }?;
    let mut best: Option<(IDXGIAdapter1, String, usize)> = None;
    for index in 0.. {
        // SAFETY: the factory is a valid COM object; enumeration stops at
        // `DXGI_ERROR_NOT_FOUND`.
        let adapter = match unsafe { factory.EnumAdapters1(index) } {
            Ok(adapter) => adapter,
            Err(error) if error.code() == DXGI_ERROR_NOT_FOUND => break,
            Err(error) => return Err(error),
        };
        // SAFETY: the adapter is a valid COM object.
        let desc = unsafe { adapter.GetDesc1() }?;
        if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0.cast_unsigned() != 0 {
            continue;
        }
        if best
            .as_ref()
            .is_none_or(|(_, _, memory)| desc.DedicatedVideoMemory > *memory)
        {
            let length = desc
                .Description
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(desc.Description.len());
            let name = String::from_utf16_lossy(&desc.Description[..length]);
            best = Some((adapter, name, desc.DedicatedVideoMemory));
        }
    }
    best.map(|(adapter, name, _)| (adapter, name))
        .ok_or_else(windows::core::Error::empty)
}

impl GpuLoad {
    fn new(adapter: &IDXGIAdapter1) -> windows::core::Result<Self> {
        let mut device = None;
        let mut context = None;
        // SAFETY: with an explicit adapter the driver type must be
        // UNKNOWN (documented); the out-parameters point to locals that
        // outlive the call.
        unsafe {
            D3D11CreateDevice(
                adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_FLAG(0),
                None,
                D3D11_SDK_VERSION,
                Some(&raw mut device),
                None,
                Some(&raw mut context),
            )?;
        }
        let device: ID3D11Device = device.ok_or_else(windows::core::Error::empty)?;
        let context: ID3D11DeviceContext = context.ok_or_else(windows::core::Error::empty)?;
        let desc = D3D11_TEXTURE2D_DESC {
            Width: TARGET_SIZE,
            Height: TARGET_SIZE,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0.cast_unsigned(),
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut texture = None;
        // SAFETY: `desc` describes a valid render target; no initial data;
        // the out-parameter points to a local.
        unsafe { device.CreateTexture2D(&raw const desc, None, Some(&raw mut texture)) }?;
        let texture: ID3D11Texture2D = texture.ok_or_else(windows::core::Error::empty)?;
        let mut view = None;
        // SAFETY: the texture has the render-target bind flag; a null
        // description views the whole resource; the out-parameter points
        // to a local.
        unsafe { device.CreateRenderTargetView(&texture, None, Some(&raw mut view)) }?;
        let view: ID3D11RenderTargetView = view.ok_or_else(windows::core::Error::empty)?;
        let query_desc = D3D11_QUERY_DESC {
            Query: D3D11_QUERY_EVENT,
            MiscFlags: 0,
        };
        let mut query = None;
        // SAFETY: a valid event query description; the out-parameter
        // points to a local.
        unsafe { device.CreateQuery(&raw const query_desc, Some(&raw mut query)) }?;
        let query: ID3D11Query = query.ok_or_else(windows::core::Error::empty)?;
        Ok(Self {
            _device: device,
            context,
            _texture: texture,
            view,
            query,
        })
    }

    /// Clear the whole target `clears` times, then wait until the GPU has
    /// finished. `false` if waiting failed (device removed).
    fn clear_and_wait(&self, clears: u32) -> bool {
        for index in 0..clears {
            let shade = if index % 2 == 0 { 0.25 } else { 0.75 };
            // SAFETY: the view and context belong to the same device and
            // are only used on this thread.
            unsafe {
                self.context
                    .ClearRenderTargetView(&self.view, &[shade, 0.5, 1.0 - shade, 1.0]);
            }
        }
        // SAFETY: the query belongs to the context's device.
        unsafe {
            self.context.End(&self.query);
            self.context.Flush();
        }
        loop {
            let mut done = BOOL(0);
            #[allow(clippy::cast_possible_truncation)] // a BOOL is 4 bytes
            let size = size_of::<BOOL>() as u32;
            // SAFETY: an event query writes one BOOL, and `done` is a
            // local BOOL of `size` bytes.
            let result = unsafe {
                self.context.GetData(
                    &self.query,
                    Some((&raw mut done).cast::<std::ffi::c_void>()),
                    size,
                    0,
                )
            };
            if result.is_err() {
                return false;
            }
            if done.as_bool() {
                return true;
            }
            std::thread::yield_now();
        }
    }
}

/// A thread keeping the GPU busy until stopped or dropped.
pub struct LoadThread {
    /// Name of the adapter under load.
    pub adapter: String,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

/// Create the device and render target on a new thread, make the target
/// resident with a first clear, and keep clearing it until the returned
/// handle is dropped.
pub fn start() -> Result<LoadThread, String> {
    let (ready_sender, ready) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop);
    let handle = std::thread::spawn(move || {
        let load = largest_adapter()
            .and_then(|(adapter, name)| GpuLoad::new(&adapter).map(|load| (load, name)));
        let (load, name) = match load {
            Ok(created) => created,
            Err(error) => {
                let _ = ready_sender.send(Err(error.to_string()));
                return;
            }
        };
        if !load.clear_and_wait(1) {
            let _ = ready_sender.send(Err("the first clear failed".to_owned()));
            return;
        }
        let _ = ready_sender.send(Ok(name));
        while !thread_stop.load(Ordering::Relaxed) {
            if !load.clear_and_wait(CLEARS_PER_BATCH) {
                break;
            }
        }
    });
    match ready.recv() {
        Ok(Ok(adapter)) => Ok(LoadThread {
            adapter,
            stop,
            handle: Some(handle),
        }),
        Ok(Err(error)) => {
            let _ = handle.join();
            Err(error)
        }
        Err(_) => {
            let _ = handle.join();
            Err("the load thread ended before it was ready".to_owned())
        }
    }
}

impl Drop for LoadThread {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}
