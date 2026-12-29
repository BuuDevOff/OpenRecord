//! Recording render timings allocates nothing (`TASK.md` 13.1e.3,
//! ADR-0240): the program canvas calls these once per frame, through the
//! `RenderMetrics` port, on its own thread.
//!
//! A counting global allocator counts the allocations of this test's
//! thread only, so nothing else running at the same time is counted. It
//! lives in an integration test because the library forbids unsafe code.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::resources::RenderMetrics;
use openrecord_telemetry::MediaMetrics;

struct Counting;

thread_local! {
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}

fn count() {
    // During a thread's teardown the counter may be gone: nothing to
    // count then.
    let _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
}

fn allocations() -> u64 {
    ALLOCATIONS.with(Cell::get)
}

// SAFETY: every call forwards to the system allocator with the caller's
// arguments; counting touches only a thread-local integer.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        // SAFETY: the caller's contract is forwarded as is.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count();
        // SAFETY: the caller's contract is forwarded as is.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count();
        // SAFETY: the caller's contract is forwarded as is.
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller's contract is forwarded as is.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

#[test]
fn recording_render_timings_allocates_nothing() {
    let metrics = Arc::new(MediaMetrics::new());
    let sink: Arc<dyn RenderMetrics> = Arc::clone(&metrics) as _;
    let before = allocations();
    for frame in 0..10_000_u64 {
        // From well under a millisecond to past the slowest bucket.
        let took = Duration::from_micros(frame * 37 % 2_000_000);
        sink.frame_composed(took);
        sink.capture_composed(took * 3);
        sink.capture_presented(took * 5);
        sink.picture_placed(16_000_000);
    }
    let made = allocations() - before;
    assert_eq!(made, 0, "{made} allocations for 30 000 records");
    let snapshot = metrics.snapshot();
    assert_eq!(snapshot.render_latency.count, 10_000);
    assert_eq!(snapshot.capture_to_output.count, 10_000);
    assert_eq!(snapshot.capture_to_preview.count, 10_000);
}
