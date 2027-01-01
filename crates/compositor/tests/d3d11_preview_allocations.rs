//! Allocations of the program preview for one frame, counted.
//!
//! The preview draws sixty frames a second for as long as the window is
//! shown; what it asks of the allocator for each of them is paid sixty
//! times a second. This counts it, for a frame shown from the card
//! (ADR-0474), on the default adapter when it is a graphics card, and for
//! a frame read back, on WARP, in the steady state, and holds both to what
//! was counted when the test was written. It ends within [`DEADLINE`] or
//! fails saying so. The counts
//! are of this thread only: the test harness and the driver have threads
//! of their own.
//!
//! ```text
//! cargo test -p openrecord-compositor --test d3d11_preview_allocations -- --nocapture
//! ```

#![cfg(windows)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::{mpsc, Arc};
use std::time::Duration;

use openrecord_application::ports::program::PreviewRenderer;
use openrecord_compositor::{D3d11PreviewRenderer, Layer, Rect, Scene};
use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

thread_local! {
    /// Allocations and bytes asked for by this thread while it counts.
    static COUNTED: Cell<Option<(u64, u64)>> = const { Cell::new(None) };
}

/// The system allocator, counting what a thread that asked for it asks.
struct Counting;

// SAFETY: every request is passed to the system allocator unchanged, and
// what it answers is returned unchanged: the contract of `GlobalAlloc` is
// the system allocator's own. The count is a thread-local `Cell` with a
// const initialiser and no destructor, which allocates nothing itself.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = COUNTED.try_with(|counted| {
            if let Some((count, bytes)) = counted.get() {
                counted.set(Some((count + 1, bytes + layout.size() as u64)));
            }
        });
        // SAFETY: the caller's contract for `alloc`, passed on.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: `pointer` came from `System.alloc` with this layout.
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let _ = COUNTED.try_with(|counted| {
            if let Some((count, bytes)) = counted.get() {
                counted.set(Some((count + 1, bytes + size as u64)));
            }
        });
        // SAFETY: the caller's contract for `realloc`, passed on.
        unsafe { System.realloc(pointer, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Allocations and bytes this thread asks for in `work`.
fn counted(work: impl FnOnce()) -> (u64, u64) {
    COUNTED.with(|counted| counted.set(Some((0, 0))));
    work();
    COUNTED.with(Cell::take).unwrap_or_default()
}

/// A CPU BGRA frame of one colour.
fn image(width: u32, height: u32) -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width,
        height,
        stride: width * 4,
        data: Arc::from(vec![128_u8; width as usize * height as usize * 4].into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

/// A display that fills the picture, as the measured scene has.
fn scene(width: f32, height: f32) -> Scene {
    Scene {
        background: [0, 0, 0],
        layers: vec![Layer::new(0, Rect::new(0.0, 0.0, width, height))],
    }
}

const FRAMES: u64 = 100;
const SIZE: (u32, u32) = (640, 360);

/// The longest the test may take.
const DEADLINE: Duration = Duration::from_secs(120);

#[test]
fn a_frame_asks_the_allocator_for_no_more_than_it_did() {
    // On a thread of its own, which is also the one that counts: a call
    // to the card that never returns fails the test instead of hanging it.
    let (ended, end) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        shown_from_the_card();
        read_back();
        let _ = ended.send(());
    });
    match end.recv_timeout(DEADLINE) {
        Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => {
            if let Err(panic) = worker.join() {
                std::panic::resume_unwind(panic);
            }
        }
        Err(mpsc::RecvTimeoutError::Timeout) => {
            panic!("the test had not ended after {DEADLINE:?}: a call to the card never returned")
        }
    }
}

/// A frame shown from the card: the preview keeps the latest frame, as its
/// service does. Only a graphics card shows one.
fn shown_from_the_card() {
    let device = match D3d11Device::create(AdapterPreference::Default) {
        Ok(device) if !device.adapter().software => device,
        _ => {
            println!("no graphics card: a frame shown from one is not counted here");
            return;
        }
    };
    let renderer = D3d11PreviewRenderer::new(device).expect("renderer");
    let sources = [image(SIZE.0, SIZE.1)];
    let scene = scene(640.0, 360.0);
    let mut latest = None;
    for _ in 0..5 {
        latest = Some(
            renderer
                .render_kept(&scene, &sources, SIZE.0, SIZE.1)
                .unwrap(),
        );
    }
    let (shown, shown_bytes) = counted(|| {
        for _ in 0..FRAMES {
            latest = Some(
                renderer
                    .render_kept(&scene, &sources, SIZE.0, SIZE.1)
                    .unwrap(),
            );
        }
    });
    drop(latest);
    println!(
        "in {FRAMES} frames shown: {shown} allocations, {} bytes a frame",
        shown_bytes / FRAMES
    );
    assert_eq!(renderer.stats().engine.read, 0, "nothing was read back");
    assert!(
        shown <= SHOWN * FRAMES,
        "a frame shown: {shown} in {FRAMES}"
    );
    // The rows of a frame shown never reach the processor.
    assert!(shown_bytes / FRAMES < u64::from(SIZE.0 * SIZE.1));
}

/// A frame read back: the rows are a buffer of their own for each frame.
fn read_back() {
    let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    let renderer = D3d11PreviewRenderer::new(device).expect("renderer");
    let sources = [image(SIZE.0, SIZE.1)];
    let scene = scene(640.0, 360.0);
    for _ in 0..5 {
        renderer.render(&scene, &sources, SIZE.0, SIZE.1).unwrap();
    }
    let (read, read_bytes) = counted(|| {
        for _ in 0..FRAMES {
            renderer.render(&scene, &sources, SIZE.0, SIZE.1).unwrap();
        }
    });
    println!(
        "in {FRAMES} frames read back: {read} allocations, {} bytes a frame",
        read_bytes / FRAMES
    );
    assert!(
        read <= READ * FRAMES,
        "a frame read back: {read} in {FRAMES}"
    );
}

/// Allocations a frame shown from the card may ask for.
const SHOWN: u64 = 6;
/// Allocations a frame read back may ask for.
const READ: u64 = 6;
