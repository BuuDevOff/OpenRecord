//! A protected picture is captured the way Windows delivers it (ADR-0132).
//!
//! A video player keeps its picture off captures with a swap chain Windows
//! shows on the screen only (`DXGI_SWAP_CHAIN_FLAG_DISPLAY_ONLY`). Each
//! test opens a plain Win32 window of its own far outside the desktop,
//! never an Open Record window, draws one colour in it on the WARP
//! software device and captures it through Windows.Graphics.Capture. The
//! same picture is read once without the protection and once with it, so
//! black means the protection and not a picture that was never drawn.
//!
//! Not covered: video decoded by a real DRM system, and a window that sets
//! its display affinity, which no source of Open Record names (see
//! `protected_content_policy.rs`).

#![cfg(windows)]

use std::io::Write;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{CaptureEvent, VideoCaptureConfig, VideoCapturePort};
use openrecord_capture::windows::WindowsCapturePort;
use openrecord_gpu::d3d11::{read_texture, AdapterPreference, D3d11Device, PooledTexture};
use openrecord_media_core::{SystemMediaClock, VideoFrame};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, IDXGIFactory2, IDXGISwapChain1, DXGI_CREATE_FACTORY_FLAGS, DXGI_PRESENT,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_CHAIN_FLAG_DISPLAY_ONLY,
    DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::StationsAndDesktops::{
    GetProcessWindowStation, GetUserObjectInformationW, UOI_FLAGS, USEROBJECTFLAGS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, PostMessageW, PostQuitMessage,
    RegisterClassW, ShowWindow, TranslateMessage, MSG, SW_SHOWNOACTIVATE, WM_CLOSE, WM_DESTROY,
    WNDCLASSW, WS_EX_NOACTIVATE, WS_POPUP,
};

const CLASS: PCWSTR = w!("OpenRecordProtectedTestWindow");
const WIDTH: u32 = 320;
const HEIGHT: u32 = 240;
/// Far outside any desktop, so the window never shows on screen.
const FAR_AWAY: i32 = -20_000;
/// What is drawn, blue first: far from black in every channel.
const DRAWN: [u8; 4] = [0x60, 0xC0, 0x40, 0xFF];
const WAIT: Duration = Duration::from_secs(20);

/// A popup window of this test with its message loop on a thread of its
/// own. Closed when dropped.
struct TestWindow {
    handle: isize,
    thread: Option<JoinHandle<()>>,
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_DESTROY {
        // SAFETY: called on the window's own thread, which runs the loop.
        unsafe { PostQuitMessage(0) };
        return LRESULT(0);
    }
    // SAFETY: the arguments are the ones Windows passed to this procedure.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

impl TestWindow {
    fn open() -> Self {
        let (sender, receiver) = crossbeam_channel::bounded(1);
        let thread = std::thread::spawn(move || {
            // SAFETY: plain Win32 window creation on this thread, which then
            // runs the window's message loop until the window is destroyed.
            unsafe {
                let instance = GetModuleHandleW(None).expect("module handle");
                let class = WNDCLASSW {
                    lpfnWndProc: Some(window_proc),
                    hInstance: instance.into(),
                    lpszClassName: CLASS,
                    ..Default::default()
                };
                // Fails harmlessly when another test registered it.
                let _ = RegisterClassW(&raw const class);
                let hwnd = CreateWindowExW(
                    WS_EX_NOACTIVATE,
                    CLASS,
                    w!("Open Record protected test window"),
                    WS_POPUP,
                    FAR_AWAY,
                    FAR_AWAY,
                    WIDTH.cast_signed(),
                    HEIGHT.cast_signed(),
                    None,
                    None,
                    Some(instance.into()),
                    None,
                )
                .expect("create the test window");
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                sender.send(hwnd.0 as isize).expect("send the handle");
                let mut message = MSG::default();
                while GetMessageW(&raw mut message, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&raw const message);
                    DispatchMessageW(&raw const message);
                }
            }
        });
        let handle = receiver.recv_timeout(WAIT).expect("the test window opened");
        Self {
            handle,
            thread: Some(thread),
        }
    }

