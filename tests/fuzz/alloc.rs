//! A counting global allocator for the parser tests
//! (`docs/security/fuzzing.md`): [`peak`] runs a closure and gives the
//! most bytes the calling thread held allocated during it, counted
//! from the start of the closure. Parsers must bound what a lying
//! length makes them allocate; the tests compare this peak with a cap.
//!
//! Include with `#[path]` in an integration test (libraries forbid
//! unsafe code), and install it there:
//!
//! ```ignore
//! #[global_allocator]
//! static ALLOCATOR: alloc::Counting = alloc::Counting;
//! ```
//!
//! Memory freed on another thread than the one that allocated it is
//! not subtracted, so a peak can only be over-counted, never missed.

// Shared by the test targets of several crates; each uses part of it.
#![allow(dead_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

/// Forwards to the system allocator and counts the bytes of this thread.
#[derive(Debug)]
pub struct Counting;

thread_local! {
    static HELD: Cell<isize> = const { Cell::new(0) };
    static PEAK: Cell<isize> = const { Cell::new(0) };
}

#[allow(clippy::cast_possible_wrap)] // allocations are below isize::MAX
fn add(bytes: usize) {
    // During a thread's teardown the counters may be gone.
    let _ = HELD.try_with(|held| {
        let now = held.get() + bytes as isize;
        held.set(now);
        let _ = PEAK.try_with(|peak| peak.set(peak.get().max(now)));
    });
}

#[allow(clippy::cast_possible_wrap)] // allocations are below isize::MAX
fn remove(bytes: usize) {
    let _ = HELD.try_with(|held| held.set(held.get() - bytes as isize));
}

// SAFETY: every call forwards to the system allocator with the caller's
// arguments; counting touches only thread-local integers.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        add(layout.size());
        // SAFETY: the caller's contract is forwarded as is.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        add(layout.size());
        // SAFETY: the caller's contract is forwarded as is.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        add(new_size);
        remove(layout.size());
        // SAFETY: the caller's contract is forwarded as is.
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        remove(layout.size());
        // SAFETY: the caller's contract is forwarded as is.
        unsafe { System.dealloc(ptr, layout) }
    }
}

/// Runs `f` and gives its result and the most bytes this thread held
/// allocated during it, beyond what it held before.
#[allow(clippy::cast_sign_loss)] // the peak is at least the start
pub fn peak<R>(f: impl FnOnce() -> R) -> (R, usize) {
    let start = HELD.with(Cell::get);
    PEAK.with(|peak| peak.set(start));
    let result = f();
    let peak = PEAK.with(Cell::get);
    (result, (peak - start) as usize)
}

/// Runs `f` and panics when it held more than `cap` bytes at once.
pub fn bounded<R>(what: &str, cap: usize, f: impl FnOnce() -> R) -> R {
    let (result, peak) = peak(f);
    assert!(
        peak <= cap,
        "{what} held {peak} bytes at once, more than its cap of {cap}"
    );
    result
}