    fn hwnd(&self) -> HWND {
        HWND(self.handle as *mut std::ffi::c_void)
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        // SAFETY: posting to a window handle is allowed from any thread.
        let _ = unsafe { PostMessageW(Some(self.hwnd()), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Whether this process's window station shows windows: a service's, as on
/// the CI runner, does not (`WSF_VISIBLE`), and Windows captures none there.
fn station_shows_windows() -> bool {
    let mut flags = USEROBJECTFLAGS::default();
    // SAFETY: the station's handle belongs to the process and is not
    // closed; `flags` is the structure `UOI_FLAGS` writes, with its size.
    unsafe {
        let station = GetProcessWindowStation().expect("a window station");
        GetUserObjectInformationW(
            HANDLE(station.0),
            UOI_FLAGS,
            Some((&raw mut flags).cast()),
            u32::try_from(std::mem::size_of::<USEROBJECTFLAGS>()).unwrap(),
            None,
        )
        .expect("the window station's flags");
    }
    flags.dwFlags & 1 != 0
}

/// The picture of a window: a swap chain on `device`.
struct Picture {
    device: Arc<D3d11Device>,
    chain: IDXGISwapChain1,
}

impl Picture {
    fn new(device: Arc<D3d11Device>, window: &TestWindow, flags: DXGI_SWAP_CHAIN_FLAG) -> Self {
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: WIDTH,
            Height: HEIGHT,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            Flags: flags.0.cast_unsigned(),
            ..Default::default()
        };
        // SAFETY: the device and the window outlive the calls, and `desc`
        // is a valid description.
        let chain = unsafe {
            CreateDXGIFactory2::<IDXGIFactory2>(DXGI_CREATE_FACTORY_FLAGS(0))
                .expect("a DXGI factory")
                .CreateSwapChainForHwnd(device.device(), window.hwnd(), &raw const desc, None, None)
                .expect("a swap chain on the window")
        };
        Self { device, chain }
    }

    /// Show [`DRAWN`] over the whole window.
    fn draw(&self) {
        let [blue, green, red, alpha] = DRAWN.map(|channel| f32::from(channel) / 255.0);
        let guard = self.device.lock_context();
        // SAFETY: the buffer and its view belong to the device of the
        // context, which the guard holds for the draw and the present.
        unsafe {
            let buffer: ID3D11Texture2D = self.chain.GetBuffer(0).expect("the back buffer");
            let mut view = None;
            self.device
                .device()
                .CreateRenderTargetView(&buffer, None, Some(&raw mut view))
                .expect("a view of the back buffer");
            let view = view.expect("a view of the back buffer");
            guard
                .context()
                .ClearRenderTargetView(&view, &[red, green, blue, alpha]);
            self.chain
                .Present(0, DXGI_PRESENT(0))
                .ok()
                .expect("present the picture");
        }
    }
}

/// The blue, green and red of the centre of the frames Windows delivers for
/// a window drawn with `flags`, until `enough` says so. `None` where Windows
/// captures no window.
fn captured(
    flags: DXGI_SWAP_CHAIN_FLAG,
    mut enough: impl FnMut(&[[u8; 3]]) -> bool,
) -> Option<Vec<[u8; 3]>> {
    if !WindowsCapturePort::is_supported() {
        let _ = writeln!(std::io::stderr(), "SKIPPED: WGC is not supported here");
        return None;
    }
    let device = D3d11Device::create(AdapterPreference::Warp).expect("a WARP device");
    let window = TestWindow::open();
    let picture = Picture::new(Arc::clone(&device), &window, flags);
    // On the window before the first frame is captured.
    picture.draw();
    let source =
        WindowsCapturePort::describe_window(window.handle).expect("the window is described");
    let port = WindowsCapturePort::with_gpu(Arc::new(SystemMediaClock::new()), Arc::clone(&device));
    let mut opened = match block_on(port.open(&source, VideoCaptureConfig::default())) {
        Ok(opened) => opened,
        Err(error) if !station_shows_windows() => {
            // Past the test harness, which keeps the output of a test that
            // passes: a run that captured nothing must show in its log.
            let _ = writeln!(
                std::io::stderr(),
                "SKIPPED: Windows captures no window here: {error}"
            );
            return None;
        }
        Err(error) => panic!("open the window: {error:?}"),
    };
    opened.session.start().expect("start capture");
    let started = Instant::now();
    let mut seen = Vec::new();
    while !enough(&seen) {
        assert!(started.elapsed() < WAIT, "only {seen:02x?} in {WAIT:?}");
        // Windows delivers a frame when the window draws.
        picture.draw();
        let Ok(captured) = opened.frames.recv_timeout(Duration::from_millis(50)) else {
            continue;
        };
        let VideoFrame::Gpu { handle, .. } = &captured.frame else {
            panic!("expected a frame on the device");
        };
        let texture = PooledTexture::from_handle(handle, &device).expect("a frame of the device");
        let image = read_texture(&device.lock_context(), texture.texture()).expect("read back");
        let row = image.row(image.height / 2);
        let at = image.width as usize / 2 * 4;
        seen.push([row[at], row[at + 1], row[at + 2]]);
    }
    opened.session.stop().expect("stop capture");
    let events: Vec<_> = opened.events.try_iter().collect();
    assert_eq!(
        events,
        [CaptureEvent::Started, CaptureEvent::Stopped],
        "a black picture is not a loss"
    );
    Some(seen)
}

/// Whether `bgr` is what was drawn, within 2 per channel.
fn is_drawn(bgr: [u8; 3]) -> bool {
    bgr.iter()
        .zip(DRAWN)
        .all(|(got, want)| got.abs_diff(want) <= 2)
}

#[test]
fn an_open_picture_is_captured_as_drawn() {
    let _ = captured(DXGI_SWAP_CHAIN_FLAG(0), |seen| {
        seen.last().copied().is_some_and(is_drawn)
    });
}

#[test]
fn a_picture_kept_to_the_screen_is_captured_black_and_is_not_a_loss() {
    let Some(seen) = captured(DXGI_SWAP_CHAIN_FLAG_DISPLAY_ONLY, |seen| seen.len() >= 10) else {
        return;
    };
    assert!(
        seen.iter().all(|bgr| *bgr == [0, 0, 0]),
        "a protected picture was captured: {seen:02x?}"
    );
}
